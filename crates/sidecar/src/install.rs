// SPDX-License-Identifier: GPL-3.0-or-later
//! Unpacks a pinned build of ffmpeg from its archive, whether downloaded or picked by the
//! user. The archive is trusted only as far as its hash and the hash of every file taken.
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use spotless_core::Cancel;
use zip::ZipArchive;

use crate::builds::Build;

/// Added to the name of the tool folder for the one the new files are written to and for the
/// old one while it is replaced.
const STAGING: &str = ".new";
const PREVIOUS: &str = ".old";
/// How long a rename of a tool folder is tried while a file in it is open.
const RENAME_PATIENCE: Duration = Duration::from_secs(10);
const RENAME_RETRY: Duration = Duration::from_millis(100);

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("the archive is not the pinned build")]
    WrongArchive,
    #[error("the installation was cancelled")]
    Cancelled,
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> InstallError + '_ {
    move |source| InstallError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Replaces the folder `dir`, which belongs to the tools alone, with the files of `build`
/// taken from `archive`. A failed or cancelled installation leaves `dir` as it was. The
/// caller keeps installations of one folder from running at once.
pub fn install(
    archive: &Path,
    build: &Build,
    dir: &Path,
    cancel: &Cancel,
) -> Result<(), InstallError> {
    let mut source = File::open(archive).map_err(io_error(archive))?;
    let found = copy_hashed(
        &mut source,
        &mut io::sink(),
        build.archive_bytes,
        cancel,
        (archive, archive),
    )?;
    if found != (build.archive_bytes, build.archive_blake3.to_owned()) {
        return Err(InstallError::WrongArchive);
    }
    source.rewind().map_err(io_error(archive))?;

    let staging = sibling(dir, STAGING);
    remove_folder(&staging)?;
    fs::create_dir_all(&staging).map_err(io_error(&staging))?;
    let result = unpack(source, archive, build, &staging, cancel)
        .and_then(|()| replace(dir, &staging, cancel, RENAME_PATIENCE));
    if result.is_err() {
        let _ = remove_folder(&staging);
    }
    result
}

fn unpack(
    source: File,
    archive: &Path,
    build: &Build,
    into: &Path,
    cancel: &Cancel,
) -> Result<(), InstallError> {
    let mut zip = ZipArchive::new(source).map_err(|_| InstallError::WrongArchive)?;
    for file in build.files {
        let mut entry = zip
            .by_name(file.archived)
            .map_err(|_| InstallError::WrongArchive)?;
        // The name comes from the pin, never from the archive.
        let path = into.join(file.name);
        let mut target = File::create_new(&path).map_err(io_error(&path))?;
        let found = copy_hashed(
            &mut entry,
            &mut target,
            file.bytes,
            cancel,
            (archive, &path),
        )?;
        if found != (file.bytes, file.blake3.to_owned()) {
            return Err(InstallError::WrongArchive);
        }
        target.sync_all().map_err(io_error(&path))?;
    }
    Ok(())
}

/// Copies at most `limit` bytes and returns how many there were and their BLAKE3 hash. A
/// longer input is not the pinned one. The paths name the input and output in errors.
fn copy_hashed(
    from: &mut impl Read,
    to: &mut impl Write,
    limit: u64,
    cancel: &Cancel,
    (input, output): (&Path, &Path),
) -> Result<(u64, String), InstallError> {
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0; 1 << 16];
    let mut length = 0;
    loop {
        if cancel.is_cancelled() {
            return Err(InstallError::Cancelled);
        }
        let read = from.read(&mut buffer).map_err(io_error(input))?;
        if read == 0 {
            return Ok((length, hasher.finalize().to_hex().to_string()));
        }
        length += read as u64;
        if length > limit {
            return Err(InstallError::WrongArchive);
        }
        hasher.update(&buffer[..read]);
        to.write_all(&buffer[..read]).map_err(io_error(output))?;
    }
}

