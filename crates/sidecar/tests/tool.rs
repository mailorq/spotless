// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs;
use std::path::{Path, PathBuf};

use spotless_sidecar::{Pin, Tool, ToolError, ToolKind, Toolset};

const CHILD: &str = env!("CARGO_BIN_EXE_spotless-test-child");

fn copy_child(dir: &Path, kind: ToolKind) -> PathBuf {
    let path = dir.join(kind.file_name());
    fs::copy(CHILD, &path).unwrap();
    path
}

fn blake3_of(path: &Path) -> String {
    blake3::hash(&fs::read(path).unwrap()).to_hex().to_string()
}

#[test]
fn a_pinned_binary_must_match_its_hash() {
    let dir = tempfile::tempdir().unwrap();
    let path = copy_child(dir.path(), ToolKind::Ffmpeg);
    let good = blake3_of(&path);
    assert!(Tool::open(ToolKind::Ffmpeg, &path, Some(&good)).is_ok());
    let wrong = "0".repeat(64);
    assert!(matches!(
        Tool::open(ToolKind::Ffmpeg, &path, Some(&wrong)),
        Err(ToolError::HashMismatch(ToolKind::Ffmpeg))
    ));
}

#[test]
fn a_toolset_needs_a_pin_and_a_regular_file_for_each_tool() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        Toolset::pinned(dir.path(), &[], "test-target"),
        Err(ToolError::NotPinned(ToolKind::Ffmpeg))
    ));
    let ffmpeg = copy_child(dir.path(), ToolKind::Ffmpeg);
    let pins = [
        Pin {
            target: "test-target",
            kind: ToolKind::Ffmpeg,
            blake3: Box::leak(blake3_of(&ffmpeg).into_boxed_str()),
        },
        Pin {
            target: "test-target",
            kind: ToolKind::Ffprobe,
            blake3: Box::leak(blake3_of(&ffmpeg).into_boxed_str()),
        },
    ];
    assert!(matches!(
        Toolset::pinned(dir.path(), &pins, "test-target"),
        Err(ToolError::Missing(ToolKind::Ffprobe))
    ));
    assert!(matches!(
        Toolset::pinned(dir.path(), &pins, "other-target"),
        Err(ToolError::NotPinned(ToolKind::Ffmpeg))
    ));
    fs::create_dir(dir.path().join(ToolKind::Ffprobe.file_name())).unwrap();
    assert!(matches!(
        Toolset::pinned(dir.path(), &pins, "test-target"),
        Err(ToolError::NotAFile(_))
    ));
    fs::remove_dir(dir.path().join(ToolKind::Ffprobe.file_name())).unwrap();
    copy_child(dir.path(), ToolKind::Ffprobe);
    let toolset = Toolset::pinned(dir.path(), &pins, "test-target").unwrap();
    assert_eq!(toolset.ffprobe.kind(), ToolKind::Ffprobe);
}

#[cfg(windows)]
#[test]
fn a_checked_binary_cannot_be_changed_while_it_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let path = copy_child(dir.path(), ToolKind::Ffmpeg);
    let tool = Tool::open(ToolKind::Ffmpeg, &path, Some(&blake3_of(&path))).unwrap();
    assert!(fs::write(&path, b"replaced").is_err());
    assert!(fs::remove_file(&path).is_err());
    assert!(fs::rename(&path, dir.path().join("moved.exe")).is_err());
    drop(tool);
    fs::remove_file(&path).unwrap();
}
