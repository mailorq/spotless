// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use spotless_ingest::{SourceFormat, detect_format};
use spotless_sidecar::Cancel;
use walkdir::WalkDir;

/// Bounds of one scan, so a huge or deeply nested tree costs a known amount of time and
/// memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanLimits {
    /// Directory levels below the chosen folder.
    pub max_depth: usize,
    /// Entries of any kind looked at; the scan stops there and says so.
    pub max_entries: usize,
    /// Files larger than this are skipped without being read.
    pub max_file_bytes: u64,
}

impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            max_depth: 32,
            max_entries: 500_000,
            max_file_bytes: 2 << 30,
        }
    }
}

/// A file whose first bytes are those of an accepted container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub path: PathBuf,
    /// The path below the chosen folder, for reports.
    pub relative: PathBuf,
    pub len: u64,
    pub format: SourceFormat,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    pub candidates: Vec<Candidate>,
    /// Files that are not in an accepted container.
    pub not_audio: u64,
    /// Symbolic links and junctions, which are never followed.
    pub links: u64,
    /// Files above the size limit.
    pub too_large: u64,
    /// Entries that are neither files nor directories, such as named pipes and devices.
    pub not_files: u64,
    /// Paths below the chosen folder that could not be read.
    pub unreadable: Vec<PathBuf>,
    /// The entry limit was reached before the whole tree was seen.
    pub truncated: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ScanError {
    /// The chosen path is not a directory that can be read.
    NotAFolder,
    /// The chosen folder lies inside the folder left out.
    Excluded,
    Cancelled,
}

/// Lists the audio files below `root`. Links are not followed, so the scan stays inside the
/// chosen folder and cannot loop; the type of a file comes from its first bytes, not from
/// its name. Files are only opened for reading. `skip`, with everything below it, is left out:
/// the library itself, when it lies inside the chosen folder.
pub fn scan(
    root: &Path,
    skip: Option<&Path>,
    limits: &ScanLimits,
    cancel: &Cancel,
) -> Result<Scan, ScanError> {
    // Windows drops a trailing period or space from every part of a normal path, so a folder
    // named "sub." would be read as its sibling "sub", which may be a link out of the chosen
    // folder. The canonical form of the root is verbatim there, and so is every path the walk
    // builds from it.
    let root = fs::canonicalize(root).map_err(|_| ScanError::NotAFolder)?;
    let root = root.as_path();
    if !root.is_dir() {
        return Err(ScanError::NotAFolder);
    }
    // In the same verbatim form as the paths of the walk.
    let skip = skip.and_then(|path| fs::canonicalize(path).ok());
    if skip.as_deref().is_some_and(|skip| root.starts_with(skip)) {
        return Err(ScanError::Excluded);
    }
    let mut scan = Scan::default();
    let walk = WalkDir::new(root)
        .follow_links(false)
        .max_depth(limits.max_depth)
        .into_iter()
        .filter_entry(|entry| skip.as_deref() != Some(entry.path()));
    for (seen, entry) in walk.enumerate() {
        if cancel.is_cancelled() {
            return Err(ScanError::Cancelled);
        }
        if seen == limits.max_entries {
            scan.truncated = true;
            break;
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                if error.depth() == 0 {
                    return Err(ScanError::NotAFolder);
                }
                if let Some(path) = error.path() {
                    scan.unreadable.push(relative(root, path));
                }
                continue;
            }
        };
        let kind = entry.file_type();
        if kind.is_symlink() {
            scan.links += 1;
        } else if kind.is_dir() {
            continue;
        } else if !kind.is_file() {
            scan.not_files += 1;
        } else {
            classify(root, entry.path(), limits, &mut scan);
        }
    }
    // walkdir sorts a folder only after reading all of it, which a folder with millions of
    // entries would cost before the limits apply; the results are sorted here instead.
    scan.candidates.sort_by(|a, b| a.relative.cmp(&b.relative));
    scan.unreadable.sort();
    Ok(scan)
}

fn classify(root: &Path, path: &Path, limits: &ScanLimits, scan: &mut Scan) {
    let opened = File::open(path).and_then(|file| {
        let metadata = file.metadata()?;
        Ok((file, metadata))
    });
    let Ok((mut file, metadata)) = opened else {
        scan.unreadable.push(relative(root, path));
        return;
    };
    // The entry was a file when it was listed; what was opened is checked again.
    if !metadata.is_file() {
        scan.not_files += 1;
        return;
    }
    if metadata.len() > limits.max_file_bytes {
        scan.too_large += 1;
        return;
    }
    match detect_format(&mut file) {
        Ok(Some(format)) => scan.candidates.push(Candidate {
            path: path.to_path_buf(),
            relative: relative(root, path),
            len: metadata.len(),
            format,
        }),
        Ok(None) => scan.not_audio += 1,
        Err(_) => scan.unreadable.push(relative(root, path)),
    }
}

fn relative(root: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(root).unwrap_or(path).to_path_buf()
}
