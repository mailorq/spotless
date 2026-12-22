// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use spotless_core::{AudioContainer, ContentHash};
use uuid::Uuid;

use crate::error::{Result, StorageError, io_error};

const STAGING_SUFFIX: &str = ".part";
const COPY_BUFFER_BYTES: usize = 256 * 1024;

/// A fully written and flushed copy in `staging/`. Dropping it without committing removes it.
pub(crate) struct StagedFile {
    path: Option<PathBuf>,
    pub(crate) hash: ContentHash,
    pub(crate) size_bytes: u64,
}

impl StagedFile {
    /// Leaves the staging file on disk, for example to retry a repair on the next open.
    pub(crate) fn keep(mut self) {
        self.path = None;
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommitOutcome {
    Stored,
    AlreadyPresent,
    /// The pool held a file with this name whose content did not match its hash; it was
    /// replaced with the verified copy.
    Repaired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Existing {
    Missing,
    /// A regular file whose content hashes to its name.
    Matching,
    /// A regular file whose content does not match its name.
    Different,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileState {
    Missing,
    File { size_bytes: u64 },
    NotARegularFile,
}

pub(crate) struct PoolEntries {
    pub(crate) files: Vec<(ContentHash, AudioContainer, PathBuf)>,
    pub(crate) unknown: Vec<PathBuf>,
}

/// Flat, content-addressed file store: `tracks/{blake3}.{ext}`. New files are written to
/// `staging/` on the same volume and moved into place, so a reader never sees a partial file.
/// `pending/` holds an empty marker per file whose fate is undecided; see `mark_pending`.
pub(crate) struct Pool {
    tracks: PathBuf,
    staging: PathBuf,
    pending: PathBuf,
    /// Held while a marker is created or removed. Imports of one content do both at once, and
    /// Windows refuses to open or remove a file that is being removed while a handle is open.
    markers_changing: Mutex<()>,
}

impl Pool {
    pub(crate) fn open(root: &Path) -> Result<Self> {
        let pool = Self {
            tracks: root.join("tracks"),
            staging: root.join("staging"),
            pending: root.join("pending"),
            markers_changing: Mutex::new(()),
        };
        pool.check_directories()?;
        Ok(pool)
    }

    /// Refuses links and reparse points in place of the pool directories, so the operations
    /// that check first cannot be redirected outside the library root. Missing directories are
    /// recreated.
    pub(crate) fn check_directories(&self) -> Result<()> {
        ensure_plain_directory(&self.tracks)?;
        ensure_plain_directory(&self.staging)?;
        ensure_plain_directory(&self.pending)
    }

    fn marker_path(&self, hash: &ContentHash, container: AudioContainer) -> PathBuf {
        self.pending
            .join(format!("{}.{}", hash.to_hex(), container.extension()))
    }

    /// Records outside the database that this library itself is about to add or remove the
    /// file. Garbage collection deletes a file only when both this marker and the database
    /// record exist, so a database restored from an older copy, whose records may be stale,
    /// can never cause a file to be deleted.
    pub(crate) fn mark_pending(&self, hash: &ContentHash, container: AudioContainer) -> Result<()> {
        ensure_plain_directory(&self.pending)?;
        let path = self.marker_path(hash, container);
        let _changing = self
            .markers_changing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(io_error(&path))?;
        file.sync_all().map_err(io_error(&path))?;
        sync_directory(&self.pending);
        Ok(())
    }

    pub(crate) fn has_marker(&self, hash: &ContentHash, container: AudioContainer) -> Result<bool> {
        Ok(matches!(
            file_state(&self.marker_path(hash, container))?,
            FileState::File { .. }
        ))
    }

    pub(crate) fn unmark_pending(
        &self,
        hash: &ContentHash,
        container: AudioContainer,
    ) -> Result<()> {
        let _changing = self
            .markers_changing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        remove_if_present(&self.marker_path(hash, container))
    }

    /// Lists regular files with a pool name, the same entries `has_marker` accepts.
    pub(crate) fn markers(&self) -> Result<Vec<(ContentHash, AudioContainer)>> {
        let mut markers = Vec::new();
        for entry in fs::read_dir(&self.pending).map_err(io_error(&self.pending))? {
            let entry = entry.map_err(io_error(&self.pending))?;
            let Some(key) = parse_pool_name(&entry.file_name().to_string_lossy()) else {
                continue;
            };
            if matches!(file_state(&entry.path())?, FileState::File { .. }) {
                markers.push(key);
            }
        }
        Ok(markers)
    }

    pub(crate) fn path_for(&self, hash: &ContentHash, container: AudioContainer) -> PathBuf {
        self.tracks
            .join(format!("{}.{}", hash.to_hex(), container.extension()))
    }

    /// Copies the stream into `staging/` while hashing it, so the hash always describes exactly
    /// the bytes that were written.
    pub(crate) fn stage(&self, reader: &mut dyn Read) -> Result<StagedFile> {
        ensure_plain_directory(&self.staging)?;
        let path = self
            .staging
            .join(format!("{}{STAGING_SUFFIX}", Uuid::now_v7()));
        match write_and_hash(&path, reader) {
            Ok((hash, size_bytes)) => Ok(StagedFile {
                path: Some(path),
                hash,
                size_bytes,
            }),
            Err(error) => {
                let _ = fs::remove_file(&path);
                Err(error)
            }
        }
    }

    /// Moves a staged copy to its pool name. An existing file with that name is kept only if
    /// its content hashes to the same value; otherwise it is replaced. When the move fails the
    /// staged copy stays with the caller, who decides whether to keep or drop it.
    pub(crate) fn commit(
        &self,
        staged: &mut StagedFile,
        container: AudioContainer,
    ) -> Result<CommitOutcome> {
        ensure_plain_directory(&self.tracks)?;
        let target = self.path_for(&staged.hash, container);
        let outcome = match file_state(&target)? {
            FileState::NotARegularFile => return Err(StorageError::PoolConflict(target)),
            FileState::File { size_bytes }
                if size_bytes == staged.size_bytes && hash_file(&target)?.0 == staged.hash =>
            {
                return Ok(CommitOutcome::AlreadyPresent);
            }
            FileState::File { .. } => CommitOutcome::Repaired,
            FileState::Missing => CommitOutcome::Stored,
        };
        let source = staged
            .path
            .take()
            .ok_or(StorageError::CorruptValue("staged file"))?;
        if let Err(error) = fs::rename(&source, &target) {
            staged.path = Some(source);
            // A concurrent import of identical content may have created the target first.
            if let FileState::File { size_bytes } = file_state(&target)?
                && size_bytes == staged.size_bytes
                && hash_file(&target)?.0 == staged.hash
            {
                return Ok(CommitOutcome::AlreadyPresent);
            }
            return Err(io_error(&target)(error));
        }
        sync_directory(&self.tracks);
        Ok(outcome)
    }

    /// Moves a staged copy to `target` outside the pool, over a file that is there.
    pub(crate) fn place(&self, mut staged: StagedFile, target: &Path) -> Result<()> {
        let source = staged
            .path
            .take()
            .ok_or(StorageError::CorruptValue("staged file"))?;
        if let Err(error) = fs::rename(&source, target) {
            staged.path = Some(source);
            return Err(io_error(target)(error));
        }
        if let Some(directory) = target.parent() {
            sync_directory(directory);
        }
        Ok(())
    }

    pub(crate) fn file_state(
        &self,
        hash: &ContentHash,
        container: AudioContainer,
    ) -> Result<FileState> {
        file_state(&self.path_for(hash, container))
    }

    /// What the pool holds under the name of this content. A file that cannot be read is an
    /// error, never an answer.
    pub(crate) fn existing(
        &self,
        hash: &ContentHash,
        container: AudioContainer,
        size_bytes: u64,
    ) -> Result<Existing> {
        let path = self.path_for(hash, container);
        match file_state(&path)? {
            FileState::Missing => Ok(Existing::Missing),
            FileState::NotARegularFile => Err(StorageError::PoolConflict(path)),
            FileState::File { size_bytes: actual }
                if actual == size_bytes && hash_file(&path)?.0 == *hash =>
            {
                Ok(Existing::Matching)
            }
            FileState::File { .. } => Ok(Existing::Different),
        }
    }

    pub(crate) fn remove(&self, hash: &ContentHash, container: AudioContainer) -> Result<()> {
        remove_if_present(&self.path_for(hash, container))
    }

    pub(crate) fn entries(&self) -> Result<PoolEntries> {
        let mut entries = PoolEntries {
            files: Vec::new(),
            unknown: Vec::new(),
        };
        for entry in fs::read_dir(&self.tracks).map_err(io_error(&self.tracks))? {
            let entry = entry.map_err(io_error(&self.tracks))?;
            let path = entry.path();
            let is_file = entry.file_type().map_err(io_error(&path))?.is_file();
            match parse_pool_name(&entry.file_name().to_string_lossy()) {
                Some((hash, container)) if is_file => entries.files.push((hash, container, path)),
                _ => entries.unknown.push(path),
            }
        }
        entries.files.sort_by(|a, b| a.2.cmp(&b.2));
        entries.unknown.sort();
        Ok(entries)
    }

    /// Staging files created by this pool (`{uuid}.part`). Other names are never returned.
    pub(crate) fn staging_leftovers(&self) -> Result<Vec<PathBuf>> {
        let mut files = Vec::new();
        for entry in fs::read_dir(&self.staging).map_err(io_error(&self.staging))? {
            let entry = entry.map_err(io_error(&self.staging))?;
            let path = entry.path();
            let name = entry.file_name();
            let is_ours = name
                .to_str()
                .and_then(|name| name.strip_suffix(STAGING_SUFFIX))
                .is_some_and(|stem| {
                    Uuid::try_parse(stem).is_ok_and(|id| id.hyphenated().to_string() == stem)
                });
            if is_ours && entry.file_type().map_err(io_error(&path))?.is_file() {
                files.push(path);
            }
        }
        files.sort();
        Ok(files)
    }

    /// Takes over an interrupted staging file, so it can be committed or discarded.
    pub(crate) fn adopt_staging(&self, path: PathBuf) -> Result<StagedFile> {
        let (hash, size_bytes) = hash_file(&path)?;
        Ok(StagedFile {
            path: Some(path),
            hash,
            size_bytes,
        })
    }
}

fn write_and_hash(path: &Path, reader: &mut dyn Read) -> Result<(ContentHash, u64)> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io_error(path))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0u8; COPY_BUFFER_BYTES];
    let mut size: u64 = 0;
    loop {
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read.min(buffer.len()),
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(source) => return Err(io_error(path)(source)),
        };
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read]).map_err(io_error(path))?;
        size += read as u64;
    }
    file.sync_all().map_err(io_error(path))?;
    Ok((ContentHash::from_bytes(*hasher.finalize().as_bytes()), size))
}

