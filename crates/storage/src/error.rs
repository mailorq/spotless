// SPDX-License-Identifier: GPL-3.0-or-later
use std::io;
use std::path::{Path, PathBuf};

use spotless_core::DomainError;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("the library is already open")]
    LibraryLocked,
    #[error("no library exists at this location")]
    NotALibrary,
    #[error("the library database is missing while the pool holds {pool_files} files")]
    DatabaseMissing { pool_files: usize },
    #[error("the directory is not empty and does not contain a library")]
    DirectoryNotEmpty,
    #[error("the database belongs to another application")]
    ForeignDatabase,
    #[error("the database schema does not match the expected schema")]
    SchemaMismatch,
    #[error("the library database is read-only")]
    ReadOnlyDatabase,
    #[error("the library database failed its integrity check")]
    DatabaseCorrupt,
    #[error("database schema version {found} is newer than the supported version {supported}")]
    SchemaTooNew { found: i64, supported: i64 },
    #[error("a library directory is a link or not a directory: {0}")]
    UnsafeDirectory(PathBuf),
    #[error("the caller cancelled the change")]
    Cancelled,
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("invalid input: {0}")]
    Invalid(#[from] DomainError),
    #[error("the playlist would exceed {0} items")]
    PlaylistTooLarge(usize),
    #[error("a pool entry with this name is not a regular file: {0}")]
    PoolConflict(PathBuf),
    #[error("database setting `{0}` could not be applied")]
    Pragma(&'static str),
    #[error("stored value is invalid: {0}")]
    CorruptValue(&'static str),
    #[error("path is not valid UTF-8: {0}")]
    NonUtf8Path(PathBuf),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

impl StorageError {
    /// The volume of the library is full, either for the pool or for the database.
    pub fn is_disk_full(&self) -> bool {
        match self {
            Self::Io { source, .. } => source.kind() == io::ErrorKind::StorageFull,
            Self::Sqlite(rusqlite::Error::SqliteFailure(error, _)) => {
                error.code == rusqlite::ErrorCode::DiskFull
            }
            _ => false,
        }
    }

    /// The database cannot be used as it is, whatever is done to the folder or the volume.
    pub fn is_damage(&self) -> bool {
        match self {
            Self::DatabaseCorrupt
            | Self::DatabaseMissing { .. }
            | Self::ForeignDatabase
            | Self::SchemaMismatch => true,
            Self::Sqlite(rusqlite::Error::SqliteFailure(error, _)) => matches!(
                error.code,
                rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase
            ),
            _ => false,
        }
    }

    /// The extended result code when SQLite failed. Its text may hold a path or a stored value.
    pub fn sqlite_code(&self) -> Option<i32> {
        match self {
            Self::Sqlite(rusqlite::Error::SqliteFailure(error, _)) => Some(error.extended_code),
            _ => None,
        }
    }
}

pub(crate) fn io_error(path: &Path) -> impl FnOnce(io::Error) -> StorageError + '_ {
    move |source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    }
}

pub(crate) type Result<T> = std::result::Result<T, StorageError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_volume_is_recognized_from_the_pool_and_the_database() {
        let pool = io_error(Path::new("x"))(io::ErrorKind::StorageFull.into());
        assert!(pool.is_disk_full());
        let database = StorageError::Sqlite(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
            None,
        ));
        assert!(database.is_disk_full());
        assert_eq!(database.sqlite_code(), Some(rusqlite::ffi::SQLITE_FULL));
        assert_eq!(pool.sqlite_code(), None);
        assert!(!io_error(Path::new("x"))(io::ErrorKind::NotFound.into()).is_disk_full());
        assert!(!StorageError::LibraryLocked.is_disk_full());
    }
}
