// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::config::DbConfig;
use rusqlite::{Connection, MAIN_DB, OpenFlags, TransactionBehavior};

use crate::error::{Result, StorageError, io_error};

pub(crate) const MIGRATIONS: &[&str] = &[include_str!("migrations/0001_initial.sql")];

/// Written to the database header (`PRAGMA application_id`) so a library database can be told
/// apart from any other SQLite file with the same name.
pub(crate) const APPLICATION_ID: i32 = 0x5350_4C53;

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const JOURNAL_SIZE_LIMIT_BYTES: i64 = 64 * 1024 * 1024;

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// SQLite on Windows is limited to MAX_PATH unless the path uses the `\\?\` form, while std
/// already handles long paths. The path must be absolute and normalized; it is rebuilt from its
/// components without lossy text conversion.
#[cfg(windows)]
pub(crate) fn sqlite_path(path: &Path) -> PathBuf {
    use std::ffi::OsString;
    use std::path::{Component, Prefix};

    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return path.to_path_buf();
    };
    let mut verbatim = match prefix.kind() {
        Prefix::Disk(_) => {
            let mut text = OsString::from(r"\\?\");
            text.push(prefix.as_os_str());
            text
        }
        Prefix::UNC(server, share) => {
            let mut text = OsString::from(r"\\?\UNC\");
            text.push(server);
            text.push(r"\");
            text.push(share);
            text
        }
        Prefix::DeviceNS(device) => {
            let mut text = OsString::from(r"\\?\");
            text.push(device);
            text
        }
        _ => return path.to_path_buf(),
    };
    // The verbatim form switches the operating system's normalization off, so `..` is resolved
    // here, the way `GetFullPathName` resolves it for the same path in std.
    let mut parts = Vec::new();
    for component in components {
        match component {
            Component::Normal(part) => parts.push(part),
            Component::ParentDir => {
                parts.pop();
            }
            _ => {}
        }
    }
    for part in &parts {
        verbatim.push(r"\");
        verbatim.push(part);
    }
    if parts.is_empty() {
        verbatim.push(r"\");
    }
    PathBuf::from(verbatim)
}

#[cfg(not(windows))]
pub(crate) fn sqlite_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

const WRITER_FLAGS: OpenFlags =
    OpenFlags::SQLITE_OPEN_READ_WRITE.union(OpenFlags::SQLITE_OPEN_NO_MUTEX);

/// Creates a new library database. WAL keeps readers unblocked by the writer, and
/// `synchronous = FULL` makes every commit durable.
pub(crate) fn create_writer(path: &Path) -> Result<Connection> {
    let connection = Connection::open_with_flags(
        sqlite_path(path),
        WRITER_FLAGS.union(OpenFlags::SQLITE_OPEN_CREATE),
    )?;
    connection.pragma_update(None, "application_id", APPLICATION_ID)?;
    configure_writer(&connection)?;
    Ok(connection)
}

/// Opens an existing library database. The application id and the schema of the stored version
/// are checked before anything is written, so a foreign or tampered database is never modified.
pub(crate) fn open_writer(path: &Path, migrations: &[&str]) -> Result<Connection> {
    // Reading a database through SQLite can roll back a hot journal and creates `-wal` and
    // `-shm` files for a WAL database, so another program's file is recognized from its header
    // and never opened. `create_writer` writes the application id before switching to WAL, so
    // the main file of a library always carries it.
    if !has_library_header(path)? {
        return Err(StorageError::ForeignDatabase);
    }
    let connection = Connection::open_with_flags(sqlite_path(path), WRITER_FLAGS)?;
    // Closing the last connection checkpoints the WAL into the main file; until the id is
    // confirmed through SQLite as well, a close must not write to the file.
    set_checkpoint_on_close(&connection, false)?;
    harden(&connection)?;
    let application_id: i32 =
        connection.query_row("PRAGMA application_id", [], |row| row.get(0))?;
    if application_id != APPLICATION_ID {
        return Err(StorageError::ForeignDatabase);
    }
    set_checkpoint_on_close(&connection, true)?;
    let version = stored_version(&connection, migrations)?;
    verify_schema(&connection, &migrations[..version])?;
    configure_writer(&connection)?;
    Ok(connection)
}

/// Checks the SQLite header magic and the application id (big-endian at offset 68) of the main
/// database file (sqlite.org/fileformat2.html).
fn has_library_header(path: &Path) -> Result<bool> {
    const MAGIC: &[u8; 16] = b"SQLite format 3\0";
    let mut header = [0u8; 72];
    let mut file = fs::File::open(path).map_err(io_error(path))?;
    match file.read_exact(&mut header) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(false),
        Err(source) => return Err(io_error(path)(source)),
    }
    let application_id = i32::from_be_bytes([header[68], header[69], header[70], header[71]]);
    Ok(header.starts_with(MAGIC) && application_id == APPLICATION_ID)
}

fn set_checkpoint_on_close(connection: &Connection, enabled: bool) -> Result<()> {
    let disabled =
        connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, !enabled)?;
    if disabled == enabled {
        return Err(StorageError::Pragma("db_config"));
    }
    Ok(())
}

fn stored_version(connection: &Connection, migrations: &[&str]) -> Result<usize> {
    let found: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let version = usize::try_from(found).map_err(|_| StorageError::SchemaMismatch)?;
    if version > migrations.len() {
        return Err(StorageError::SchemaTooNew {
            found,
            supported: i64::try_from(migrations.len()).unwrap_or(i64::MAX),
        });
    }
    Ok(version)
}

/// A read-only `-wal` or `-shm` file is not visible to `is_readonly`; a real write transaction
/// that changes nothing reveals it before the library reports success.
pub(crate) fn ensure_writable(connection: &mut Connection) -> Result<()> {
    let probe = (|| -> rusqlite::Result<()> {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        transaction.pragma_update(None, "user_version", version)?;
        transaction.commit()
    })();
    match probe {
        Ok(()) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(error, _))
            if error.code == rusqlite::ErrorCode::ReadOnly =>
        {
            Err(StorageError::ReadOnlyDatabase)
        }
        Err(error) => Err(error.into()),
    }
}

fn configure_writer(connection: &Connection) -> Result<()> {
    harden(connection)?;
    if connection.is_readonly(MAIN_DB)? {
        return Err(StorageError::ReadOnlyDatabase);
    }
    let mode: String = connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(StorageError::Pragma("journal_mode"));
    }
    connection.execute_batch("PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON;")?;
    connection.pragma_update(None, "journal_size_limit", JOURNAL_SIZE_LIMIT_BYTES)?;
    // SQLite uses F_FULLFSYNC on macOS only when asked; without it a commit is not durable there.
    #[cfg(target_vendor = "apple")]
    connection.execute_batch("PRAGMA fullfsync = ON; PRAGMA checkpoint_fullfsync = ON;")?;
    verify_pragma(connection, "synchronous", 2)?;
    verify_pragma(connection, "foreign_keys", 1)?;
    Ok(())
}

pub(crate) fn open_reader(path: &Path) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(sqlite_path(path), flags)?;
    harden(&connection)?;
    connection.execute_batch("PRAGMA foreign_keys = ON;")?;
    Ok(connection)
}

