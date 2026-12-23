// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs;
use std::path::{Path, PathBuf};

use spotless_core::{AudioContainer, AudioProperties, NewTrack, TrackId};
use spotless_storage::{DeleteOutcome, GcOutcome, GcReport, Library, OpenReport, StorageError};

fn track(container: AudioContainer) -> NewTrack {
    NewTrack {
        title: "Song".into(),
        artists: vec!["Artist".into()],
        album: None,
        track_number: None,
        disc_number: None,
        duration_ms: None,
        cover: None,
        audio: AudioProperties {
            container,
            codec: container.extension().into(),
            bitrate_kbps: None,
            sample_rate_hz: None,
            channels: None,
            lossless: false,
        },
    }
}

fn import(library: &Library, bytes: &[u8]) -> TrackId {
    library
        .import(&mut &bytes[..], &track(AudioContainer::Mp3))
        .unwrap()
        .track_id
}

fn pool_name(bytes: &[u8], container: AudioContainer) -> String {
    format!("{}.{}", blake3::hash(bytes).to_hex(), container.extension())
}

fn raw(root: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(root.join("library.db")).unwrap()
}

fn plant_pending(root: &Path, bytes: &[u8], container: AudioContainer) {
    raw(root)
        .execute(
            "INSERT INTO pending_files (content_hash, container, recorded_at_ms) VALUES (?1, ?2, 0)",
            [blake3::hash(bytes).to_hex().to_string(), container.extension().to_owned()],
        )
        .unwrap();
}

fn names(dir: &Path) -> Vec<std::ffi::OsString> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    names
}

/// Restores a database copy taken before `newer` was imported, so its pool file is unindexed.
/// Returns the library root and that file.
fn library_with_unindexed_file(dir: &Path, newer: &[u8]) -> (PathBuf, PathBuf) {
    let root = dir.join("lib");
    let backup = dir.join("backup.db");
    {
        let library = Library::create(&root).unwrap();
        import(&library, b"older song");
        library.backup_database(&backup).unwrap();
        import(&library, newer);
    }
    for name in ["library.db", "library.db-wal", "library.db-shm"] {
        let _ = fs::remove_file(root.join(name));
    }
    fs::copy(&backup, root.join("library.db")).unwrap();
    let file = root
        .join("tracks")
        .join(pool_name(newer, AudioContainer::Mp3));
    (root, file)
}

/// Keeps another process from reading `path` while it lives.
struct ReadBlock {
    #[cfg(windows)]
    _holder: fs::File,
    #[cfg(unix)]
    path: PathBuf,
}

impl ReadBlock {
    #[cfg(windows)]
    fn new(path: &Path) -> Self {
        use std::os::windows::fs::OpenOptionsExt;
        let holder = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .unwrap();
        Self { _holder: holder }
    }

    #[cfg(unix)]
    fn new(path: &Path) -> Self {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
        Self {
            path: path.to_path_buf(),
        }
    }
}

#[cfg(unix)]
impl Drop for ReadBlock {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(0o644));
    }
}

#[test]
fn the_result_types_are_nameable() {
    let _: Option<(DeleteOutcome, GcOutcome, OpenReport)> = None;
}

#[test]
fn a_failed_reimport_of_an_unindexed_file_never_makes_it_collectable() {
    let dir = tempfile::tempdir().unwrap();
    let (root, file) = library_with_unindexed_file(dir.path(), b"newer song");
    let library = Library::open(&root).unwrap();
    assert_eq!(
        library.gc_report().unwrap().unindexed_files,
        vec![file.clone()]
    );

    let block = ReadBlock::new(&file);
    // Fails wherever the block works; a superuser can still read the file, and then the
    // import must succeed instead.
    let result = library.import(&mut &b"newer song"[..], &track(AudioContainer::Mp3));
    drop(block);

    let report = library.gc_report().unwrap();
    assert!(report.removable_files.is_empty(), "{report:?}");
    assert!(library.remove_orphans().unwrap().removed.is_empty());
    assert_eq!(fs::read(&file).unwrap(), b"newer song");
    if result.is_err() {
        assert_eq!(report.unindexed_files, vec![file]);
    }
}

