// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use spotless_import::{Scan, ScanError, ScanLimits, scan};
use spotless_ingest::SourceFormat;
use spotless_sidecar::Cancel;

/// The first bytes of a FLAC stream; the scan looks at nothing more.
fn flac() -> Vec<u8> {
    let mut bytes = b"fLaC\x80\x00\x00\x22".to_vec();
    bytes.extend([0u8; 34]);
    bytes
}

fn write(root: &Path, relative: &str, bytes: &[u8]) -> PathBuf {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, bytes).unwrap();
    path
}

fn run(root: &Path) -> Scan {
    scan(root, None, &ScanLimits::default(), &Cancel::new()).unwrap()
}

fn relatives(scan: &Scan) -> Vec<String> {
    scan.candidates
        .iter()
        .map(|candidate| candidate.relative.to_string_lossy().replace('\\', "/"))
        .collect()
}

#[test]
fn audio_is_found_by_its_first_bytes_in_every_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "a/one.flac", &flac());
    write(root, "a/b/renamed.txt", &flac());
    write(root, "b/fake.mp3", b"<html>not audio</html>");
    write(root, "cover.jpg", b"\xFF\xD8\xFF\xE0 jpeg");
    let found = run(root);
    assert_eq!(relatives(&found), ["a/b/renamed.txt", "a/one.flac"]);
    assert!(
        found
            .candidates
            .iter()
            .all(|candidate| candidate.format == SourceFormat::Flac && candidate.len == 42)
    );
    assert_eq!(found.not_audio, 2);
    assert!(found.unreadable.is_empty());
    assert!(!found.truncated);
}

#[test]
fn the_scan_leaves_the_files_as_they_were() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "song.flac", &flac());
    let before: (Vec<u8>, SystemTime) = (
        fs::read(&path).unwrap(),
        fs::metadata(&path).unwrap().modified().unwrap(),
    );
    run(dir.path());
    assert_eq!(fs::read(&path).unwrap(), before.0);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before.1);
}

#[test]
fn large_files_deep_folders_and_huge_trees_are_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut big = flac();
    big.resize(10_000, 0);
    write(root, "big.flac", &big);
    write(root, "1/2/3/4/deep.flac", &flac());
    for n in 0..50 {
        write(root, &format!("many/{n:02}.flac"), &flac());
    }
    let limits = ScanLimits {
        max_depth: 3,
        max_entries: 10_000,
        max_file_bytes: 1_000,
    };
    let found = scan(root, None, &limits, &Cancel::new()).unwrap();
    assert_eq!(found.too_large, 1);
    assert!(
        !relatives(&found)
            .iter()
            .any(|path| path.ends_with("deep.flac"))
    );
    assert_eq!(found.candidates.len(), 50);

    let limits = ScanLimits {
        max_entries: 20,
        ..limits
    };
    let found = scan(root, None, &limits, &Cancel::new()).unwrap();
    assert!(found.truncated);
    assert!(found.candidates.len() < 20);
}

#[test]
fn a_cancelled_scan_stops() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "song.flac", &flac());
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        scan(dir.path(), None, &ScanLimits::default(), &cancel),
        Err(ScanError::Cancelled)
    );
}

#[test]
fn the_library_inside_the_chosen_folder_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "song.flac", &flac());
    let library = dir.path().join("Spotless");
    write(&library.join("tracks"), "pooled.flac", &flac());
    let found = scan(
        dir.path(),
        Some(&library),
        &ScanLimits::default(),
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(found.candidates.len(), 1);
    assert_eq!(found.candidates[0].relative, PathBuf::from("song.flac"));
    for inside in [library.clone(), library.join("tracks")] {
        assert_eq!(
            scan(
                &inside,
                Some(&library),
                &ScanLimits::default(),
                &Cancel::new()
            ),
            Err(ScanError::Excluded)
        );
    }
}

#[test]
fn only_a_folder_can_be_scanned() {
    let dir = tempfile::tempdir().unwrap();
    let file = write(dir.path(), "song.flac", &flac());
    for path in [file, dir.path().join("missing")] {
        assert_eq!(
            scan(&path, None, &ScanLimits::default(), &Cancel::new()),
            Err(ScanError::NotAFolder)
        );
    }
}

#[cfg(windows)]
fn link_folder(link: &Path, target: &Path) {
    let made = std::process::Command::new("cmd")
        .arg("/C")
        .arg("mklink")
        .arg("/J")
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

#[cfg(unix)]
fn link_folder(link: &Path, target: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[test]
fn folder_links_are_not_followed_so_loops_and_outside_folders_stay_out() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("music");
    let outside = dir.path().join("outside");
    write(&root, "in/song.flac", &flac());
    write(&outside, "secret.flac", &flac());
    link_folder(&root.join("in").join("loop"), &root);
    link_folder(&root.join("elsewhere"), &outside);
    let found = run(&root);
    assert_eq!(relatives(&found), ["in/song.flac"]);
    assert_eq!(found.links, 2);
}

#[cfg(windows)]
#[test]
fn a_file_another_program_holds_exclusively_is_reported_unreadable() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "locked.flac", &flac());
    let _held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let found = run(dir.path());
    assert!(found.candidates.is_empty());
    assert_eq!(found.unreadable, [PathBuf::from("locked.flac")]);
}

#[cfg(unix)]
#[test]
fn unreadable_folders_and_named_pipes_are_reported_without_waiting() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "closed/song.flac", &flac());
    write(root, "open/song.flac", &flac());
    fs::set_permissions(root.join("closed"), fs::Permissions::from_mode(0o000)).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(root.join("pipe.flac"))
        .status()
        .unwrap();
    assert!(made.success());
    let found = run(root);
    fs::set_permissions(root.join("closed"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(relatives(&found), ["open/song.flac"]);
    assert_eq!(found.not_files, 1);
    // A process with the right to read everything, as root in a container, sees inside.
    if !found.unreadable.is_empty() {
        assert_eq!(found.unreadable, [PathBuf::from("closed")]);
    }
}

/// The same path in the form Windows takes literally, without dropping a trailing period.
#[cfg(windows)]
fn verbatim(path: &Path) -> PathBuf {
    // `std::path::absolute` would drop the period as well; the test paths are absolute.
    assert!(path.is_absolute());
    let mut literal = std::ffi::OsString::from(r"\\?\");
    literal.push(path);
    PathBuf::from(literal)
}

#[cfg(windows)]
#[test]
fn a_folder_named_with_a_trailing_period_does_not_lead_out_through_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("music");
    let outside = dir.path().join("outside");
    write(&root, "song.flac", &flac());
    write(&outside, "secret.flac", &flac());
    link_folder(&root.join("sub"), &outside);
    // Windows drops a trailing period from a normal path, so "sub." would open "sub".
    let twin = verbatim(&root.join("sub."));
    fs::create_dir(&twin).unwrap();
    fs::write(twin.join("inside.flac"), flac()).unwrap();
    let found = run(&root);
    assert_eq!(relatives(&found), ["song.flac", "sub./inside.flac"]);
    assert_eq!(found.links, 1);
}

#[cfg(windows)]
#[test]
fn trailing_period_twins_of_links_to_the_folder_make_no_loop() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("music");
    write(&root, "song.flac", &flac());
    for name in ["a", "b"] {
        link_folder(&root.join(name), &root);
        fs::create_dir(verbatim(&root.join(format!("{name}.")))).unwrap();
    }
    let found = run(&root);
    assert_eq!(relatives(&found), ["song.flac"]);
    assert!(!found.truncated);
}
