// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::builds::{Build, PinnedFile};
use crate::error::ToolError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolKind {
    Ffmpeg,
    Ffprobe,
}

impl ToolKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ffmpeg => "ffmpeg",
            Self::Ffprobe => "ffprobe",
        }
    }

    pub fn file_name(self) -> String {
        format!("{}{}", self.name(), std::env::consts::EXE_SUFFIX)
    }
}

/// An executable checked once and kept from changing for as long as this value lives.
#[derive(Debug)]
pub struct Tool {
    kind: ToolKind,
    path: PathBuf,
    guard: Guard,
    /// Set for a tool of an installed build.
    folder: Option<Arc<Folder>>,
}

/// The folder of an installed build. Nothing but its files may be in it: Windows loads a
/// library from the folder of a program before the one of the system.
#[derive(Debug)]
struct Folder {
    path: PathBuf,
    names: Vec<&'static str>,
    /// The files that are not started, checked and held like the tools.
    libraries: Vec<(PathBuf, Guard)>,
}

fn ensure_only(dir: &Path, names: &[&str]) -> Result<(), ToolError> {
    let io_error = |source| ToolError::Io {
        path: dir.to_path_buf(),
        source,
    };
    for entry in fs::read_dir(dir).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        if !names.iter().any(|name| entry.file_name() == *name) {
            return Err(ToolError::Foreign(entry.path()));
        }
    }
    Ok(())
}

fn library(path: &Path, expected: &str) -> Result<(PathBuf, Guard), ToolError> {
    let mismatch = || ToolError::Mismatch(path.to_path_buf());
    if !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file()) {
        return Err(mismatch());
    }
    let (guard, mut file) = Guard::open(path)?;
    let actual = hash(&mut file).map_err(|source| ToolError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    if actual != expected {
        return Err(mismatch());
    }
    Ok((path.to_path_buf(), guard))
}

impl Tool {
    /// Opens `path`, which must be a regular file, and checks its hash when `expected` is
    /// given (lowercase hex BLAKE3).
    pub fn open(kind: ToolKind, path: &Path, expected: Option<&str>) -> Result<Self, ToolError> {
        let path = std::path::absolute(path).map_err(|source| ToolError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let metadata = fs::symlink_metadata(&path).map_err(|source| match source.kind() {
            io::ErrorKind::NotFound => ToolError::Missing(kind),
            _ => ToolError::Io {
                path: path.clone(),
                source,
            },
        })?;
        if !metadata.is_file() {
            return Err(ToolError::NotAFile(path));
        }
        // Directory links on the way are resolved once, here: a link turned elsewhere later
        // does not change which file starts.
        let path = fs::canonicalize(&path).map_err(|source| ToolError::Io {
            path: path.clone(),
            source,
        })?;
        let (guard, mut file) = Guard::open(&path)?;
        if let Some(expected) = expected {
            let actual = hash(&mut file).map_err(|source| ToolError::Io {
                path: path.clone(),
                source,
            })?;
            if actual != expected {
                return Err(ToolError::HashMismatch(kind));
            }
        }
        Ok(Self {
            kind,
            path,
            guard,
            folder: None,
        })
    }

    pub fn kind(&self) -> ToolKind {
        self.kind
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Fails when the file was replaced or modified since it was opened.
    pub(crate) fn ensure_unchanged(&self) -> Result<(), ToolError> {
        self.guard.ensure_unchanged(&self.path, self.kind)?;
        if let Some(folder) = &self.folder {
            ensure_only(&folder.path, &folder.names)?;
            for (path, guard) in &folder.libraries {
                guard.ensure_unchanged(path, self.kind)?;
            }
        }
        Ok(())
    }
}

/// ffmpeg and ffprobe, both checked.
#[derive(Debug)]
pub struct Toolset {
    pub ffmpeg: Tool,
    pub ffprobe: Tool,
}

impl Toolset {
    /// The files of `build` installed in `dir`. The folder must hold exactly them, each
    /// matching its pin, and is looked at again before every start.
    pub fn installed(dir: &Path, build: &Build) -> Result<Self, ToolError> {
        let dir = fs::canonicalize(dir).map_err(|source| match source.kind() {
            io::ErrorKind::NotFound => ToolError::Missing(ToolKind::Ffmpeg),
            _ => ToolError::Io {
                path: dir.to_path_buf(),
                source,
            },
        })?;
        let tool_pin = |kind: ToolKind| {
            build
                .files
                .iter()
                .find(|file| file.name == kind.file_name())
                .ok_or(ToolError::NotPinned(kind))
        };
        let (ffmpeg, ffprobe) = (tool_pin(ToolKind::Ffmpeg)?, tool_pin(ToolKind::Ffprobe)?);
        let names: Vec<&'static str> = build.files.iter().map(|file| file.name).collect();
        ensure_only(&dir, &names)?;
        let libraries = build
            .files
            .iter()
            .filter(|file| file.name != ffmpeg.name && file.name != ffprobe.name)
            .map(|file| library(&dir.join(file.name), file.blake3))
            .collect::<Result<Vec<_>, _>>()?;
        let folder = Arc::new(Folder {
            path: dir.clone(),
            names,
            libraries,
        });
        let open = |kind, pin: &PinnedFile| {
            let mut tool = Tool::open(kind, &dir.join(pin.name), Some(pin.blake3))?;
            tool.folder = Some(Arc::clone(&folder));
            Ok::<_, ToolError>(tool)
        };
        Ok(Self {
            ffmpeg: open(ToolKind::Ffmpeg, ffmpeg)?,
            ffprobe: open(ToolKind::Ffprobe, ffprobe)?,
        })
    }

    /// Whether `dir` looks like an installation of `build`, told from the names and sizes of the
    /// files. Quick, and no proof: only what `installed` returns can be started.
    pub fn looks_installed(dir: &Path, build: &Build) -> bool {
        let names: Vec<&str> = build.files.iter().map(|file| file.name).collect();
        let as_pinned = |file: &PinnedFile| {
            fs::symlink_metadata(dir.join(file.name))
                .is_ok_and(|metadata| metadata.is_file() && metadata.len() == file.bytes)
        };
        build.files.iter().all(as_pinned) && ensure_only(dir, &names).is_ok()
    }

    /// The binaries in `dir` without a hash check, for tests and development builds that use
    /// a locally installed ffmpeg.
    pub fn unpinned(dir: &Path) -> Result<Self, ToolError> {
        Ok(Self {
            ffmpeg: Tool::open(
                ToolKind::Ffmpeg,
                &dir.join(ToolKind::Ffmpeg.file_name()),
                None,
            )?,
            ffprobe: Tool::open(
                ToolKind::Ffprobe,
                &dir.join(ToolKind::Ffprobe.file_name()),
                None,
            )?,
        })
    }
}

pub(crate) fn hash(file: &mut File) -> io::Result<String> {
    let mut hasher = blake3::Hasher::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(hasher.finalize().to_hex().to_string());
        }
        hasher.update(&buffer[..read]);
    }
}