#[test]
fn a_reimport_of_an_unindexed_file_indexes_it_without_pending_records() {
    let dir = tempfile::tempdir().unwrap();
    let (root, file) = library_with_unindexed_file(dir.path(), b"newer song");
    let library = Library::open(&root).unwrap();
    let outcome = library
        .import(&mut &b"newer song"[..], &track(AudioContainer::Mp3))
        .unwrap();
    assert!(outcome.created);
    assert_eq!(library.track_path(outcome.track_id).unwrap(), Some(file));
    assert_eq!(library.gc_report().unwrap(), GcReport::default());
    let pending: i64 = raw(&root)
        .query_row("SELECT count(*) FROM pending_files", [], |row| row.get(0))
        .unwrap();
    assert_eq!(pending, 0);
    assert!(names(&root.join("pending")).is_empty());
    assert!(names(&root.join("staging")).is_empty());
}

#[test]
fn opening_a_folder_with_another_programs_database_leaves_it_as_it_was() {
    use rusqlite::config::DbConfig;

    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("other");
    fs::create_dir(&folder).unwrap();
    // Another program's database in WAL mode, closed without a checkpoint, as after a crash.
    let foreign = raw(&folder);
    foreign
        .set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
        .unwrap();
    let mode: String = foreign
        .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    foreign
        .execute_batch("CREATE TABLE items (id INTEGER PRIMARY KEY, path BLOB); INSERT INTO items (path) VALUES (x'00');")
        .unwrap();
    drop(foreign);
    let before = names(&folder);
    assert!(before.contains(&"library.db-wal".into()), "{before:?}");
    let database = fs::read(folder.join("library.db")).unwrap();
    let wal = fs::read(folder.join("library.db-wal")).unwrap();

    assert!(matches!(
        Library::open(&folder),
        Err(StorageError::ForeignDatabase)
    ));
    assert_eq!(names(&folder), before);
    assert_eq!(fs::read(folder.join("library.db")).unwrap(), database);
    assert_eq!(fs::read(folder.join("library.db-wal")).unwrap(), wal);
}

#[test]
fn a_reimport_replaces_a_damaged_unindexed_file_without_pending_records() {
    let dir = tempfile::tempdir().unwrap();
    let (root, file) = library_with_unindexed_file(dir.path(), b"newer song");
    fs::write(&file, b"damaged").unwrap();
    let library = Library::open(&root).unwrap();
    let outcome = library
        .import(&mut &b"newer song"[..], &track(AudioContainer::Mp3))
        .unwrap();
    assert!(outcome.created);
    assert_eq!(fs::read(&file).unwrap(), b"newer song");
    assert_eq!(library.gc_report().unwrap(), GcReport::default());
    assert!(names(&root.join("pending")).is_empty());
}

#[test]
fn opening_a_cleanly_closed_foreign_wal_database_leaves_it_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("other");
    fs::create_dir(&folder).unwrap();
    let foreign = raw(&folder);
    let mode: String = foreign
        .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    foreign
        .execute_batch("CREATE TABLE items (id INTEGER PRIMARY KEY);")
        .unwrap();
    drop(foreign);
    let before = names(&folder);
    let database = fs::read(folder.join("library.db")).unwrap();

    assert!(matches!(
        Library::open(&folder),
        Err(StorageError::ForeignDatabase)
    ));
    assert_eq!(names(&folder), before);
    assert_eq!(fs::read(folder.join("library.db")).unwrap(), database);
}

#[test]
fn refusing_a_library_database_leaves_no_journal_files_behind() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    drop({
        let library = Library::create(&root).unwrap();
        import(&library, b"song");
        library
    });
    // A newer version of the application, then a schema changed by another program.
    raw(&root).pragma_update(None, "user_version", 99).unwrap();
    let before = names(&root);
    assert!(matches!(
        Library::open(&root),
        Err(StorageError::SchemaTooNew { found: 99, .. })
    ));
    assert_eq!(names(&root), before);

    raw(&root)
        .execute_batch("PRAGMA user_version = 1; CREATE TABLE extra (x INTEGER);")
        .unwrap();
    assert!(matches!(
        Library::open(&root),
        Err(StorageError::SchemaMismatch)
    ));
    assert_eq!(names(&root), before);
}