/// Settings recommended by SQLite for databases that may have been modified by someone else:
/// the schema cannot run application-defined functions, and triggers and views (which the
/// library schema does not use) are disabled, so a planted trigger never runs on our writes.
fn harden(connection: &Connection) -> Result<()> {
    connection.busy_timeout(BUSY_TIMEOUT)?;
    for (option, value) in [
        (DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true),
        (DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false),
        (DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false),
        (DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, false),
    ] {
        if connection.set_db_config(option, value)? != value {
            return Err(StorageError::Pragma("db_config"));
        }
    }
    connection.execute_batch("PRAGMA cell_size_check = ON;")?;
    Ok(())
}

fn verify_pragma(connection: &Connection, name: &'static str, expected: i64) -> Result<()> {
    let value: i64 = connection.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))?;
    if value == expected {
        Ok(())
    } else {
        Err(StorageError::Pragma(name))
    }
}

/// Brings the schema to the latest version. Before the first pending migration of an existing
/// database a copy is written to `backups_dir`; an existing copy of the same version is reused,
/// so repeated failing attempts do not fill the disk. Returns the path of that copy.
pub(crate) fn migrate(
    connection: &mut Connection,
    migrations: &[&str],
    backups_dir: &Path,
) -> Result<Option<PathBuf>> {
    let supported = i64::try_from(migrations.len()).unwrap_or(i64::MAX);
    let current: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if current < 0 {
        return Err(StorageError::SchemaMismatch);
    }
    if current > supported {
        return Err(StorageError::SchemaTooNew {
            found: current,
            supported,
        });
    }
    if current == supported {
        return Ok(None);
    }

    let backup = if current > 0 {
        let reusable = backups_dir.join(format!("library-v{current}.db"));
        let path = if !reusable.exists() || is_valid_backup(&reusable, current) {
            reusable
        } else {
            backups_dir.join(format!("library-v{current}-{}.db", now_ms()))
        };
        if !path.exists() {
            backup_to(connection, &path)?;
        }
        Some(path)
    } else {
        None
    };

    let first_pending = usize::try_from(current).unwrap_or(usize::MAX);
    for (index, sql) in migrations.iter().enumerate().skip(first_pending) {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute_batch(sql)?;
        transaction.pragma_update(
            None,
            "user_version",
            i64::try_from(index + 1).unwrap_or(i64::MAX),
        )?;
        transaction.commit()?;
    }
    Ok(backup)
}

