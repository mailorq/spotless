// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use uuid::Uuid;

/// The directory where files wait while they are checked. Every import works in a
/// directory of its own, named by a fresh UUID, that is removed when the import ends.
#[derive(Clone, Debug)]
pub struct Quarantine {
    root: PathBuf,
}

impl Quarantine {
    /// Opens `root`, which must be a plain directory, and removes the work directories an
    /// earlier session left behind. Only entries named like a work directory are touched,
    /// and links are never followed.
    pub fn open(root: PathBuf) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(&root)?;
        if !metadata.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the quarantine is not a plain directory",
            ));
        }
        for entry in fs::read_dir(&root)? {
            let entry = entry?;
            let ours = entry
                .file_name()
                .to_str()
                .is_some_and(|name| Uuid::try_parse(name).is_ok());
            if ours && entry.file_type()?.is_dir() {
                // A file still held by another program stays until the next session.
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Ok(Self { root })
    }

    pub(crate) fn job(&self) -> io::Result<JobDir> {
        let path = self.root.join(Uuid::now_v7().to_string());
        fs::create_dir(&path)?;
        Ok(JobDir { path })
    }

    /// Fails when the directory is gone.
    pub(crate) fn ensure_present(&self) -> io::Result<()> {
        fs::symlink_metadata(&self.root).map(drop)
    }
}

/// A work directory that is deleted with everything in it when this value is dropped.
#[derive(Debug)]
pub(crate) struct JobDir {
    path: PathBuf,
}

impl JobDir {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for JobDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_directories_are_removed_when_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let quarantine = Quarantine::open(dir.path().to_path_buf()).unwrap();
        let job = quarantine.job().unwrap();
        fs::write(job.path().join("input"), b"data").unwrap();
        let path = job.path().to_path_buf();
        assert!(path.starts_with(dir.path()));
        drop(job);
        assert!(!path.exists());
    }

    #[test]
    fn leftovers_of_an_earlier_session_are_removed_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let leftover = dir.path().join(Uuid::now_v7().to_string());
        fs::create_dir(&leftover).unwrap();
        fs::write(leftover.join("input"), b"old").unwrap();
        let foreign_dir = dir.path().join("keep-me");
        fs::create_dir(&foreign_dir).unwrap();
        let named_file = dir.path().join(Uuid::now_v7().to_string());
        fs::write(&named_file, b"not a work directory").unwrap();

        Quarantine::open(dir.path().to_path_buf()).unwrap();
        assert!(!leftover.exists());
        assert!(foreign_dir.exists());
        assert!(named_file.exists());
    }

    #[test]
    fn a_file_in_place_of_the_quarantine_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("quarantine");
        fs::write(&file, b"").unwrap();
        assert!(Quarantine::open(file).is_err());
    }
}