#[test]
fn opening_a_folder_with_a_file_named_like_the_database_leaves_it_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("documents");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("library.db"), b"a text file, not a database").unwrap();
    assert!(Library::open(&folder).is_err());
    assert_eq!(names(&folder), vec![std::ffi::OsString::from("library.db")]);
    assert_eq!(
        fs::read(folder.join("library.db")).unwrap(),
        b"a text file, not a database"
    );
}

#[test]
fn statistics_from_analyze_and_optimize_keep_the_library_openable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    drop({
        let library = Library::create(&root).unwrap();
        for index in 0..20 {
            import(&library, format!("song {index}").as_bytes());
        }
        library
    });
    raw(&root).execute_batch("ANALYZE;").unwrap();
    drop(Library::open(&root).unwrap());
    raw(&root)
        .execute_batch("DROP TABLE sqlite_stat1; PRAGMA optimize = 0x10002;")
        .unwrap();
    let library = Library::open(&root).unwrap();
    assert_eq!(library.tracks(100, 0).unwrap().len(), 20);
}

#[test]
fn a_statistics_table_with_another_definition_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    drop({
        let library = Library::create(&root).unwrap();
        import(&library, b"song");
        library
    });
    raw(&root)
        .execute_batch(
            "ANALYZE; PRAGMA writable_schema = ON; \
             UPDATE sqlite_schema SET sql = 'CREATE TABLE sqlite_stat1(tbl,idx,stat,extra)' \
             WHERE name = 'sqlite_stat1';",
        )
        .unwrap();
    assert!(matches!(
        Library::open(&root),
        Err(StorageError::SchemaMismatch)
    ));
}

#[test]
fn a_directory_named_like_a_marker_does_not_block_opening() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    drop(Library::create(&root).unwrap());
    let entry = root
        .join("pending")
        .join(format!("{}.flac", "cd".repeat(32)));
    fs::create_dir(&entry).unwrap();
    let library = Library::open(&root).unwrap();
    assert!(entry.is_dir());
    assert_eq!(library.gc_report().unwrap(), GcReport::default());
}

#[test]
fn an_empty_database_left_by_a_crash_during_create_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    fs::create_dir_all(root.join("tracks")).unwrap();
    fs::write(root.join("library.lock"), b"").unwrap();
    fs::write(root.join("library.db"), b"").unwrap();
    assert!(matches!(
        Library::open(&root),
        Err(StorageError::NotALibrary)
    ));
    drop(Library::create(&root).unwrap());
    Library::open(&root).unwrap();

    let other = dir.path().join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("library.db"), b"").unwrap();
    fs::write(other.join("library.db-wal"), b"log").unwrap();
    assert!(matches!(
        Library::create(&other),
        Err(StorageError::DirectoryNotEmpty)
    ));
}

/// `quick_check` does not compare index entries with table rows. With one key in the
/// content-hash index changed, a second row for the same file can be inserted; deleting it must
/// keep the file that the first row still uses.
#[test]
fn deleting_a_duplicate_row_behind_a_damaged_index_keeps_the_shared_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    let original = {
        let library = Library::create(&root).unwrap();
        import(&library, b"precious")
    };
    let database = root.join("library.db");
    assert!(!root.join("library.db-wal").exists());
    // The second automatic index of `tracks` enforces `content_hash UNIQUE`.
    let (root_page, page_size): (i64, i64) = raw(&root)
        .query_row(
            "SELECT (SELECT rootpage FROM sqlite_schema \
             WHERE name = 'sqlite_autoindex_tracks_2'), (SELECT page_size FROM pragma_page_size)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let (root_page, page_size) = (
        usize::try_from(root_page).unwrap(),
        usize::try_from(page_size).unwrap(),
    );
    let mut bytes = fs::read(&database).unwrap();
    let page = &mut bytes[(root_page - 1) * page_size..root_page * page_size];
    let hash = blake3::hash(b"precious").to_hex().to_string();
    let at = page
        .windows(64)
        .position(|window| window == hash.as_bytes())
        .expect("the key is stored in the index root page");
    page[at + 63] = if page[at + 63] == b'0' { b'1' } else { b'0' };
    fs::write(&database, bytes).unwrap();

    let library = match Library::open(&root) {
        Ok(library) => library,
        // A future SQLite may detect the damage, which is just as safe.
        Err(StorageError::DatabaseCorrupt) => return,
        Err(error) => panic!("{error:?}"),
    };
    let duplicate = library
        .import(&mut &b"precious"[..], &track(AudioContainer::Mp3))
        .unwrap();
    assert!(duplicate.created, "the damaged index hides the first row");
    let outcome = library.delete_track(duplicate.track_id).unwrap();
    assert!(!outcome.file_removed);
    let path = library.track_path(original).unwrap().unwrap();
    assert_eq!(fs::read(path).unwrap(), b"precious");
    assert!(library.remove_orphans().unwrap().removed.is_empty());
}

