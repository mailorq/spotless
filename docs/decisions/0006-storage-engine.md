# 0006 Library database engine and schema management

Date verified: 2026-10-19 (crates.io API, docs.rs, sqlite.org, the rusqlite repository at tag v0.40.2); lock handle and log size findings 2026-10-27 (bundled SQLite 3.53.2 sources, measurements on Windows 11)

## Finding

- rusqlite 0.40.2 (MIT) depends on libsqlite3-sys 0.38.2 and bundles SQLite 3.53.2. rusqlite declares no `rust-version`; 0.40.0 and 0.40.1 used `cfg_select!`, which needs Rust 1.95, while 0.40.2 added a local shim and builds with the pinned toolchain 1.93.1. The workspace minimum of Rust 1.90 is not tested for this crate.
- The bundled build compiles SQLite with `SQLITE_ENABLE_FTS5`, `SQLITE_DEFAULT_FOREIGN_KEYS=1`, `SQLITE_THREADSAFE=1`, `SQLITE_ENABLE_JSON1`, `SQLITE_USE_URI`, `SQLITE_ENABLE_LOAD_EXTENSION=1`, `SQLITE_ENABLE_FTS3`, `SQLITE_ENABLE_RTREE` and `SQLITE_ENABLE_DBSTAT_VTAB` (libsqlite3-sys/build.rs at tag v0.40.2).
- WAL with `synchronous = NORMAL` stays consistent but a committed transaction can roll back after a power loss; `synchronous = FULL` is durable in WAL mode. WAL does not work over a network filesystem. `journal_mode = WAL` is persistent. On macOS, SQLite uses `F_FULLFSYNC` only when `PRAGMA fullfsync` is on (default off). `journal_size_limit` defaults to no limit (sqlite.org/wal.html, sqlite.org/pragma.html).
- `PRAGMA foreign_keys` is per connection and a no-op inside a transaction. `user_version` is an application integer at offset 60 of the header; `application_id` is a 32-bit integer at offset 68 intended to identify the application file format.
- `VACUUM INTO` (since SQLite 3.27.0) writes a consistent snapshot of a live database to a new or empty file and cannot run inside a transaction.
- A read-only connection cannot checkpoint the WAL. When the last connection to close is read-only, recent commits stay in `library.db-wal` and `library.db` alone does not contain them.
- Without `AUTOINCREMENT`, SQLite assigns max(rowid)+1, so the id of a deleted last row is reused; with it, ids are never reused (sqlite.org/autoinc.html).
- rusqlite 0.40.2 exposes `Connection::set_db_config` with `SQLITE_DBCONFIG_DEFENSIVE`, `SQLITE_DBCONFIG_TRUSTED_SCHEMA`, `SQLITE_DBCONFIG_ENABLE_TRIGGER` and `SQLITE_DBCONFIG_ENABLE_VIEW`. Foreign key actions keep working with triggers disabled (covered by tests).
- SQLite on Windows opens long paths only in the `\\?\` form; std file operations handle long paths without it.
- SQLite's Windows VFS (3.53.2, `winOpenSharedMemory`) treats every database path that starts with `\\` as a network path, the `\\?\` form included, and then takes all shared-memory locks of the process through one handle. In that mode `winShmLock` checks the locks other connections of the process hold under its mutex but takes the operating system lock after leaving it: two transactions that start at once take the same shared read lock twice and release it once. The lock left behind pins a read mark, so no later checkpoint gets past it and the WAL grows until the process ends (reproduced with concurrent readers and a writer; with the plain path, or with one transaction at a time, every checkpoint completes).
- A checkpoint can restart the WAL only when no reader is using it. Readers that overlap without a gap starve it: 6000 imports with four readers running the whole time grew the WAL to 254 MiB (sqlite.org/wal.html, "Avoiding Excessively Large WAL Files").
- rusqlite_migration 2.6.0 requires Rust 1.95, and 2.5.0 supports only rusqlite 0.39, so no published version fits rusqlite 0.40 with Rust 1.93.1.
- Verified 2026-10-20 in the bundled `sqlite3.c` (3.53.2):
  - The last connection to close checkpoints the WAL and deletes it unless `SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE` is set; with it set, `sqlite3PagerClose` passes no buffer to `sqlite3WalClose`, so neither happens.
  - `PRAGMA quick_check` omits the validation of index entries against table rows; only `integrity_check` performs it.
  - Header meta values are read with `get4byte` (big-endian) from offset `36 + 4 * idx`; `BTREE_APPLICATION_ID` is 8, so the application id is at offset 68.
  - The bundled build also defines `SQLITE_ENABLE_STAT4`. `ANALYZE` creates `sqlite_stat1(tbl,idx,stat)` and `sqlite_stat4(tbl,idx,neq,nlt,ndlt,sample)`, and `PRAGMA optimize` may run it.

## Decision

- rusqlite pinned exactly (`=0.40.2`) with the `bundled` feature; the `load_extension` feature stays disabled. Raising the version requires re-checking the MSRV because Cargo cannot do it for this crate.
- The database file `library.db` lives inside the library root. The library directory is portable as a whole and while the library is closed. Dropping a `Library` closes the readers before the writer, so the writer is the last connection and checkpoints the WAL and removes it. The application's event loop ends the process without running destructors, so the exit event calls `Library::checkpoint` (`wal_checkpoint(TRUNCATE)`): the log file stays on disk but empty, and `library.db` alone holds every commit.
- `Library::create` requires an empty or new directory and writes `application_id`. Leftovers of its own failed attempts are accepted: the lock file, empty library directories, and an empty `library.db` without a journal (a crash right after SQLite created the file). A partially created database is removed on failure.
- `Library::open` never creates a database: a missing or empty `library.db` next to pool files is reported (`DatabaseMissing`). Before anything is written, the application id must match (`ForeignDatabase`) and the schema must equal what the migrations up to the stored version produce, including internal `sqlite_` objects (`SchemaMismatch`). The only exception are statistics tables with exactly the definitions that `ANALYZE` of this SQLite version creates; they only guide the query planner.
- Reading a database through SQLite can roll back a hot journal and creates `-wal` and `-shm` files in WAL mode, so the header of the main file (SQLite magic, application id at offset 68, big-endian) is read with std first, and a file without our id is refused without being opened by SQLite. `create` writes the id before switching to WAL, so a library's main file always carries it. Until the id is confirmed through SQLite as well, the connection does not checkpoint on close. The pool directories are created only after the database is accepted, and a lock file created by a failed open is removed. After migrating, the full schema is compared again, `PRAGMA quick_check` must pass, and a write transaction that changes nothing proves the database, its WAL and shared-memory files are writable (`ReadOnlyDatabase`).
- A library root that is not valid Unicode is refused before anything is created, because SQLite on Windows and `VACUUM INTO` take the path as text.
- Connection settings: `journal_mode = WAL`, `synchronous = FULL`, `foreign_keys = ON` set explicitly and verified, busy timeout 5 s, `journal_size_limit` 64 MiB, `cell_size_check = ON`, `fullfsync` and `checkpoint_fullfsync` on Apple targets. Every connection enables `DEFENSIVE`, disables trusted schema, triggers and views (the schema uses neither), so a planted trigger cannot run on library writes. Write transactions start with `BEGIN IMMEDIATE`; readers are read-only connections that read inside a snapshot transaction.
- Paths reach SQLite in absolute, normalized form, so a path is never taken for a `file:` URI. On Windows the plain form is used while the path and its longest derived name (`-journal`) fit in `MAX_PATH`, and the `\\?\` form only beyond that. When SQLite would use one lock handle for the process (a `\\?\` path or a network share), the library runs one transaction at a time, in the order they were asked for, so steady reads cannot keep a write waiting.
- Every 64 commits the writer checks the size of the WAL; past 32 MiB it holds new readers back, waits for the running ones and truncates the log (`wal_checkpoint(TRUNCATE)`). `Library::checkpoint` does the same, so the exit checkpoint does not fail on a reader that is still running. Backup destinations must be absolute and are created with `create_new` before `VACUUM INTO`.
- Migrations are plain SQL files applied in order, each in one `BEGIN IMMEDIATE` transaction, with the version in `PRAGMA user_version`. A newer or negative version is refused. Before migrating an existing database a copy is written with `VACUUM INTO` to `backups/library-v{version}.db`; an existing copy of the same version is reused only if it opens, reports that version and passes `quick_check`, otherwise a new timestamped copy is written.
- Tables use `STRICT`. Entities use UUIDv7 text identifiers; times are Unix milliseconds. CHECK constraints restrict the container to the closed set and the content hash to 64 lowercase hex characters.
- New tables are added as new migrations. The first schema creates artists, albums, tracks, track_artists, track_identities, playlists, playlist_items and pending_files.
- Playlist order is an integer `position` kept contiguous (0..n-1) by rewriting changed positions inside the same transaction. There is no unique constraint on `(playlist_id, position)` because SQLite checks it per row during a reorder. Item ids use `AUTOINCREMENT`, so a stale id can never address another entry. A property test compares randomly generated edit sequences with a vector model.
- FTS5 is available in the bundled build (a test asserts it through `PRAGMA compile_options`); no full-text tables exist yet.
- Restoring a database by copying a file is only safe while the library is closed and with `library.db-wal` and `library.db-shm` removed; otherwise a leftover WAL can replay over the restored file. The library API has no restore operation.
- Libraries on network filesystems or in cloud-synchronized folders are not supported (WAL limitation, sync conflicts). The application does not detect such locations. It keeps its library in the local application data folder (`app_local_data_dir`), never the roaming one, which a roaming profile would copy between machines.

## License notes

- rusqlite and libsqlite3-sys are MIT; their notice must accompany distributed binaries. The bundled SQLite amalgamation is in the public domain.
- thiserror 2.0.21 (MIT OR Apache-2.0, MSRV 1.77) is a runtime dependency. proptest 1.12.0 (MIT OR Apache-2.0, MSRV 1.88) and tempfile 3.27.0 (MIT OR Apache-2.0, MSRV 1.63) are test-only.

## Sources

- https://crates.io/api/v1/crates/rusqlite/0.40.2/dependencies
- https://raw.githubusercontent.com/rusqlite/rusqlite/v0.40.2/libsqlite3-sys/build.rs
- https://raw.githubusercontent.com/rusqlite/rusqlite/v0.40.2/libsqlite3-sys/sqlite3/sqlite3.h
- libsqlite3-sys 0.38.2 bundled `sqlite3.c`: `winIsUNCPath`, `winOpenSharedMemory`, `winShmLock`
- https://docs.rs/rusqlite/0.40.2/rusqlite/config/enum.DbConfig.html
- https://crates.io/api/v1/crates/rusqlite_migration
- https://www.sqlite.org/wal.html
- https://www.sqlite.org/pragma.html
- https://www.sqlite.org/lang_vacuum.html
- https://www.sqlite.org/releaselog/3_27_0.html
- https://www.sqlite.org/autoinc.html
- https://www.sqlite.org/stricttables.html
- libsqlite3-sys 0.38.2 `sqlite3/sqlite3.c` and `build.rs` (crates.io package)