/// Compares the schema with the one the migrations produce. A database whose schema was
/// changed by anyone else (extra tables, triggers, views, altered definitions) is refused.
pub(crate) fn verify_schema(connection: &Connection, migrations: &[&str]) -> Result<()> {
    let expected = Connection::open_in_memory()?;
    for sql in migrations {
        expected.execute_batch(sql)?;
    }
    let expected_schema = schema_of(&expected)?;
    // `ANALYZE` and `PRAGMA optimize`, which SQLite recommends and database tools run, add
    // statistics tables with fixed definitions that only guide the query planner. Exactly the
    // definitions this SQLite version creates are accepted.
    expected.execute_batch("ANALYZE;")?;
    let statistics: Vec<SchemaEntry> = schema_of(&expected)?
        .into_iter()
        .filter(|entry| !expected_schema.contains(entry))
        .collect();
    let mut actual = schema_of(connection)?;
    actual.retain(|entry| !statistics.contains(entry));
    if actual == expected_schema {
        Ok(())
    } else {
        Err(StorageError::SchemaMismatch)
    }
}

fn is_valid_backup(path: &Path, version: i64) -> bool {
    let Ok(copy) = Connection::open_with_flags(
        sqlite_path(path),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return false;
    };
    let stored: rusqlite::Result<(i64, String)> = copy.query_row(
        "SELECT (SELECT user_version FROM pragma_user_version), \
         (SELECT quick_check FROM pragma_quick_check)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    );
    matches!(stored, Ok((found, check)) if found == version && check == "ok")
}

type SchemaEntry = (String, String, String, Option<String>);

/// Every schema object takes part in the comparison, including internal `sqlite_` ones, so an
/// object hidden behind such a name is detected too.
fn schema_of(connection: &Connection) -> Result<Vec<SchemaEntry>> {
    let mut statement = connection
        .prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name")?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Writes a transactionally consistent copy of the database with `VACUUM INTO`. The destination
/// is created first with `create_new`, so an existing file is never overwritten.
pub(crate) fn backup_to(connection: &Connection, destination: &Path) -> Result<()> {
    let target = sqlite_path(destination);
    let target = target
        .to_str()
        .ok_or_else(|| StorageError::NonUtf8Path(destination.to_path_buf()))?
        .to_owned();
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(io_error(parent))?;
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(io_error(destination))?;
    if let Err(error) = connection.execute("VACUUM INTO ?1", [target]) {
        let _ = fs::remove_file(destination);
        return Err(error.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn writer(dir: &Path) -> Connection {
        create_writer(&dir.join("db.sqlite")).unwrap()
    }

    #[test]
    fn writer_applies_wal_full_sync_foreign_keys_and_hardening() {
        let dir = tempfile::tempdir().unwrap();
        let connection = writer(dir.path());
        let mode: String = connection
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        verify_pragma(&connection, "synchronous", 2).unwrap();
        verify_pragma(&connection, "foreign_keys", 1).unwrap();
        verify_pragma(&connection, "trusted_schema", 0).unwrap();
        verify_pragma(&connection, "cell_size_check", 1).unwrap();
        let application_id: i32 = connection
            .query_row("PRAGMA application_id", [], |row| row.get(0))
            .unwrap();
        assert_eq!(application_id, APPLICATION_ID);
        assert!(
            !connection
                .db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER)
                .unwrap()
        );
        assert!(
            !connection
                .db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW)
                .unwrap()
        );
        assert!(
            connection
                .db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE)
                .unwrap()
        );
        verify_pragma(&connection, "journal_size_limit", JOURNAL_SIZE_LIMIT_BYTES).unwrap();
    }

    #[test]
    fn a_retry_after_failed_migrations_succeeds_and_reuses_the_backup() {
        let dir = tempfile::tempdir().unwrap();
        let backups = dir.path().join("backups");
        let mut connection = writer(dir.path());
        migrate(
            &mut connection,
            &["CREATE TABLE a (x INTEGER) STRICT;"],
            &backups,
        )
        .unwrap();
        let broken = [
            "CREATE TABLE a (x INTEGER) STRICT;",
            "CREATE TABLE a (y INTEGER) STRICT;",
        ];
        assert!(migrate(&mut connection, &broken, &backups).is_err());
        let fixed = [
            "CREATE TABLE a (x INTEGER) STRICT;",
            "CREATE TABLE b (y INTEGER) STRICT;",
        ];
        let backup = migrate(&mut connection, &fixed, &backups).unwrap().unwrap();
        assert_eq!(backup, backups.join("library-v1.db"));
        assert_eq!(fs::read_dir(&backups).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn sqlite_paths_use_the_verbatim_form_on_windows() {
        for (input, expected) in [
            (r"C:\music\lib\library.db", r"\\?\C:\music\lib\library.db"),
            (r"C:\", r"\\?\C:\"),
            (
                r"\\server\share\lib\library.db",
                r"\\?\UNC\server\share\lib\library.db",
            ),
            (r"\\?\C:\lib\library.db", r"\\?\C:\lib\library.db"),
            (
                r"C:\music\lib\..\other\library.db",
                r"\\?\C:\music\other\library.db",
            ),
            (r"C:\music\.\library.db", r"\\?\C:\music\library.db"),
            (r"C:\music\..", r"\\?\C:\"),
            (r"\\.\C:\lib\library.db", r"\\?\C:\lib\library.db"),
        ] {
            assert_eq!(
                sqlite_path(Path::new(input)),
                PathBuf::from(expected),
                "{input}"
            );
        }
    }

    #[test]
    fn foreign_keys_are_enforced_on_our_connections() {
        let dir = tempfile::tempdir().unwrap();
        let mut connection = writer(dir.path());
        migrate(&mut connection, MIGRATIONS, dir.path()).unwrap();
        let result = connection.execute(
            "INSERT INTO playlist_items (playlist_id, track_id, position, added_at_ms) \
             VALUES ('missing', 'missing', 0, 0)",
            [],
        );
        assert!(result.is_err());
    }

    #[test]
    fn a_foreign_database_is_refused_before_it_is_modified() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let foreign = Connection::open(&path).unwrap();
        foreign
            .execute_batch("CREATE TABLE items (id INTEGER);")
            .unwrap();
        drop(foreign);

        assert!(matches!(
            open_writer(&path, MIGRATIONS),
            Err(StorageError::ForeignDatabase)
        ));
        let check = Connection::open(&path).unwrap();
        let mode: String = check
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        let version: i64 = check
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!((mode.as_str(), version), ("delete", 0));
    }

    #[test]
    fn bundled_sqlite_has_fts5_compiled_in() {
        let connection = Connection::open_in_memory().unwrap();
        let mut statement = connection.prepare("PRAGMA compile_options").unwrap();
        let options: Vec<String> = statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<std::result::Result<_, _>>()
            .unwrap();
        assert!(
            options.iter().any(|option| option == "ENABLE_FTS5"),
            "{options:?}"
        );
    }

    #[test]
    fn migrations_run_once_and_back_up_existing_databases_once_per_version() {
        let dir = tempfile::tempdir().unwrap();
        let backups = dir.path().join("backups");
        let first = ["CREATE TABLE a (x INTEGER) STRICT;"];
        let both = [
            "CREATE TABLE a (x INTEGER) STRICT;",
            "CREATE TABLE b (y INTEGER) STRICT;",
        ];

        let mut connection = writer(dir.path());
        assert_eq!(migrate(&mut connection, &first, &backups).unwrap(), None);
        connection.execute("INSERT INTO a VALUES (7)", []).unwrap();
        assert_eq!(migrate(&mut connection, &first, &backups).unwrap(), None);

        let backup = migrate(&mut connection, &both, &backups).unwrap().unwrap();
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 2);

        let copy = Connection::open(&backup).unwrap();
        let copied_version: i64 = copy
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        let copied_value: i64 = copy
            .query_row("SELECT x FROM a", [], |row| row.get(0))
            .unwrap();
        assert_eq!((copied_version, copied_value), (1, 7));
    }

    #[test]
    fn repeated_failing_migrations_do_not_accumulate_backups() {
        let dir = tempfile::tempdir().unwrap();
        let backups = dir.path().join("backups");
        let mut connection = writer(dir.path());
        migrate(
            &mut connection,
            &["CREATE TABLE a (x INTEGER) STRICT;"],
            &backups,
        )
        .unwrap();
        let broken = [
            "CREATE TABLE a (x INTEGER) STRICT;",
            "CREATE TABLE a (y INTEGER) STRICT;",
        ];
        for _ in 0..3 {
            assert!(migrate(&mut connection, &broken, &backups).is_err());
        }
        assert_eq!(fs::read_dir(&backups).unwrap().count(), 1);
    }

    #[test]
    fn a_failing_migration_is_rolled_back_completely() {
        let dir = tempfile::tempdir().unwrap();
        let mut connection = writer(dir.path());
        let broken = ["CREATE TABLE a (x INTEGER) STRICT; CREATE TABLE a (y INTEGER) STRICT;"];
        assert!(migrate(&mut connection, &broken, dir.path()).is_err());
        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        let tables: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name = 'a'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!((version, tables), (0, 0));
    }

    #[test]
    fn newer_or_negative_schema_versions_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut connection = writer(dir.path());
        connection.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(
            migrate(&mut connection, MIGRATIONS, dir.path()),
            Err(StorageError::SchemaTooNew { found: 99, .. })
        ));
        connection.pragma_update(None, "user_version", -1).unwrap();
        assert!(matches!(
            migrate(&mut connection, MIGRATIONS, dir.path()),
            Err(StorageError::SchemaMismatch)
        ));
    }

    #[test]
    fn schema_changes_made_by_others_are_detected() {
        let dir = tempfile::tempdir().unwrap();
        let mut connection = writer(dir.path());
        migrate(&mut connection, MIGRATIONS, dir.path()).unwrap();
        verify_schema(&connection, MIGRATIONS).unwrap();
        connection
            .execute_batch("CREATE TABLE extra (x INTEGER);")
            .unwrap();
        assert!(matches!(
            verify_schema(&connection, MIGRATIONS),
            Err(StorageError::SchemaMismatch)
        ));
    }
}
