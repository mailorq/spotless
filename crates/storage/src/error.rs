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
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("invalid input: {0}")]
    Invalid(#[from] DomainError),
    #[error("position {position} is outside the playlist of length {len}")]
    PositionOutOfRange { position: usize, len: usize },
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

pub(crate) fn io_error(path: &Path) -> impl FnOnce(io::Error) -> StorageError + '_ {
    move |source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    }
}

pub(crate) type Result<T> = std::result::Result<T, StorageError>;
