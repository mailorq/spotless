// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};
use std::time::Duration;

use spotless_core::{
    AddedTracks, AlbumId, AlbumSummary, ArtistId, ArtistSummary, AudioContainer, ContentHash,
    DomainError, Duplicates, Job, JobCounts, JobId, JobOutcome, NewJob, NewTrack, Playlist,
    PlaylistId, PlaylistItem, PlaylistItemId, PlaylistTrack, SearchQuery, TagUpdate, Track,
    TrackId, TrackList, UngroupedTracks, normalize_playlist_name,
};

use crate::covers::{self, CoverSize, Covers, HeldCover, HeldCovers};
use crate::db;
use crate::error::{Result, StorageError, io_error};
use crate::jobs::{self, Enqueued, RecoveredJobs};
use crate::lock::LibraryLock;
use crate::playlists;
use crate::pool::{CommitOutcome, Existing, FileState, Pool, StagedFile};
use crate::search::{self, NameCache, SearchResults};
use crate::store::{self, PooledFile, Store, TagChange};

const DATABASE_FILE: &str = "library.db";
const LOCK_FILE: &str = "library.lock";
const BACKUPS_DIR: &str = "backups";
const QUARANTINE_DIR: &str = "quarantine";
/// Directories the library creates itself; `create` accepts them while they are empty.
const OWN_DIRECTORIES: [&str; 6] = [
    "tracks",
    "covers",
    "staging",
    "pending",
    BACKUPS_DIR,
    QUARANTINE_DIR,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportOutcome {
    pub track_id: TrackId,
    /// `false` when a track with identical content was already in the library.
    pub created: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeleteOutcome {
    /// `false` when the file was not removed: another program holds it open, in which case it
    /// is left for garbage collection, or another track still uses it. The track is deleted
    /// either way.
    pub file_removed: bool,
}

/// What happened while opening the library.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenReport {
    /// Copy of the database written before a schema migration.
    pub migration_backup: Option<PathBuf>,
    /// Interrupted imports whose verified copy replaced a missing or damaged pool file.
    pub restored_files: usize,
    /// Interrupted imports that were discarded.
    pub discarded_staging_files: usize,
    /// Verified copies that could not be moved into place yet; they are retried on next open.
    pub kept_staging_files: usize,
    /// Jobs left running by the previous process.
    pub interrupted_jobs: RecoveredJobs,
}

/// Comparison of the database with the file pool. Building it never changes anything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GcReport {
    /// Unreferenced files that this library recorded as its own (interrupted imports, deleted
    /// tracks whose file could not be removed). Only these are ever deleted.
    pub removable_files: Vec<PathBuf>,
    /// Unreferenced files with a pool name that the library has no valid record of, for example
    /// after restoring an older database. They are kept; importing the same content again
    /// recovers the track.
    pub unindexed_files: Vec<PathBuf>,
    pub missing_files: Vec<TrackId>,
    /// Tracks whose file size differs from the recorded size.
    pub damaged_files: Vec<TrackId>,
    /// Entries in the pool directory that do not have a pool name. They are never removed.
    pub unknown_entries: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GcOutcome {
    pub removed: Vec<PathBuf>,
    /// Files that could not be removed now; they stay recorded and are retried next time.
    pub failed: Vec<PathBuf>,
}

/// A local music library: a SQLite database plus a content-addressed file pool in one
/// directory, guarded by an exclusive lock.
pub struct Library {
    root: PathBuf,
    store: Store,
    names: NameCache,
    pool: Pool,
    covers: Covers,
    /// Imports take it shared from recording a pending file until its row is committed, and so
    /// does what refers to a cover; deletions and garbage collection take it exclusively.
    maintenance: RwLock<()>,
    held_covers: HeldCovers,
    report: OpenReport,
    _lock: LibraryLock,
}

/// What a folder holds, for deciding where a library goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderState {
    /// A library database is there.
    Library,
    /// The folder does not exist, is empty, or holds only what a failed attempt at creating a
    /// library left; `Library::create` accepts it.
    Free,
    /// Something else is there, including the pool of a library whose database is gone.
    Taken,
}