pub(crate) fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(source) => Err(io_error(path)(source)),
    }
}

/// The hash a file has in the library.
pub fn content_hash(path: &Path) -> Result<ContentHash> {
    Ok(hash_file(path)?.0)
}

pub(crate) fn hash_file(path: &Path) -> Result<(ContentHash, u64)> {
    let mut file = File::open(path).map_err(io_error(path))?;
    let mut hasher = blake3::Hasher::new();
    let size = std::io::copy(&mut file, &mut hasher).map_err(io_error(path))?;
    Ok((ContentHash::from_bytes(*hasher.finalize().as_bytes()), size))
}

pub(crate) fn file_state(path: &Path) -> Result<FileState> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !is_reparse_point(&metadata) => Ok(FileState::File {
            size_bytes: metadata.len(),
        }),
        Ok(_) => Ok(FileState::NotARegularFile),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(FileState::Missing),
        Err(source) => Err(io_error(path)(source)),
    }
}

pub(crate) fn is_plain_directory(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.is_dir() && !is_reparse_point(&metadata))
}

pub(crate) fn ensure_plain_directory(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !is_reparse_point(&metadata) => Ok(()),
        Ok(_) => Err(StorageError::UnsafeDirectory(path.to_path_buf())),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            fs::create_dir(path).map_err(io_error(path))?;
            Ok(())
        }
        Err(source) => Err(io_error(path)(source)),
    }
}

