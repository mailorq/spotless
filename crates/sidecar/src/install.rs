// SPDX-License-Identifier: GPL-3.0-or-later
//! Unpacks a pinned build of ffmpeg from its archive, whether downloaded or picked by the
//! user. The archive is trusted only as far as its hash and the hash of every file taken.
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};

use spotless_core::Cancel;
use zip::ZipArchive;

use crate::builds::Build;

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
/// taken from `archive`. A failed or cancelled installation leaves `dir` as it was.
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

    let mut staging = dir.as_os_str().to_owned();
    staging.push(".new");
    let staging = PathBuf::from(staging);
    remove_folder(&staging)?;
    fs::create_dir_all(&staging).map_err(io_error(&staging))?;
    let result = unpack(source, archive, build, &staging, cancel).and_then(|()| {
        remove_folder(dir)?;
        fs::rename(&staging, dir).map_err(io_error(dir))
    });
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

/// Removes a folder of the tools; a link or a file in its place is not followed or removed.
fn remove_folder(path: &Path) -> Result<(), InstallError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path).map_err(io_error(path)),
        Ok(_) => Err(io_error(path)(io::ErrorKind::NotADirectory.into())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_error(path)(error)),
    }
}
