# Content-addressed file pool

Date verified: 2026-10-19 (docs.rs, doc.rust-lang.org, learn.microsoft.com)

## Finding

- blake3 1.8.7 (CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception) offers a streaming `Hasher` with `update` and `update_reader`.
- `std::fs::rename` replaces an existing destination and fails when source and destination are on different filesystems. Atomicity and parent directory durability are not documented.
- On Windows, std opens files with `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE` by default (`OpenOptionsExt::share_mode`), so replacing or deleting a file that std holds open succeeds, while a handle opened by another program without `FILE_SHARE_DELETE` makes the replace or delete fail.
- A directory can be opened on Windows with std through `OpenOptionsExt::custom_flags(FILE_FLAG_BACKUP_SEMANTICS)` and write access, and `sync_all` on it succeeds on NTFS (verified). Microsoft documents `FlushFileBuffers` for file and volume handles only, so whether it makes the rename durable is not documented; the call is harmless and kept as a best effort, and no guarantee is derived from it.
- uuid 1.28.0 (MSRV 1.89) provides `Uuid::now_v7` with the `v7` feature; identifiers generated in one process are ordered by creation.

## Decision

- Files are stored flat as `tracks/{blake3-hex}.{ext}`. The extension comes from a closed set of containers (`mp3`, `flac`, `ogg`, `opus`, `m4a`, `wav`), never from a URL or a user file name. `opus` is accepted for completeness of the pool format; whether such files can be played is decided by decoder support ([decoder support](codec-support.md)), and ingest converts what cannot be decoded.
- Every new file is streamed into `staging/{uuidv7}.part` while it is hashed, flushed with `sync_all`, and renamed into `tracks/`. The hash therefore describes exactly the stored bytes, including files copied from another volume.
- An existing file with the target name is kept only if it is a regular file whose content hashes to the same value; a damaged file is replaced by the verified copy, and a directory, link or reparse point with that name is a conflict. Importing content that is already in the library repairs a missing or damaged file.
- After a rename the `tracks/` directory is flushed as a best effort on every platform, like SQLite does; failures to flush a directory are ignored.
- The pool directories must be real directories: a link, junction or other reparse point in place of `tracks/`, `staging/` or `pending/` is refused on open, before storing, committing, deleting a track, and before garbage collection. The same holds for `covers/` ([covers](covers.md)) on open and before a cover is stored or removed.
- Ordering rules: before a new file is moved into the pool, an empty marker `pending/{hash}.{ext}` is written and the file is recorded in `pending_files`. The marker is removed before the transaction that inserts its track and clears the record (only for the container that track uses). Deleting a track writes the marker, records its file in the same transaction as the row deletion, removes the file, then the marker, then the record. A crash or a file held open by another program leaves a recorded file, never a row without a file. When two imports of identical content name different containers, the row keeps the container of the one that finished first; the other removes the copy it wrote, and a copy that cannot be removed gets its marker back so garbage collection retries it.
- A marker never outlives its record, because a database restored from a backup taken while the record existed would find both and let garbage collection delete a file that a newer database used. If a marker cannot be removed, its record is kept: an import then fails before its track is committed, and deletion and garbage collection retry later. A crash between the two steps leaves a record without a marker, which only keeps a file. Stale markers found on open are removed as a best effort.
- Only a file that an import creates is recorded. When the pool already holds a regular file with that name (for example a file kept as unindexed after an older database was restored), matching content is reused and different content is replaced by the verified copy before the track is inserted, without any record, so a failed or interrupted import never makes a file it did not write collectable. A pool file that cannot be read fails the import before anything is recorded.
- Deleting a track checks with a scan of the table, not through an index, that no other row references its file, because `quick_check` does not validate index entries and a damaged unique index could let two rows share a file. A file still in use is kept and not recorded.
- Garbage collection deletes a file only if no track references it and both the database record and the marker exist. A record copied into a backup or an older database has no marker once the operation finished, because markers live outside the database and markers without a record are removed on open; such files are reported as unindexed and kept, so a stale or replaced database can never cause music to be deleted. Importing the same content again indexes such a file. It refuses to run when `quick_check` fails or a pool directory is a link, and it continues past files that cannot be removed. Unknown entries and database rows are never removed.
- Staging files left by an interrupted import are handled when the library is opened: a copy matching a track whose file is missing or damaged restores that file, a copy that cannot be moved yet (for example, the damaged file is held open) is kept for the next open, anything else is discarded. Only names of the form `{hyphenated uuid}.part` are touched.
- The library root must not be writable by other users; hard links planted by someone with write access to the root are outside this design.
- Deduplication by content hash only catches identical bytes; recognizing the same recording by an identifier such as ISRC is a separate mechanism that the pool does not provide.

## Sources

- https://docs.rs/blake3/1.8.7/blake3/struct.Hasher.html
- https://doc.rust-lang.org/1.93.1/std/fs/fn.rename.html
- https://doc.rust-lang.org/std/os/windows/fs/trait.OpenOptionsExt.html
- https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-flushfilebuffers
- https://docs.rs/uuid/1.28.0/uuid/struct.Uuid.html