#[test]
fn stale_pending_records_from_an_older_database_never_delete_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    drop({
        let library = Library::create(&root).unwrap();
        import(&library, b"current song");
        library
    });
    // An older copy of the database could hold a pending record for a file that a newer
    // database has since committed; no marker exists for it.
    let connection = raw(&root);
    connection.execute("DELETE FROM tracks", []).unwrap();
    drop(connection);
    plant_pending(&root, b"current song", AudioContainer::Mp3);

    let library = Library::open(&root).unwrap();
    let report = library.gc_report().unwrap();
    assert!(report.removable_files.is_empty());
    assert_eq!(report.unindexed_files.len(), 1);
    assert!(library.remove_orphans().unwrap().removed.is_empty());
    assert!(
        root.join("tracks")
            .join(pool_name(b"current song", AudioContainer::Mp3))
            .exists()
    );
}

#[test]
fn an_interrupted_import_under_another_container_stays_collectable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    drop(Library::create(&root).unwrap());
    // State after a crash between moving the file into the pool and committing its track.
    let bytes = b"same bytes";
    plant_pending(&root, bytes, AudioContainer::Ogg);
    fs::write(
        root.join("tracks")
            .join(pool_name(bytes, AudioContainer::Ogg)),
        bytes,
    )
    .unwrap();
    fs::write(
        root.join("pending")
            .join(pool_name(bytes, AudioContainer::Ogg)),
        b"",
    )
    .unwrap();

    let library = Library::open(&root).unwrap();
    let outcome = library
        .import(&mut &bytes[..], &track(AudioContainer::Mp3))
        .unwrap();
    assert!(outcome.created);
    let leftover = root
        .join("tracks")
        .join(pool_name(bytes, AudioContainer::Ogg));
    assert_eq!(
        library.gc_report().unwrap().removable_files,
        vec![leftover.clone()]
    );
    assert_eq!(
        library.remove_orphans().unwrap().removed,
        vec![leftover.clone()]
    );
    assert!(
        library
            .track_path(outcome.track_id)
            .unwrap()
            .unwrap()
            .exists()
    );
}

#[test]
fn a_failed_open_does_not_block_creating_a_library() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("empty");
    fs::create_dir(&root).unwrap();
    assert!(matches!(
        Library::open(&root),
        Err(StorageError::NotALibrary)
    ));
    Library::create(&root).unwrap();
}

#[test]
fn a_database_with_our_application_id_but_a_foreign_schema_is_not_modified() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    fs::create_dir(&root).unwrap();
    let foreign = raw(&root);
    foreign
        .execute_batch("PRAGMA application_id = 1397771347; CREATE TABLE items (id INTEGER);")
        .unwrap();
    drop(foreign);

    assert!(matches!(
        Library::open(&root),
        Err(StorageError::SchemaMismatch)
    ));
    let check = raw(&root);
    let mode: String = check
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    let version: i64 = check
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!((mode.as_str(), version), ("delete", 0));
}