#[cfg(windows)]
fn is_reparse_point(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_type().is_symlink()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(metadata: &Metadata) -> bool {
    metadata.file_type().is_symlink()
}

fn parse_pool_name(name: &str) -> Option<(ContentHash, AudioContainer)> {
    let (stem, extension) = name.split_once('.')?;
    Some((
        stem.parse().ok()?,
        AudioContainer::from_extension(extension).ok()?,
    ))
}

// Best effort, like SQLite itself: some filesystems cannot flush a directory.
#[cfg(unix)]
fn sync_directory(path: &Path) {
    if let Ok(directory) = File::open(path) {
        let _ = directory.sync_all();
    }
}

#[cfg(windows)]
fn sync_directory(path: &Path) {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    if let Ok(directory) = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
    {
        let _ = directory.sync_all();
    }
}

#[cfg(not(any(unix, windows)))]
fn sync_directory(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool() -> (tempfile::TempDir, Pool) {
        let dir = tempfile::tempdir().unwrap();
        let pool = Pool::open(dir.path()).unwrap();
        (dir, pool)
    }

    fn store(pool: &Pool, bytes: &[u8], container: AudioContainer) -> (ContentHash, CommitOutcome) {
        let mut staged = pool.stage(&mut &bytes[..]).unwrap();
        let hash = staged.hash;
        (hash, pool.commit(&mut staged, container).unwrap())
    }

    #[test]
    fn stores_files_under_their_blake3_hash() {
        let (_dir, pool) = pool();
        let data = b"audio bytes".repeat(100_000);
        let (hash, outcome) = store(&pool, &data, AudioContainer::Flac);
        assert_eq!(outcome, CommitOutcome::Stored);
        assert_eq!(hash.as_bytes(), blake3::hash(&data).as_bytes());
        assert_eq!(
            fs::read(pool.path_for(&hash, AudioContainer::Flac)).unwrap(),
            data
        );
        assert!(pool.staging_leftovers().unwrap().is_empty());
    }

    #[test]
    fn identical_content_is_stored_once() {
        let (_dir, pool) = pool();
        assert_eq!(
            store(&pool, b"same", AudioContainer::Mp3).1,
            CommitOutcome::Stored
        );
        assert_eq!(
            store(&pool, b"same", AudioContainer::Mp3).1,
            CommitOutcome::AlreadyPresent
        );
        assert_eq!(pool.entries().unwrap().files.len(), 1);
        assert!(pool.staging_leftovers().unwrap().is_empty());
    }

    #[test]
    fn a_damaged_pool_file_is_replaced_by_the_verified_copy() {
        let (_dir, pool) = pool();
        let (hash, _) = store(&pool, b"original", AudioContainer::Mp3);
        let path = pool.path_for(&hash, AudioContainer::Mp3);
        for damaged in [&b"ORIGINAL"[..], &b"truncated-and-longer"[..]] {
            fs::write(&path, damaged).unwrap();
            assert_eq!(
                store(&pool, b"original", AudioContainer::Mp3).1,
                CommitOutcome::Repaired
            );
            assert_eq!(fs::read(&path).unwrap(), b"original");
        }
        assert!(pool.staging_leftovers().unwrap().is_empty());
    }

    #[test]
    fn a_directory_in_place_of_a_pool_file_is_a_conflict() {
        let (_dir, pool) = pool();
        let mut staged = pool.stage(&mut &b"x"[..]).unwrap();
        fs::create_dir(pool.path_for(&staged.hash, AudioContainer::Mp3)).unwrap();
        assert!(matches!(
            pool.commit(&mut staged, AudioContainer::Mp3),
            Err(StorageError::PoolConflict(_))
        ));
        drop(staged);
        assert!(pool.staging_leftovers().unwrap().is_empty());
    }

    #[test]
    fn a_failing_reader_leaves_no_staging_file() {
        struct Failing;
        impl Read for Failing {
            fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("disconnected"))
            }
        }
        let (_dir, pool) = pool();
        assert!(pool.stage(&mut Failing).is_err());
        assert!(pool.staging_leftovers().unwrap().is_empty());
    }

    #[test]
    fn an_uncommitted_staged_file_is_removed_on_drop() {
        let (_dir, pool) = pool();
        drop(pool.stage(&mut &b"abandoned"[..]).unwrap());
        assert!(pool.staging_leftovers().unwrap().is_empty());
    }

    #[test]
    fn only_pool_created_names_count_as_staging_leftovers() {
        let (dir, pool) = pool();
        let staging = dir.path().join("staging");
        fs::write(staging.join("holiday-video.mp4.part"), b"user").unwrap();
        let simple = Uuid::now_v7().simple().to_string();
        fs::write(staging.join(format!("{simple}.part")), b"other form").unwrap();
        let ours = staging.join(format!("{}.part", Uuid::now_v7()));
        fs::write(&ours, b"interrupted").unwrap();
        assert_eq!(pool.staging_leftovers().unwrap(), vec![ours]);
    }

    #[test]
    fn imports_of_one_content_can_mark_and_unmark_it_at_the_same_time() {
        let (_dir, pool) = pool();
        let hash = ContentHash::from_bytes([7; 32]);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..200 {
                        pool.mark_pending(&hash, AudioContainer::Flac).unwrap();
                        pool.unmark_pending(&hash, AudioContainer::Flac).unwrap();
                    }
                });
            }
        });
    }

    #[test]
    fn pending_markers_are_listed_and_removed() {
        let (_dir, pool) = pool();
        let hash = ContentHash::from_bytes([7; 32]);
        assert!(!pool.has_marker(&hash, AudioContainer::Flac).unwrap());
        pool.mark_pending(&hash, AudioContainer::Flac).unwrap();
        pool.mark_pending(&hash, AudioContainer::Flac).unwrap();
        assert!(pool.has_marker(&hash, AudioContainer::Flac).unwrap());
        assert_eq!(pool.markers().unwrap(), vec![(hash, AudioContainer::Flac)]);
        pool.unmark_pending(&hash, AudioContainer::Flac).unwrap();
        assert!(pool.markers().unwrap().is_empty());
    }

    #[test]
    fn a_directory_with_a_marker_name_is_not_a_marker() {
        let (dir, pool) = pool();
        let hash = ContentHash::from_bytes([9; 32]);
        fs::create_dir(
            dir.path()
                .join("pending")
                .join(format!("{}.mp3", hash.to_hex())),
        )
        .unwrap();
        assert!(pool.markers().unwrap().is_empty());
        assert!(!pool.has_marker(&hash, AudioContainer::Mp3).unwrap());
    }

    #[test]
    fn existing_files_are_classified_by_their_content() {
        let (_dir, pool) = pool();
        let (hash, _) = store(&pool, b"content", AudioContainer::Ogg);
        let existing = |container, size| pool.existing(&hash, container, size).unwrap();
        assert_eq!(existing(AudioContainer::Ogg, 7), Existing::Matching);
        assert_eq!(existing(AudioContainer::Ogg, 8), Existing::Different);
        assert_eq!(existing(AudioContainer::Mp3, 7), Existing::Missing);
        fs::write(pool.path_for(&hash, AudioContainer::Ogg), b"CONTENT").unwrap();
        assert_eq!(existing(AudioContainer::Ogg, 7), Existing::Different);
        fs::create_dir(pool.path_for(&hash, AudioContainer::Flac)).unwrap();
        assert!(matches!(
            pool.existing(&hash, AudioContainer::Flac, 7),
            Err(StorageError::PoolConflict(_))
        ));
    }

    #[test]
    fn foreign_names_are_reported_as_unknown() {
        let (dir, pool) = pool();
        let tracks = dir.path().join("tracks");
        fs::write(tracks.join("notes.txt"), b"x").unwrap();
        fs::write(tracks.join(format!("{}.exe", "a".repeat(64))), b"x").unwrap();
        fs::create_dir(tracks.join(format!("{}.mp3", "b".repeat(64)))).unwrap();
        let entries = pool.entries().unwrap();
        assert!(entries.files.is_empty());
        assert_eq!(entries.unknown.len(), 3);
    }

    #[test]
    fn a_file_in_place_of_a_pool_directory_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("tracks"), b"not a directory").unwrap();
        assert!(matches!(
            Pool::open(dir.path()),
            Err(StorageError::UnsafeDirectory(_))
        ));
    }
}