/// Removes what an installation into `dir` leaves beside it when its process is killed. The
/// caller keeps installations of the folder from running meanwhile.
pub fn remove_leftovers(dir: &Path) -> Result<(), InstallError> {
    let staging = remove_folder(&sibling(dir, STAGING));
    remove_folder(&sibling(dir, PREVIOUS)).and(staging)
}

fn sibling(dir: &Path, suffix: &str) -> PathBuf {
    let mut path = dir.as_os_str().to_owned();
    path.push(suffix);
    PathBuf::from(path)
}

/// Puts `staging` where `dir` is. The old folder is moved aside first, which fails as a whole
/// while a file in it is open, and comes back when the new one cannot take its place.
fn replace(
    dir: &Path,
    staging: &Path,
    cancel: &Cancel,
    patience: Duration,
) -> Result<(), InstallError> {
    let previous = sibling(dir, PREVIOUS);
    remove_folder(&previous)?;
    let had_previous = is_folder(dir)?;
    if had_previous {
        rename_when_free(dir, &previous, cancel, patience)?;
    }
    if let Err(error) = rename_when_free(staging, dir, cancel, patience) {
        if had_previous {
            let _ = fs::rename(&previous, dir);
        }
        return Err(error);
    }
    // Left behind while a file in it is read; the next installation removes it.
    let _ = remove_folder(&previous);
    Ok(())
}

/// Windows refuses to rename a folder while anything holds a file in it, and a scanner reads
/// new programs for a moment, so the rename is tried for a while.
fn rename_when_free(
    from: &Path,
    to: &Path,
    cancel: &Cancel,
    patience: Duration,
) -> Result<(), InstallError> {
    let deadline = Instant::now() + patience;
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) if Instant::now() >= deadline => return Err(io_error(from)(error)),
            Err(_) => {}
        }
        if cancel.is_cancelled() {
            return Err(InstallError::Cancelled);
        }
        thread::sleep(RENAME_RETRY);
    }
}

/// Whether a folder of the tools is there; a link or a file in its place is refused.
fn is_folder(path: &Path) -> Result<bool, InstallError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Ok(true),
        Ok(_) => Err(io_error(path)(io::ErrorKind::NotADirectory.into())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io_error(path)(error)),
    }
}

/// Removes a folder of the tools; a link or a file in its place is not followed or removed.
fn remove_folder(path: &Path) -> Result<(), InstallError> {
    if is_folder(path)? {
        fs::remove_dir_all(path).map_err(io_error(path))?;
    }
    Ok(())
}

// Unix renames folders with open files, so only Windows has these cases.
#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn folder(path: &Path, files: &[&str]) {
        fs::create_dir(path).unwrap();
        for name in files {
            fs::write(path.join(name), name).unwrap();
        }
    }

    #[test]
    fn a_new_folder_takes_its_place_once_nothing_reads_it() {
        let root = tempfile::tempdir().unwrap();
        let (dir, staging) = (root.path().join("tools"), root.path().join("tools.new"));
        folder(&dir, &["old"]);
        folder(&staging, &["new"]);
        let reader = File::open(staging.join("new")).unwrap();
        let release = thread::spawn(move || {
            thread::sleep(Duration::from_millis(500));
            drop(reader);
        });
        replace(&dir, &staging, &Cancel::new(), Duration::from_secs(10)).unwrap();
        release.join().unwrap();
        assert!(dir.join("new").exists());
        assert!(!dir.join("old").exists());
        assert!(!staging.exists() && !sibling(&dir, ".old").exists());
    }

    #[test]
    fn a_folder_stays_whole_when_the_new_one_cannot_replace_it() {
        let root = tempfile::tempdir().unwrap();
        let (dir, staging) = (root.path().join("tools"), root.path().join("tools.new"));
        folder(&dir, &["first", "second"]);
        folder(&staging, &["new"]);
        let patience = Duration::from_millis(200);
        for held in [dir.join("second"), staging.join("new")] {
            let reader = File::open(held).unwrap();
            assert!(matches!(
                replace(&dir, &staging, &Cancel::new(), patience),
                Err(InstallError::Io { .. })
            ));
            drop(reader);
            assert!(dir.join("first").exists() && dir.join("second").exists());
        }
    }
}