#[test]
fn a_read_only_write_ahead_log_is_detected_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("lib");
    let copy = dir.path().join("copy");
    let library = Library::create(&source).unwrap();
    import(&library, b"song");
    fs::create_dir(&copy).unwrap();
    for name in ["library.db", "library.db-wal"] {
        fs::copy(source.join(name), copy.join(name)).unwrap();
    }
    drop(library);
    let wal = copy.join("library.db-wal");
    let mut permissions = fs::metadata(&wal).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&wal, permissions.clone()).unwrap();

    let result = Library::open(&copy);

    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&wal, permissions).unwrap();
    assert!(
        matches!(result, Err(StorageError::ReadOnlyDatabase)),
        "{:?}",
        result.err()
    );
}

#[cfg(windows)]
mod windows {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::process::Command;

    use super::*;

    fn junction(link: &Path, target: &Path) {
        let output = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    #[test]
    fn a_pool_directory_replaced_while_open_stops_deletions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        let library = Library::create(&root).unwrap();
        let id = import(&library, b"song");
        let name = pool_name(b"song", AudioContainer::Mp3);
        let outside = dir.path().join("elsewhere");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join(&name), b"song").unwrap();

        let moved = dir.path().join("moved-tracks");
        fs::rename(root.join("tracks"), &moved).unwrap();
        junction(&root.join("tracks"), &outside);
        let result = library.delete_track(id);
        fs::remove_dir(root.join("tracks")).unwrap();
        fs::rename(&moved, root.join("tracks")).unwrap();