/// On Windows the file stays open without write or delete sharing, so nobody can modify,
/// rename or delete it while the guard lives; starting it still works. Unix has no such
/// lock, so the identity of the file is compared before each start instead.
#[derive(Debug)]
struct Guard {
    #[cfg(windows)]
    _file: File,
    #[cfg(unix)]
    identity: Identity,
}

#[cfg(windows)]
impl Guard {
    fn open(path: &Path) -> Result<(Self, File), ToolError> {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x1;
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)
            .map_err(|source| ToolError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        let reader = file.try_clone().map_err(|source| ToolError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Ok((Self { _file: file }, reader))
    }

    fn ensure_unchanged(&self, _path: &Path, _kind: ToolKind) -> Result<(), ToolError> {
        Ok(())
    }
}

/// The modification time can be set back by anyone who can write the file; the status change
/// time cannot, and every write moves it.
#[cfg(unix)]
#[derive(Debug, PartialEq, Eq)]
struct Identity {
    device: u64,
    inode: u64,
    len: u64,
    modified: Option<std::time::SystemTime>,
    changed: (i64, i64),
}

#[cfg(unix)]
impl Identity {
    fn of(metadata: &fs::Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            len: metadata.len(),
            modified: metadata.modified().ok(),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        }
    }
}

#[cfg(unix)]
impl Guard {
    fn open(path: &Path) -> Result<(Self, File), ToolError> {
        let io_error = |source| ToolError::Io {
            path: path.to_path_buf(),
            source,
        };
        let file = File::open(path).map_err(io_error)?;
        let identity = Identity::of(&file.metadata().map_err(io_error)?);
        Ok((Self { identity }, file))
    }

    fn ensure_unchanged(&self, path: &Path, kind: ToolKind) -> Result<(), ToolError> {
        let current = fs::symlink_metadata(path).map_err(|source| ToolError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if !current.is_file() || Identity::of(&current) != self.identity {
            return Err(ToolError::Changed(kind));
        }
        Ok(())
    }
}
