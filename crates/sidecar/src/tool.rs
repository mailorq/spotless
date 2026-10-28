// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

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

    /// The file name Tauri gives a bundled external binary next to the application executable.
    pub fn file_name(self) -> String {
        format!("{}{}", self.name(), std::env::consts::EXE_SUFFIX)
    }
}

/// The BLAKE3 hash a bundled binary must have on the target it was built for.
#[derive(Clone, Copy, Debug)]
pub struct Pin {
    pub target: &'static str,
    pub kind: ToolKind,
    pub blake3: &'static str,
}

/// Binaries shipped with the application. Empty until a build of the tools is chosen for
/// distribution; without a pin `Toolset::bundled` refuses to run anything.
pub const PINS: &[Pin] = &[];

/// An executable checked once and kept from changing for as long as this value lives.
#[derive(Debug)]
pub struct Tool {
    kind: ToolKind,
    path: PathBuf,
    guard: Guard,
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
        Ok(Self { kind, path, guard })
    }

    pub fn kind(&self) -> ToolKind {
        self.kind
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Fails when the file was replaced or modified since it was opened.
    pub(crate) fn ensure_unchanged(&self) -> Result<(), ToolError> {
        self.guard.ensure_unchanged(&self.path, self.kind)
    }
}

/// ffmpeg and ffprobe, both checked.
#[derive(Debug)]
pub struct Toolset {
    pub ffmpeg: Tool,
    pub ffprobe: Tool,
}

impl Toolset {
    /// The binaries next to the running executable, as Tauri places external binaries. Each
    /// must match its pin for the target this program was built for.
    pub fn bundled() -> Result<Self, ToolError> {
        let exe = std::env::current_exe().map_err(|source| ToolError::Io {
            path: PathBuf::new(),
            source,
        })?;
        let dir = exe
            .parent()
            .ok_or_else(|| ToolError::NotAFile(exe.clone()))?;
        Self::pinned(dir, PINS, crate::TARGET)
    }

    /// The binaries in `dir`, each checked against its pin in `pins` for `target`.
    pub fn pinned(dir: &Path, pins: &[Pin], target: &str) -> Result<Self, ToolError> {
        let open = |kind: ToolKind| {
            let pin = pins
                .iter()
                .find(|pin| pin.kind == kind && pin.target == target)
                .ok_or(ToolError::NotPinned(kind))?;
            Tool::open(kind, &dir.join(kind.file_name()), Some(pin.blake3))
        };
        Ok(Self {
            ffmpeg: open(ToolKind::Ffmpeg)?,
            ffprobe: open(ToolKind::Ffprobe)?,
        })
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