        assert!(
            matches!(result, Err(StorageError::UnsafeDirectory(_))),
            "{result:?}"
        );
        assert!(outside.join(&name).exists());
        assert!(library.track(id).unwrap().is_some());
    }

    #[test]
    fn garbage_collection_refuses_a_pool_directory_replaced_while_open() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        let library = Library::create(&root).unwrap();
        import(&library, b"song");
        let outside = dir.path().join("elsewhere");
        fs::create_dir(&outside).unwrap();
        let moved = dir.path().join("moved-tracks");
        fs::rename(root.join("tracks"), &moved).unwrap();
        junction(&root.join("tracks"), &outside);
        let result = library.remove_orphans();
        let report = library.gc_report();
        fs::remove_dir(root.join("tracks")).unwrap();
        fs::rename(&moved, root.join("tracks")).unwrap();
        assert!(
            matches!(result, Err(StorageError::UnsafeDirectory(_))),
            "{result:?}"
        );
        assert!(
            matches!(report, Err(StorageError::UnsafeDirectory(_))),
            "{report:?}"
        );
    }

    #[test]
    fn a_repair_blocked_by_another_program_is_retried_on_the_next_open() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        let id = {
            let library = Library::create(&root).unwrap();
            import(&library, b"precious")
        };
        let target = root
            .join("tracks")
            .join(pool_name(b"precious", AudioContainer::Mp3));
        fs::write(&target, b"PRECIOUS").unwrap();
        let staged = root
            .join("staging")
            .join(format!("{}.part", uuid::Uuid::now_v7()));
        fs::write(&staged, b"precious").unwrap();

        let holder = fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2)
            .open(&target)
            .unwrap();
        let library = Library::open(&root).unwrap();
        assert_eq!(library.open_report().kept_staging_files, 1);
        assert!(staged.exists());
        drop(library);
        drop(holder);

        let library = Library::open(&root).unwrap();
        assert_eq!(library.open_report().restored_files, 1);
        assert_eq!(
            fs::read(library.track_path(id).unwrap().unwrap()).unwrap(),
            b"precious"
        );
    }

    fn hold_without_delete_sharing(path: &Path) -> fs::File {
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0x1 | 0x2)
            .open(path)
            .unwrap()
    }

    #[test]
    fn a_stale_marker_held_by_another_program_does_not_block_opening() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        drop(Library::create(&root).unwrap());
        let marker = root
            .join("pending")
            .join(format!("{}.mp3", "ef".repeat(32)));
        fs::write(&marker, b"").unwrap();
        let holder = hold_without_delete_sharing(&marker);
        let library = Library::open(&root).unwrap();
        drop(holder);
        drop(library);
        drop(Library::open(&root).unwrap());
        assert!(!marker.exists(), "removed on the next open");
    }

    #[test]
    fn an_import_whose_marker_cannot_be_removed_fails_before_committing_the_track() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        let library = Library::create(&root).unwrap();
        let marker = root
            .join("pending")
            .join(pool_name(b"song", AudioContainer::Mp3));
        fs::write(&marker, b"").unwrap();
        let holder = hold_without_delete_sharing(&marker);
        let result = library.import(&mut &b"song"[..], &track(AudioContainer::Mp3));
        drop(holder);
        assert!(result.is_err());
        assert!(library.tracks(10, 0).unwrap().is_empty());
        // The failed import wrote the file, so it is collectable.
        assert_eq!(library.remove_orphans().unwrap().removed.len(), 1);
        assert!(names(&root.join("tracks")).is_empty());
        assert!(names(&root.join("pending")).is_empty());
    }

    /// A marker that outlived its record would let a restored backup that still holds the
    /// record delete a file that the newer database used.
    #[test]
    fn a_track_is_never_committed_while_its_marker_remains() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        let backup = dir.path().join("backup.db");
        drop(Library::create(&root).unwrap());
        // What an import that failed after moving its file into the pool leaves behind.
        let file = root
            .join("tracks")
            .join(pool_name(b"song", AudioContainer::Mp3));
        fs::write(&file, b"song").unwrap();
        plant_pending(&root, b"song", AudioContainer::Mp3);
        let marker = root
            .join("pending")
            .join(pool_name(b"song", AudioContainer::Mp3));
        fs::write(&marker, b"").unwrap();
        let library = Library::open(&root).unwrap();
        library.backup_database(&backup).unwrap();

        let holder = hold_without_delete_sharing(&marker);
        let result = library.import(&mut &b"song"[..], &track(AudioContainer::Mp3));
        drop(holder);
        assert!(result.is_err());
        assert!(library.tracks(10, 0).unwrap().is_empty());
        library
            .import(&mut &b"song"[..], &track(AudioContainer::Mp3))
            .unwrap();
        assert!(!marker.exists());
        drop(library);

        for name in ["library.db", "library.db-wal", "library.db-shm"] {
            let _ = fs::remove_file(root.join(name));
        }
        fs::copy(&backup, root.join("library.db")).unwrap();
        let library = Library::open(&root).unwrap();
        assert!(library.remove_orphans().unwrap().removed.is_empty());
        assert_eq!(fs::read(&file).unwrap(), b"song");
    }

    #[test]
    fn a_deletion_whose_marker_cannot_be_removed_keeps_its_record_for_later() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        let library = Library::create(&root).unwrap();
        let id = import(&library, b"song");
        let marker = root
            .join("pending")
            .join(pool_name(b"song", AudioContainer::Mp3));
        fs::write(&marker, b"").unwrap();
        let holder = hold_without_delete_sharing(&marker);
        assert!(library.delete_track(id).unwrap().file_removed);
        drop(holder);
        let pending = || -> i64 {
            raw(&root)
                .query_row("SELECT count(*) FROM pending_files", [], |row| row.get(0))
                .unwrap()
        };
        assert_eq!(pending(), 1);
        library.remove_orphans().unwrap();
        assert_eq!(pending(), 0);
        assert!(names(&root.join("pending")).is_empty());
    }

    #[test]
    fn a_failed_repair_of_a_damaged_unindexed_file_keeps_it() {
        let dir = tempfile::tempdir().unwrap();
        let (root, file) = library_with_unindexed_file(dir.path(), b"newer song");
        fs::write(&file, b"damaged").unwrap();
        let library = Library::open(&root).unwrap();
        let holder = hold_without_delete_sharing(&file);
        let result = library.import(&mut &b"newer song"[..], &track(AudioContainer::Mp3));
        drop(holder);
        assert!(result.is_err());
        assert!(library.gc_report().unwrap().removable_files.is_empty());
        assert!(library.remove_orphans().unwrap().removed.is_empty());
        assert_eq!(fs::read(&file).unwrap(), b"damaged");
    }

    #[test]
    fn a_root_that_is_not_unicode_is_refused_before_anything_is_created() {
        let dir = tempfile::tempdir().unwrap();
        let root: PathBuf = dir.path().join(OsString::from_wide(&[0x6C, 0xD800, 0x62]));
        assert!(matches!(
            Library::create(&root),
            Err(StorageError::NonUtf8Path(_))
        ));
        assert!(!root.exists());
        fs::create_dir(&root).unwrap();
        assert!(matches!(
            Library::create(&root),
            Err(StorageError::NonUtf8Path(_))
        ));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    }

    #[test]
    fn a_backup_path_that_is_not_unicode_is_refused_without_side_effects() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("lib")).unwrap();
        let name = OsString::from_wide(&[0x62, 0xD800, 0x2E, 0x64, 0x62]);
        let destination: PathBuf = dir.path().join(name);
        assert!(matches!(
            library.backup_database(&destination),
            Err(StorageError::NonUtf8Path(_))
        ));
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            1,
            "no file was created next to the library"
        );
    }
}

