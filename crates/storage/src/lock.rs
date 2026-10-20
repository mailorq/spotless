// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs::{File, TryLockError};
use std::path::Path;

use crate::error::{Result, StorageError, io_error};

/// Exclusive lock that keeps two processes (two instances, or a development and a release
/// build) from writing the same library. The operating system releases it when the handle is
/// closed, including on a crash.
pub(crate) struct LibraryLock {
    _file: File,
}

impl LibraryLock {
    pub(crate) fn acquire(root: &Path) -> Result<Self> {
        let (file, path) = open_lock_target(root)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(TryLockError::WouldBlock) => Err(StorageError::LibraryLocked),
            Err(TryLockError::Error(source)) => Err(io_error(&path)(source)),
        }
    }
}

// Windows: a dedicated lock file opened without FILE_SHARE_DELETE, so it cannot be deleted or
// renamed while held (a deleted lock file would let a second process in). The lock is a
// mandatory byte-range lock, which is why the database and pool files are never locked.
#[cfg(windows)]
fn open_lock_target(root: &Path) -> Result<(File, std::path::PathBuf)> {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;

    let path = root.join("library.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&path)
        .map_err(io_error(&path))?;
    Ok((file, path))
}

// Unix: an unlinked lock file cannot be detected by the next opener, so the advisory flock is
// taken on the library directory itself, which cannot disappear while it contains the library.
#[cfg(not(windows))]
fn open_lock_target(root: &Path) -> Result<(File, std::path::PathBuf)> {
    let file = File::open(root).map_err(io_error(root))?;
    Ok((file, root.to_path_buf()))
}