impl Library {
    /// Creates a new library in `root`, which must not exist yet or be an empty directory.
    /// Leftovers of an earlier failed attempt (the lock file, empty library directories) are
    /// accepted.
    pub fn create(root: impl AsRef<Path>) -> Result<Self> {
        let root = absolute(root.as_ref())?;
        match fs::metadata(&root) {
            Ok(_) => ensure_creatable(&root)?,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                fs::create_dir_all(&root).map_err(io_error(&root))?;
            }
            Err(source) => return Err(io_error(&root)(source)),
        }
        let lock = LibraryLock::acquire(&root)?;
        ensure_creatable(&root)?;
        let database = root.join(DATABASE_FILE);
        let created = (|| {
            let files = (Pool::open(&root)?, Covers::open(&root)?);
            let mut writer = db::create_writer(&database)?;
            db::migrate(&mut writer, db::MIGRATIONS, &root.join(BACKUPS_DIR))?;
            db::verify_schema(&writer, db::MIGRATIONS)?;
            db::ensure_writable(&mut writer)?;
            Ok((files, writer))
        })();
        match created {
            Ok((files, writer)) => Self::assemble(root, lock, files, writer, None),
            Err(error) => {
                for suffix in ["", "-wal", "-shm", "-journal"] {
                    let _ = fs::remove_file(root.join(format!("{DATABASE_FILE}{suffix}")));
                }
                Err(error)
            }
        }
    }

    /// Looks at `root` without changing it.
    pub fn inspect(root: impl AsRef<Path>) -> Result<FolderState> {
        let root = absolute(root.as_ref())?;
        match fs::metadata(&root) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Ok(FolderState::Taken),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(FolderState::Free),
            Err(source) => return Err(io_error(&root)(source)),
        }
        let database = root.join(DATABASE_FILE);
        match library_database_state(&root, &database) {
            // A database of another program may have the same name.
            Ok(()) if db::has_library_header(&database)? => return Ok(FolderState::Library),
            Ok(()) => return Ok(FolderState::Taken),
            Err(StorageError::NotALibrary) => {}
            Err(StorageError::DatabaseMissing { .. }) => return Ok(FolderState::Taken),
            Err(error) => return Err(error),
        }
        match ensure_creatable(&root) {
            Ok(()) => Ok(FolderState::Free),
            Err(StorageError::DirectoryNotEmpty) => Ok(FolderState::Taken),
            Err(error) => Err(error),
        }
    }

    /// Opens an existing library. Nothing is created when the database is missing, so a
    /// library whose database was lost is reported instead of being replaced by an empty one.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = absolute(root.as_ref())?;
        match fs::metadata(&root) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(StorageError::NotALibrary),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(StorageError::NotALibrary);
            }
            Err(source) => return Err(io_error(&root)(source)),
        }
        // Checked before taking the lock, so opening a folder that is not a library leaves no
        // lock file in it; checked again under the lock.
        let database = root.join(DATABASE_FILE);
        library_database_state(&root, &database)?;
        let lock_file = root.join(LOCK_FILE);
        let had_lock_file = fs::symlink_metadata(&lock_file).is_ok();
        let lock = LibraryLock::acquire(&root)?;
        // The database is validated before the pool directories are created, so a folder with
        // another program's `library.db` keeps only what it had.
        let opened = (|| -> Result<_> {
            library_database_state(&root, &database)?;
            let mut writer = db::open_writer(&database, db::MIGRATIONS)?;
            let backup = db::migrate(&mut writer, db::MIGRATIONS, &root.join(BACKUPS_DIR))?;
            db::verify_schema(&writer, db::MIGRATIONS)?;
            let check: String = writer.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
            if check != "ok" {
                return Err(StorageError::DatabaseCorrupt);
            }
            db::ensure_writable(&mut writer)?;
            let files = (Pool::open(&root)?, Covers::open(&root)?);
            Ok((files, writer, backup))
        })();
        match opened {
            Ok((files, writer, backup)) => Self::assemble(root, lock, files, writer, backup),
            Err(error) => {
                drop(lock);
                if !had_lock_file {
                    let _ = fs::remove_file(&lock_file);
                }
                Err(error)
            }
        }
    }

    fn assemble(
        root: PathBuf,
        lock: LibraryLock,
        (pool, covers): (Pool, Covers),
        writer: rusqlite::Connection,
        migration_backup: Option<PathBuf>,
    ) -> Result<Self> {
        let database = root.join(DATABASE_FILE);
        let mut library = Self {
            root,
            store: Store::new(writer, database),
            names: NameCache::default(),
            pool,
            covers,
            maintenance: RwLock::new(()),
            held_covers: HeldCovers::default(),
            report: OpenReport {
                migration_backup,
                ..OpenReport::default()
            },
            _lock: lock,
        };
        library.remove_stale_markers()?;
        library.recover_staging()?;
        library.report.interrupted_jobs = library.store.write(jobs::recover)?;
        Ok(library)
    }

    /// A marker without a database record belongs to an operation that finished, or to a
    /// database that was replaced; either way it no longer authorizes a deletion. Removing it is
    /// cleanup only, so a marker that cannot be removed now is retried on the next open.
    fn remove_stale_markers(&self) -> Result<()> {
        let pending: HashSet<(ContentHash, AudioContainer)> =
            self.store.read(store::pending_files)?.into_iter().collect();
        for (hash, container) in self.pool.markers()? {
            if !pending.contains(&(hash, container)) {
                let _ = self.pool.unmark_pending(&hash, container);
            }
        }
        Ok(())
    }

    /// Staging files left by an interrupted import are inspected while the lock is held and no
    /// import can run. A verified copy replaces a missing or damaged pool file of an existing
    /// track; anything else is discarded. A copy that cannot be moved now is kept for later.
    fn recover_staging(&mut self) -> Result<()> {
        for path in self.pool.staging_leftovers()? {
            let Ok(mut staged) = self.pool.adopt_staging(path) else {
                continue;
            };
            let existing = self
                .store
                .read(|connection| store::find_track_by_hash(connection, &staged.hash))?;
            let Some((_, container)) = existing else {
                drop(staged);
                self.report.discarded_staging_files += 1;
                continue;
            };
            match self.pool.commit(&mut staged, container) {
                Ok(CommitOutcome::AlreadyPresent) => self.report.discarded_staging_files += 1,
                Ok(_) => self.report.restored_files += 1,
                Err(_) => {
                    staged.keep();
                    self.report.kept_staging_files += 1;
                }
            }
        }
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The directory for files that are checked before import. It is on the volume of the
    /// pool and is created on first use; a link or junction in its place is refused.
    pub fn quarantine_dir(&self) -> Result<PathBuf> {
        let dir = self.root.join(QUARANTINE_DIR);
        crate::pool::ensure_plain_directory(&dir)?;
        Ok(dir)
    }

    pub fn open_report(&self) -> &OpenReport {
        &self.report
    }

    /// Copies the stream into the pool and records the track. The metadata is validated before
    /// any byte is written. A track with identical content is reused, and a missing or damaged
    /// file of that track is repaired from the new copy.
    pub fn import(&self, reader: &mut dyn Read, track: &NewTrack) -> Result<ImportOutcome> {
        let mut track = track.normalized()?;
        let container = track.audio.container;
        let mut staged = self.pool.stage(reader)?;
        let _shared = self
            .maintenance
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        track.cover = track.cover.filter(|cover| self.covers.holds(cover));

        let existing = self
            .store
            .read(|connection| store::find_track_by_hash(connection, &staged.hash))?;
        if let Some((track_id, existing_container)) = existing {
            self.pool.commit(&mut staged, existing_container)?;
            return Ok(ImportOutcome {
                track_id,
                created: false,
            });
        }

        let (file, created_file) = self.write_copy(&mut staged, container)?;
        drop(staged);
        self.register(&file, &track, created_file)
    }

    /// Puts the staged content under its pool name and returns the file with whether this call
    /// created it.
    fn write_copy(
        &self,
        staged: &mut StagedFile,
        container: AudioContainer,
    ) -> Result<(PooledFile, bool)> {
        let file = PooledFile {
            hash: staged.hash,
            container,
            size_bytes: staged.size_bytes,
        };
        // Only a file this import creates is recorded as pending. A file already in the pool,
        // for example one kept as unindexed after an older database was restored, was not
        // written here: matching content is reused and different content is replaced before
        // anything is recorded, so a failed or interrupted import never makes it collectable.
        let created = match self.pool.existing(&file.hash, container, file.size_bytes)? {
            Existing::Matching => false,
            Existing::Different => {
                self.pool.commit(staged, container)?;
                false
            }
            Existing::Missing => {
                self.pool.mark_pending(&file.hash, container)?;
                let recorded = self
                    .store
                    .write(|transaction| store::record_pending(transaction, &file.hash, container));
                if let Err(error) = recorded {
                    let _ = self.pool.unmark_pending(&file.hash, container);
                    return Err(error);
                }
                self.pool.commit(staged, container)?;
                true
            }
        };
        Ok((file, created))
    }

    /// Adds the track row for a file that is in the pool. `created_file` tells whether this
    /// import wrote the file and holds its pending record.
    fn register(
        &self,
        file: &PooledFile,
        track: &NewTrack,
        created_file: bool,
    ) -> Result<ImportOutcome> {
        // The marker goes before the record does, so it never outlives it: a database restored
        // from a backup taken while the record existed would otherwise find both and let garbage
        // collection delete a file that a newer database used. A failure from here on leaves at
        // most a record without a marker, which keeps the file.
        self.pool.unmark_pending(&file.hash, file.container)?;
        let inserted = self
            .store
            .write(|transaction| store::insert_track(transaction, file, track))?;
        if created_file && inserted.container != file.container {
            self.discard_copy(file);
        }
        Ok(ImportOutcome {
            track_id: inserted.id,
            created: inserted.created,
        })
    }

    /// Removes a copy this import wrote after another import stored the same content under
    /// another container; nothing references it. The pending record stays until the file is
    /// gone, and a copy that cannot be removed now is marked again so garbage collection
    /// retries it.
    fn discard_copy(&self, file: &PooledFile) {
        if self.pool.remove(&file.hash, file.container).is_ok() {
            let _ = self
                .store
                .write(|transaction| store::clear_pending(transaction, &file.hash, file.container));
        } else {
            let _ = self.pool.mark_pending(&file.hash, file.container);
        }
    }

    pub fn import_file(&self, path: &Path, track: &NewTrack) -> Result<ImportOutcome> {
        let mut file = File::open(path).map_err(io_error(path))?;
        self.import(&mut file, track)
    }

    pub fn track(&self, id: TrackId) -> Result<Option<Track>> {
        self.store
            .read(|connection| store::get_track(connection, id))
    }

    /// The tracks with these ids in the order asked for, without those that are gone.
    pub fn tracks_by_id(&self, ids: &[TrackId]) -> Result<Vec<Track>> {
        self.store
            .read(|connection| store::tracks_by_id(connection, ids))
    }

    pub fn tracks(&self, limit: u32, offset: u32) -> Result<Vec<Track>> {
        self.store
            .read(|connection| store::list_tracks(connection, limit, offset))
    }

    /// Albums with tracks, in the order their first track was added.
    pub fn albums(&self, limit: u32, offset: u32) -> Result<Vec<AlbumSummary>> {
        self.store
            .read(|connection| store::list_albums(connection, limit, offset))
    }

    /// Artists with tracks, in the order their first track was added.
    pub fn artists(&self, limit: u32, offset: u32) -> Result<Vec<ArtistSummary>> {
        self.store
            .read(|connection| store::list_artists(connection, limit, offset))
    }

    pub fn album_tracks(&self, album: AlbumId, limit: u32, offset: u32) -> Result<Vec<Track>> {
        self.store
            .read(|connection| store::album_tracks(connection, album, limit, offset))
    }

    pub fn artist_tracks(&self, artist: ArtistId, limit: u32, offset: u32) -> Result<Vec<Track>> {
        self.store
            .read(|connection| store::artist_tracks(connection, artist, limit, offset))
    }

    /// The ids of the whole list, in the order its pages come in.
    pub fn track_ids(&self, list: TrackList) -> Result<Vec<TrackId>> {
        let store = &self.store;
        match list {
            TrackList::All => store.read(store::all_track_ids),
            TrackList::Album(album) => store.read(|db| store::album_track_ids(db, album)),
            TrackList::Artist(artist) => store.read(|db| store::artist_track_ids(db, artist)),
            TrackList::Playlist(playlist) => store.read(|db| playlists::track_ids(db, playlist)),
            TrackList::Search(query) => Ok(self.names.get(store)?.tracks(&query)),
            TrackList::NoAlbum => store.read(store::ids_without_album),
            TrackList::NoArtist => store.read(store::ids_without_artist),
        }
    }

    /// The tracks that belong to no album, in the order they were added.
    pub fn tracks_without_album(&self, limit: u32, offset: u32) -> Result<Vec<Track>> {
        self.store
            .read(|connection| store::tracks_without_album(connection, limit, offset))
    }

    /// The tracks that name no artist, in the order they were added.
    pub fn tracks_without_artist(&self, limit: u32, offset: u32) -> Result<Vec<Track>> {
        self.store
            .read(|connection| store::tracks_without_artist(connection, limit, offset))
    }

    pub fn ungrouped_tracks(&self) -> Result<UngroupedTracks> {
        self.store.read(store::count_ungrouped)
    }

    /// Whether both files of the cover made from the picture with this hash are there and whole.
    pub fn has_cover(&self, picture: &ContentHash) -> bool {
        [CoverSize::Full, CoverSize::Small]
            .iter()
            .all(|size| self.cover_file(picture, *size).is_some())
    }

    /// Stores the two files of the cover made from `picture`. It stays without a reference
    /// until a track or a playlist gets it.
    pub fn add_cover(&self, picture: &ContentHash, full: &Path, small: &Path) -> Result<()> {
        self.covers.store(&self.pool, picture, full, small)
    }

    /// Where the file of a cover is; `None` for one that is missing, damaged or a link.
    pub fn cover_file(&self, picture: &ContentHash, size: CoverSize) -> Option<PathBuf> {
        self.covers.whole_file(picture, size)
    }

    /// The JPEG file of a cover; `None` for the same files as in `cover_file`.
    pub fn read_cover(&self, picture: &ContentHash, size: CoverSize) -> Option<Vec<u8>> {
        self.covers.read(picture, size)
    }

    /// Keeps the files of a cover, stored already or about to be, until the returned value is
    /// dropped: for a change that will refer to it later. Whoever held it then calls
    /// `discard_unused_covers`.
    pub fn hold_cover(&self, picture: &ContentHash) -> HeldCover<'_> {
        // A removal that found the cover free ends first.
        let _shared = self
            .maintenance
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        self.held_covers.hold(picture)
    }

    /// Removes those of `covers` that no track and no playlist got and nobody holds.
    pub fn discard_unused_covers(&self, covers: impl IntoIterator<Item = ContentHash>) {
        let _exclusive = self
            .maintenance
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        self.discard_covers(covers);
    }

    /// Removes the files of covers that nothing refers to any more. The caller holds
    /// `maintenance` exclusively. A file that cannot be removed stays without a reference.
    fn discard_covers(&self, covers: impl IntoIterator<Item = ContentHash>) {
        for cover in covers {
            if self.held_covers.contains(&cover) {
                continue;
            }
            let in_use = self
                .store
                .read(|connection| covers::in_use(connection, &cover));
            if matches!(in_use, Ok(false)) {
                let _ = self.covers.remove(&cover);
            }
        }
    }

    /// The best `limit` albums, artists and playlists for the query and how many there are.
    pub fn search(&self, query: &SearchQuery, limit: usize) -> Result<SearchResults> {
        let names = self.names.get(&self.store)?;
        self.store
            .read(|connection| search::search(connection, &names, query, limit))
    }

    /// A page of the tracks that match, the best ones first.
    pub fn search_tracks(
        &self,
        query: &SearchQuery,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<Track>> {
        let names = self.names.get(&self.store)?;
        self.store
            .read(|connection| search::tracks(connection, &names, query, limit, offset))
    }

    pub fn track_path(&self, id: TrackId) -> Result<Option<PathBuf>> {
        Ok(self.track(id)?.map(|track| {
            self.pool
                .path_for(&track.content_hash, track.audio.container)
        }))
    }

    /// Replaces the stored metadata of each track with what its update states, all in one
    /// transaction, and returns for each whether anything changed; a track that no longer
    /// exists did not. Nothing is written if `cancelled` answers yes. The files in the pool
    /// are not touched.
    pub fn update_tags(
        &self,
        updates: &[(TrackId, TagUpdate)],
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<bool>> {
        let mut updates = updates
            .iter()
            .map(|(id, update)| Ok((*id, update.normalized()?)))
            .collect::<Result<Vec<_>>>()?;
        let shared = self
            .maintenance
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        for (_, update) in &mut updates {
            update.cover = update.cover.filter(|cover| self.covers.holds(cover));
        }
        let changes = self.store.write(|transaction| {
            let mut changes = Vec::with_capacity(updates.len());
            for (id, update) in &updates {
                if cancelled() {
                    return Err(StorageError::Cancelled);
                }
                changes.push(match store::update_tags(transaction, *id, update) {
                    Err(StorageError::NotFound(_)) => TagChange::default(),
                    result => result?,
                });
            }
            Ok(changes)
        })?;
        drop(shared);
        let replaced: HashSet<ContentHash> = changes
            .iter()
            .filter_map(|change| change.replaced_cover)
            .collect();
        if !replaced.is_empty() {
            let _exclusive = self
                .maintenance
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            self.discard_covers(replaced);
        }
        Ok(changes.iter().map(|change| change.changed).collect())
    }

    /// Removes the track from the library and from every playlist, then its file.
    pub fn delete_track(&self, id: TrackId) -> Result<DeleteOutcome> {
        let _exclusive = self
            .maintenance
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        self.pool.check_directories()?;
        let Some((hash, container)) = self
            .store
            .read(|connection| store::find_track_file(connection, id))?
        else {
            return Err(StorageError::NotFound("track"));
        };
        self.pool.mark_pending(&hash, container)?;
        let deleted = match self
            .store
            .write(|transaction| store::delete_track(transaction, id))
        {
            Ok(Some(deleted)) => deleted,
            Ok(None) => {
                let _ = self.pool.unmark_pending(&hash, container);
                return Err(StorageError::NotFound("track"));
            }
            Err(error) => {
                let _ = self.pool.unmark_pending(&hash, container);
                return Err(error);
            }
        };
        self.discard_covers(deleted.cover);
        if deleted.file == store::DeletedFile::InUse {
            let _ = self.pool.unmark_pending(&hash, container);
            return Ok(DeleteOutcome {
                file_removed: false,
            });
        }
        if self.pool.remove(&hash, container).is_err() {
            return Ok(DeleteOutcome {
                file_removed: false,
            });
        }
        // Marker first, as in `import`; if it stays, so does the record, and garbage collection
        // finishes the cleanup later.
        if self.pool.unmark_pending(&hash, container).is_ok() {
            self.store
                .write(|transaction| store::clear_pending(transaction, &hash, container))?;
        }
        Ok(DeleteOutcome { file_removed: true })
    }

    /// Creates a playlist that holds `tracks`, or nothing at all when one of them is unknown.
    pub fn create_playlist(&self, name: &str, tracks: &[TrackId]) -> Result<Playlist> {
        let name = normalize_playlist_name(name)?;
        self.store
            .write(|transaction| playlists::create(transaction, &name, tracks))
    }

    pub fn rename_playlist(&self, id: PlaylistId, name: &str) -> Result<Playlist> {
        let name = normalize_playlist_name(name)?;
        self.store
            .write(|transaction| playlists::rename(transaction, id, &name))
    }

    /// Deletes the playlist. Its tracks stay in the library.
    pub fn delete_playlist(&self, id: PlaylistId) -> Result<()> {
        let _exclusive = self
            .maintenance
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let cover = self
            .store
            .write(|transaction| playlists::delete(transaction, id))?;
        self.discard_covers(cover);
        Ok(())
    }

    /// Gives the playlist a stored cover, or takes the one the user chose away.
    pub fn set_playlist_cover(
        &self,
        id: PlaylistId,
        cover: Option<&ContentHash>,
    ) -> Result<Playlist> {
        let _exclusive = self
            .maintenance
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if cover.is_some_and(|cover| !self.covers.holds(cover)) {
            return Err(StorageError::NotFound("cover"));
        }
        let (before, playlist) = self.store.write(|transaction| {
            let before = playlists::set_cover(transaction, id, cover)?;
            let playlist = playlists::get(transaction, id)?;
            Ok((before, playlist.ok_or(StorageError::NotFound("playlist"))?))
        })?;
        self.discard_covers(before);
        Ok(playlist)
    }

    pub fn playlist(&self, id: PlaylistId) -> Result<Option<Playlist>> {
        self.store.read(|connection| playlists::get(connection, id))
    }

    /// Playlists in the order they were created.
    pub fn playlists(&self, limit: u32, offset: u32) -> Result<Vec<Playlist>> {
        self.store
            .read(|connection| playlists::list(connection, limit, offset))
    }

    pub fn playlist_items(&self, id: PlaylistId) -> Result<Vec<PlaylistItem>> {
        self.store
            .read(|connection| playlists::items(connection, id))
    }

    pub fn playlist_tracks(
        &self,
        id: PlaylistId,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<PlaylistTrack>> {
        self.store
            .read(|connection| playlists::tracks(connection, id, limit, offset))
    }

    /// Appends the tracks. The same track may appear more than once in a playlist;
    /// `on_duplicates` says what to do about tracks it already holds.
    pub fn add_to_playlist(
        &self,
        playlist: PlaylistId,
        tracks: &[TrackId],
        on_duplicates: Duplicates,
    ) -> Result<AddedTracks> {
        self.store
            .write(|transaction| playlists::add(transaction, playlist, tracks, on_duplicates))
    }

    pub fn remove_from_playlist(
        &self,
        playlist: PlaylistId,
        items: &[PlaylistItemId],
    ) -> Result<()> {
        self.store
            .write(|transaction| playlists::remove(transaction, playlist, items))
    }

    /// Moves the items as a block, in the order they have in the playlist, right before the
    /// item `before`, or to the end when it is `None`.
    pub fn move_in_playlist(
        &self,
        playlist: PlaylistId,
        items: &[PlaylistItemId],
        before: Option<PlaylistItemId>,
    ) -> Result<()> {
        self.store
            .write(|transaction| playlists::move_items(transaction, playlist, items, before))
    }

    /// Adds a job, or returns the active job that holds its idempotency key.
    pub fn enqueue_job(&self, job: &NewJob) -> Result<Enqueued> {
        self.store
            .write(|transaction| jobs::enqueue(transaction, job))
    }

    /// Takes the job of one of `kinds` that has been due longest, other than those in
    /// `exclude` and those whose idempotency key is in `keys`, and sets it running. A runner
    /// passes its unfinished runs and their keys: a cancelled run may still be winding down,
    /// and its job may be gone from the table by then.
    pub fn claim_job(
        &self,
        kinds: &[&str],
        exclude: &[JobId],
        keys: &[&str],
    ) -> Result<Option<Job>> {
        self.store
            .write(|transaction| jobs::claim(transaction, kinds, exclude, keys))
    }

    /// How long until a job `claim_job` could take is due: zero when one is due now, `None`
    /// when there is none.
    pub fn next_job_due(
        &self,
        kinds: &[&str],
        exclude: &[JobId],
        keys: &[&str],
    ) -> Result<Option<Duration>> {
        self.store
            .read(|connection| jobs::next_due(connection, kinds, exclude, keys))
    }

    /// Records how the run with `lease` ended. Returns `false`, changing nothing, when the
    /// job has left that run: it was cancelled, paused or claimed again.
    pub fn finish_job(&self, id: JobId, lease: u64, outcome: &JobOutcome) -> Result<bool> {
        self.store
            .write(|transaction| jobs::finish(transaction, id, lease, outcome))
    }

    /// Returns the run with `lease` to the queue without counting it.
    pub fn release_job(&self, id: JobId, lease: u64) -> Result<bool> {
        self.store
            .write(|transaction| jobs::release(transaction, id, lease))
    }

    /// Cancels the job and its active descendants; returns those that were running.
    pub fn cancel_job(&self, id: JobId) -> Result<Vec<JobId>> {
        self.store
            .write(|transaction| jobs::cancel(transaction, id))
    }

    /// Pauses the job and its queued and running descendants; returns those that were
    /// running.
    pub fn pause_job(&self, id: JobId) -> Result<Vec<JobId>> {
        self.store.write(|transaction| jobs::pause(transaction, id))
    }

    /// Queues the paused jobs among the job and its descendants again.
    pub fn resume_job(&self, id: JobId) -> Result<usize> {
        self.store
            .write(|transaction| jobs::resume(transaction, id))
    }

    /// Queues the failed jobs among the job and its descendants again with fresh attempts.
    pub fn retry_job(&self, id: JobId) -> Result<usize> {
        self.store.write(|transaction| jobs::retry(transaction, id))
    }

    pub fn job(&self, id: JobId) -> Result<Option<Job>> {
        self.store.read(|connection| jobs::get(connection, id))
    }

    /// Jobs without a parent, newest first, or the children of `parent` in the order they
    /// were added.
    pub fn jobs(&self, parent: Option<JobId>, limit: u32, offset: u32) -> Result<Vec<Job>> {
        self.store
            .read(|connection| jobs::list(connection, parent, limit, offset))
    }

    pub fn child_job_counts(&self, parent: JobId) -> Result<JobCounts> {
        self.store
            .read(|connection| jobs::child_counts(connection, parent))
    }

    /// Removes jobs that finished longer than `age` ago with all their descendants, unless
    /// one of those is still active or changed within `age`. Returns how many jobs without a
    /// parent were removed.
    pub fn prune_jobs(&self, age: Duration) -> Result<usize> {
        let age = i64::try_from(age.as_millis()).unwrap_or(i64::MAX);
        let before = db::now_ms().saturating_sub(age);
        self.store
            .write(|transaction| jobs::prune(transaction, before))
    }

    pub fn gc_report(&self) -> Result<GcReport> {
        let _exclusive = self
            .maintenance
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        self.pool.check_directories()?;
        let tracks = self.store.read(store::track_files)?;
        let pending: HashSet<(ContentHash, AudioContainer)> =
            self.store.read(store::pending_files)?.into_iter().collect();
        let markers: HashSet<(ContentHash, AudioContainer)> =
            self.pool.markers()?.into_iter().collect();
        let referenced: HashMap<(ContentHash, AudioContainer), (TrackId, u64)> = tracks
            .iter()
            .map(|file| ((file.hash, file.container), (file.id, file.size_bytes)))
            .collect();
        let entries = self.pool.entries()?;
        let mut report = GcReport {
            unknown_entries: entries.unknown,
            ..GcReport::default()
        };
        for (hash, container, path) in entries.files {
            let key = (hash, container);
            if let Some(&(id, size_bytes)) = referenced.get(&key) {
                let actual = fs::metadata(&path).map_err(io_error(&path))?.len();
                if actual != size_bytes {
                    report.damaged_files.push(id);
                }
            } else if pending.contains(&key) && markers.contains(&key) {
                report.removable_files.push(path);
            } else {
                report.unindexed_files.push(path);
            }
        }
        for file in &tracks {
            if !matches!(
                self.pool.file_state(&file.hash, file.container)?,
                FileState::File { .. }
            ) {
                report.missing_files.push(file.id);
            }
        }
        Ok(report)
    }

    /// Deletes files that no track references and that are recorded as the library's own both
    /// in the database and by a marker in the pool. Files without both records are never
    /// deleted. Refuses to run on a database that fails its integrity check or when a pool
    /// directory was replaced by a link.
    pub fn remove_orphans(&self) -> Result<GcOutcome> {
        let _exclusive = self
            .maintenance
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if !self.quick_check()? {
            return Err(StorageError::DatabaseCorrupt);
        }
        self.pool.check_directories()?;
        let referenced: HashSet<(ContentHash, AudioContainer)> = self
            .store
            .read(store::track_files)?
            .into_iter()
            .map(|file| (file.hash, file.container))
            .collect();
        let mut outcome = GcOutcome::default();
        for (hash, container) in self.store.read(store::pending_files)? {
            let deletable = !referenced.contains(&(hash, container))
                && self.pool.has_marker(&hash, container)?;
            if deletable {
                let path = self.pool.path_for(&hash, container);
                let present = matches!(
                    self.pool.file_state(&hash, container)?,
                    FileState::File { .. }
                );
                if self.pool.remove(&hash, container).is_err() {
                    outcome.failed.push(path);
                    continue;
                }
                if present {
                    outcome.removed.push(path);
                }
            }
            // The marker goes first so that it never outlives the record; one that cannot be
            // removed keeps its record, and the entry is retried next time.
            if self.pool.unmark_pending(&hash, container).is_ok() {
                self.store
                    .write(|transaction| store::clear_pending(transaction, &hash, container))?;
            }
        }
        Ok(outcome)
    }

    /// Writes a consistent copy of the database to `destination`, which must be an absolute
    /// path to a file that does not exist yet.
    pub fn backup_database(&self, destination: &Path) -> Result<()> {
        if !destination.is_absolute() {
            return Err(StorageError::Invalid(DomainError::InvalidField {
                field: "backup path",
                reason: "must be absolute",
            }));
        }
        // The file is created through std and written by SQLite: both get one resolved path.
        let destination = absolute(destination)?;
        self.store
            .read_without_transaction(|connection| db::backup_to(connection, &destination))
    }

    /// Merges the write-ahead log into `library.db` and truncates it, so the file alone holds
    /// every committed change. Dropping the library does the same; a process that exits without
    /// running destructors has to call this.
    pub fn checkpoint(&self) -> Result<()> {
        self.store.checkpoint()
    }

    /// Runs `PRAGMA quick_check`; `true` means the database file is structurally sound.
    pub fn quick_check(&self) -> Result<bool> {
        self.store.read(|connection| {
            let result: String =
                connection.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
            Ok(result == "ok")
        })
    }
}

/// Refuses to open a directory without a usable database. Pool files next to a missing or empty
/// database are reported, so the database is never silently replaced by an empty one.
fn library_database_state(root: &Path, database: &Path) -> Result<()> {
    let has_database = fs::metadata(database)
        .map(|metadata| metadata.is_file() && metadata.len() > 0)
        .unwrap_or(false);
    if has_database {
        return Ok(());
    }
    let pool_files = fs::read_dir(root.join("tracks"))
        .map(|entries| entries.count())
        .unwrap_or(0);
    Err(if pool_files > 0 {
        StorageError::DatabaseMissing { pool_files }
    } else {
        StorageError::NotALibrary
    })
}

/// Makes the root absolute, so SQLite can never take it for a `file:` URI. A root that is not
/// valid Unicode is refused before anything is created: SQLite on Windows and `VACUUM INTO`
/// backups need the path as text.
fn absolute(root: &Path) -> Result<PathBuf> {
    let root = std::path::absolute(root).map_err(io_error(root))?;
    if root.to_str().is_none() {
        return Err(StorageError::NonUtf8Path(root));
    }
    Ok(root)
}

/// Accepts an empty directory, or one that only holds what an earlier failed attempt of this
/// library left behind: the lock file, empty library directories, and an empty database file
/// without a journal (a crash right after SQLite created it).
fn ensure_creatable(root: &Path) -> Result<()> {
    for entry in fs::read_dir(root).map_err(io_error(root))? {
        let entry = entry.map_err(io_error(root))?;
        let name = entry.file_name();
        let kind = entry.file_type().map_err(io_error(&entry.path()))?;
        let own_lock = name == LOCK_FILE && kind.is_file();
        let own_empty_dir = kind.is_dir()
            && OWN_DIRECTORIES.iter().any(|own| name == *own)
            && fs::read_dir(entry.path())
                .map_err(io_error(&entry.path()))?
                .next()
                .is_none();
        let own_empty_database = name == DATABASE_FILE
            && kind.is_file()
            && entry.metadata().map_err(io_error(&entry.path()))?.len() == 0;
        if !own_lock && !own_empty_dir && !own_empty_database {
            return Err(StorageError::DirectoryNotEmpty);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use spotless_core::{AudioProperties, NewAlbum};

    use super::*;

    fn track(container: AudioContainer) -> NewTrack {
        NewTrack {
            title: "Song".into(),
            artists: vec!["Artist".into()],
            album: None::<NewAlbum>,
            track_number: None,
            disc_number: None,
            duration_ms: None,
            cover: None,
            audio: AudioProperties {
                container,
                codec: "codec".into(),
                bitrate_kbps: None,
                sample_rate_hz: None,
                channels: None,
                lossless: false,
            },
        }
    }

    #[test]
    fn inspect_tells_a_library_from_a_free_and_a_taken_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        assert_eq!(Library::inspect(&root).unwrap(), FolderState::Free);
        fs::create_dir(&root).unwrap();
        assert_eq!(Library::inspect(&root).unwrap(), FolderState::Free);

        drop(Library::create(&root).unwrap());
        assert_eq!(Library::inspect(&root).unwrap(), FolderState::Library);

        let music = dir.path().join("music");
        fs::create_dir(&music).unwrap();
        fs::write(music.join("song.mp3"), b"x").unwrap();
        assert_eq!(Library::inspect(&music).unwrap(), FolderState::Taken);
        assert_eq!(
            Library::inspect(music.join("song.mp3")).unwrap(),
            FolderState::Taken
        );
        assert!(
            !music.join(LOCK_FILE).exists(),
            "inspecting leaves nothing behind"
        );
    }

    #[test]
    fn inspect_accepts_leftovers_and_refuses_a_pool_without_its_database() {
        let dir = tempfile::tempdir().unwrap();
        let leftovers = dir.path().join("leftovers");
        fs::create_dir_all(leftovers.join("tracks")).unwrap();
        fs::write(leftovers.join(LOCK_FILE), b"").unwrap();
        assert_eq!(Library::inspect(&leftovers).unwrap(), FolderState::Free);

        let orphaned = dir.path().join("orphaned");
        fs::create_dir_all(orphaned.join("tracks")).unwrap();
        fs::write(orphaned.join("tracks").join("a.flac"), b"x").unwrap();
        assert_eq!(Library::inspect(&orphaned).unwrap(), FolderState::Taken);
    }

    #[test]
    fn inspect_tells_a_database_of_another_program_from_a_library() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("other");
        fs::create_dir(&other).unwrap();
        let connection = rusqlite::Connection::open(other.join(DATABASE_FILE)).unwrap();
        connection
            .execute_batch("CREATE TABLE items (path TEXT)")
            .unwrap();
        drop(connection);
        assert_eq!(Library::inspect(&other).unwrap(), FolderState::Taken);
    }

    /// An import of `bytes` under one container has written its copy and is about to add the
    /// row when an import under another container finishes first.
    fn lose_the_race(
        library: &Library,
        bytes: &[u8],
    ) -> (PooledFile, ImportOutcome, ImportOutcome) {
        let mut staged = library.pool.stage(&mut &bytes[..]).unwrap();
        let (file, created) = library
            .write_copy(&mut staged, AudioContainer::Mp3)
            .unwrap();
        drop(staged);
        assert!(created);
        let winner = library
            .import(&mut &bytes[..], &track(AudioContainer::Flac))
            .unwrap();
        assert!(winner.created);
        let loser = library
            .register(&file, &track(AudioContainer::Mp3), created)
            .unwrap();
        (file, winner, loser)
    }

    #[test]
    fn an_import_that_lost_the_race_under_another_container_leaves_no_file_behind() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();

        let (_, winner, loser) = lose_the_race(&library, b"one stream, two containers");
        assert_eq!(loser.track_id, winner.track_id);
        assert!(!loser.created);

        let report = library.gc_report().unwrap();
        assert!(report.unindexed_files.is_empty(), "{report:?}");
        assert!(report.removable_files.is_empty(), "{report:?}");
        assert_eq!(library.pool.entries().unwrap().files.len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn a_losing_copy_that_cannot_be_removed_is_left_to_garbage_collection() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();
        let bytes = b"held by a scanner";
        let mut staged = library.pool.stage(&mut &bytes[..]).unwrap();
        let (file, created) = library
            .write_copy(&mut staged, AudioContainer::Mp3)
            .unwrap();
        drop(staged);
        let copy = library.pool.path_for(&file.hash, file.container);
        let holder = fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2)
            .open(&copy)
            .unwrap();
        library
            .import(&mut &bytes[..], &track(AudioContainer::Flac))
            .unwrap();
        library
            .register(&file, &track(AudioContainer::Mp3), created)
            .unwrap();

        assert_eq!(
            library.gc_report().unwrap().removable_files,
            vec![copy.clone()]
        );
        drop(holder);
        assert_eq!(
            library.remove_orphans().unwrap().removed,
            vec![copy.clone()]
        );
        assert!(!copy.exists());
        assert_eq!(library.gc_report().unwrap(), GcReport::default());
    }
}