#[test]
fn a_backup_path_with_parent_components_is_written_where_it_resolves() {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(dir.path().join("lib")).unwrap();
    import(&library, b"song");
    fs::create_dir_all(dir.path().join("a").join("b")).unwrap();
    let destination = dir.path().join("a").join("b").join("..").join("copy.db");

    library.backup_database(&destination).unwrap();

    let copy = dir.path().join("a").join("copy.db");
    assert!(
        fs::metadata(&copy).unwrap().len() > 0,
        "an empty file at the resolved path"
    );
    assert!(
        !dir.path().join("a").join("b").join("copy.db").exists(),
        "a copy at the unresolved path"
    );
    let tracks: i64 = rusqlite::Connection::open(&copy)
        .unwrap()
        .query_row("SELECT count(*) FROM tracks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(tracks, 1);
}

#[test]
fn opening_a_folder_that_is_not_a_library_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    fs::create_dir(&music).unwrap();
    fs::write(music.join("song.mp3"), b"user file").unwrap();
    assert!(matches!(
        Library::open(&music),
        Err(StorageError::NotALibrary)
    ));
    assert_eq!(fs::read_dir(&music).unwrap().count(), 1);
}

#[test]
fn closing_after_concurrent_use_is_quick() {
    let dir = tempfile::tempdir().unwrap();
    let library = std::sync::Arc::new(Library::create(dir.path().join("lib")).unwrap());
    let workers: Vec<_> = (0..6)
        .map(|worker| {
            let library = std::sync::Arc::clone(&library);
            std::thread::spawn(move || {
                for item in 0..5 {
                    import(&library, format!("{worker}-{item}").as_bytes());
                    library.tracks(100, 0).unwrap();
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().unwrap();
    }
    let library = std::sync::Arc::into_inner(library).unwrap();
    let started = std::time::Instant::now();
    drop(library);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    assert!(!dir.path().join("lib").join("library.db-wal").exists());
}

#[test]
fn a_database_with_damaged_table_pages_is_refused_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    drop({
        let library = Library::create(&root).unwrap();
        for index in 0..200 {
            import(&library, format!("song {index}").as_bytes());
        }
        library
    });
    // Page 1 holds the header and the schema table; every later page holds table and index
    // data, so overwriting them damages the tables while the schema stays readable.
    let database = root.join("library.db");
    let mut bytes = fs::read(&database).unwrap();
    let page_size = usize::from(u16::from_be_bytes([bytes[16], bytes[17]]));
    assert!(
        bytes.len() > page_size * 4,
        "the database spans several pages"
    );
    for byte in &mut bytes[page_size..] {
        *byte = 0xA5;
    }
    fs::write(&database, bytes).unwrap();

    let result = Library::open(&root);
    assert!(
        matches!(
            result,
            Err(StorageError::DatabaseCorrupt) | Err(StorageError::Sqlite(_))
        ),
        "{:?}",
        result.err()
    );
    assert_eq!(
        fs::read_dir(root.join("tracks")).unwrap().count(),
        200,
        "nothing was deleted"
    );
}
