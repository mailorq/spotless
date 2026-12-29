// SPDX-License-Identifier: GPL-3.0-or-later
#[cfg(windows)]
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(windows)]
use spotless_sidecar::build_for;
use spotless_sidecar::{
    Build, Cancel, InstallError, PinnedFile, RunError, RunLimits, Tool, ToolError, ToolKind,
    Toolset, install, run,
};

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

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

fn pinned(name: String, content: &[u8]) -> PinnedFile {
    let name = leak(name);
    PinnedFile {
        archived: leak(format!("build/{name}")),
        name,
        bytes: content.len() as u64,
        blake3: leak(blake3::hash(content).to_hex().to_string()),
    }
}

/// The child program as both tools and one library.
fn contents() -> Vec<(String, Vec<u8>)> {
    let child = fs::read(CHILD).unwrap();
    vec![
        (ToolKind::Ffmpeg.file_name(), child.clone()),
        (ToolKind::Ffprobe.file_name(), child),
        ("helper.dll".to_owned(), b"library".to_vec()),
    ]
}

/// An archive of `entries` under `build/`, plus a file no build asks for.
fn archive(path: &Path, entries: &[(String, Vec<u8>)]) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    let extra = ("../extra.txt".to_owned(), b"not asked for".to_vec());
    for (name, content) in entries.iter().chain([&extra]) {
        zip.start_file(format!("build/{name}"), options).unwrap();
        zip.write_all(content).unwrap();
    }
    zip.finish().unwrap();
}

fn build_of(archive: &Path, entries: &[(String, Vec<u8>)]) -> Build {
    let bytes = fs::read(archive).unwrap();
    let files: Vec<PinnedFile> = entries
        .iter()
        .map(|(name, content)| pinned(name.clone(), content))
        .collect();
    Build {
        target: "test-target",
        source: "",
        license: "",
        url: "",
        archive_bytes: bytes.len() as u64,
        archive_blake3: leak(blake3::hash(&bytes).to_hex().to_string()),
        files: files.leak(),
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn an_installation_holds_the_pinned_files_and_nothing_else() {
    let root = tempfile::tempdir().unwrap();
    let (zip, dir) = (root.path().join("a.zip"), root.path().join("tools"));
    archive(&zip, &contents());
    let build = build_of(&zip, &contents());
    assert!(matches!(
        Toolset::installed(&dir, &build),
        Err(ToolError::Missing(ToolKind::Ffmpeg))
    ));

    install(&zip, &build, &dir, &Cancel::new()).unwrap();
    let mut expected: Vec<String> = contents().into_iter().map(|(name, _)| name).collect();
    expected.sort();
    assert_eq!(names(&dir), expected);
    assert_eq!(names(root.path()), ["a.zip", "tools"]);
    Toolset::installed(&dir, &build).unwrap();

    // Installing again replaces what was added or damaged since.
    fs::write(dir.join("version.dll"), b"planted").unwrap();
    fs::write(dir.join("helper.dll"), b"changed").unwrap();
    install(&zip, &build, &dir, &Cancel::new()).unwrap();
    Toolset::installed(&dir, &build).unwrap();
}

#[test]
fn a_folder_with_another_or_an_altered_file_is_not_used() {
    let root = tempfile::tempdir().unwrap();
    let (zip, dir) = (root.path().join("a.zip"), root.path().join("tools"));
    archive(&zip, &contents());
    let build = build_of(&zip, &contents());
    install(&zip, &build, &dir, &Cancel::new()).unwrap();

    fs::write(dir.join("version.dll"), b"planted").unwrap();
    assert!(matches!(
        Toolset::installed(&dir, &build),
        Err(ToolError::Foreign(_))
    ));
    fs::remove_file(dir.join("version.dll")).unwrap();

    fs::write(dir.join("helper.dll"), b"changed").unwrap();
    assert!(matches!(
        Toolset::installed(&dir, &build),
        Err(ToolError::Mismatch(_))
    ));
    fs::remove_file(dir.join("helper.dll")).unwrap();
    assert!(matches!(
        Toolset::installed(&dir, &build),
        Err(ToolError::Mismatch(_))
    ));
}

#[test]
fn a_folder_looks_installed_by_the_names_and_sizes_of_its_files() {
    let root = tempfile::tempdir().unwrap();
    let (zip, dir) = (root.path().join("a.zip"), root.path().join("tools"));
    archive(&zip, &contents());
    let build = build_of(&zip, &contents());
    assert!(!Toolset::looks_installed(&dir, &build));
    install(&zip, &build, &dir, &Cancel::new()).unwrap();
    assert!(Toolset::looks_installed(&dir, &build));

    fs::write(dir.join("version.dll"), b"planted").unwrap();
    assert!(!Toolset::looks_installed(&dir, &build));
    fs::remove_file(dir.join("version.dll")).unwrap();

    // Another content of the same length takes the check of the content to be noticed.
    let helper = fs::read(dir.join("helper.dll")).unwrap();
    fs::write(dir.join("helper.dll"), vec![b'x'; helper.len()]).unwrap();
    assert!(Toolset::looks_installed(&dir, &build));
    assert!(Toolset::installed(&dir, &build).is_err());
    fs::write(dir.join("helper.dll"), vec![b'x'; helper.len() + 1]).unwrap();
    assert!(!Toolset::looks_installed(&dir, &build));
    fs::remove_file(dir.join("helper.dll")).unwrap();
    assert!(!Toolset::looks_installed(&dir, &build));
}

#[test]
fn a_file_added_after_the_check_stops_the_next_start() {
    let root = tempfile::tempdir().unwrap();
    let (zip, dir) = (root.path().join("a.zip"), root.path().join("tools"));
    archive(&zip, &contents());
    let build = build_of(&zip, &contents());
    install(&zip, &build, &dir, &Cancel::new()).unwrap();
    let toolset = Toolset::installed(&dir, &build).unwrap();
    fs::write(dir.join("version.dll"), b"planted").unwrap();
    let started = run(
        &toolset.ffprobe,
        &[],
        root.path(),
        &RunLimits {
            timeout: Duration::from_secs(5),
            max_stdout: 1024,
            max_stderr: 1024,
        },
        &Cancel::new(),
    );
    assert!(
        matches!(started, Err(RunError::Tool(ToolError::Foreign(_)))),
        "{started:?}"
    );
}

#[test]
fn a_wrong_or_cancelled_installation_leaves_the_folder_as_it_was() {
    let root = tempfile::tempdir().unwrap();
    let (zip, dir) = (root.path().join("a.zip"), root.path().join("tools"));
    archive(&zip, &contents());
    let good = build_of(&zip, &contents());
    install(&zip, &good, &dir, &Cancel::new()).unwrap();
    let before = names(&dir);

    let cancelled = Cancel::new();
    cancelled.cancel();
    assert!(matches!(
        install(&zip, &good, &dir, &cancelled),
        Err(InstallError::Cancelled)
    ));
    let other_archive = Build {
        archive_blake3: leak("0".repeat(64)),
        ..good
    };
    // The archive is the pinned one, but a file in it is not, or is not there.
    let mut altered = contents();
    altered[2].1 = b"another".to_vec();
    let other_file = build_of(&zip, &altered);
    let mut more = contents();
    more.push(("missing.dll".to_owned(), Vec::new()));
    let missing_file = build_of(&zip, &more);
    for build in [other_archive, other_file, missing_file] {
        assert!(matches!(
            install(&zip, &build, &dir, &Cancel::new()),
            Err(InstallError::WrongArchive)
        ));
    }
    assert_eq!(names(&dir), before);
    assert_eq!(names(root.path()), ["a.zip", "tools"]);
    Toolset::installed(&dir, &good).unwrap();
}

/// Run with SPOTLESS_FFMPEG_ARCHIVE naming the downloaded archive of the Windows build.
#[cfg(windows)]
#[test]
#[ignore = "needs the archive of the pinned build"]
fn the_pinned_windows_build_installs_and_starts() {
    let archive = std::env::var_os("SPOTLESS_FFMPEG_ARCHIVE").expect("the archive");
    let build = build_for("x86_64-pc-windows-msvc").unwrap();
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("tools");
    install(Path::new(&archive), build, &dir, &Cancel::new()).unwrap();
    let toolset = Toolset::installed(&dir, build).unwrap();
    for tool in [&toolset.ffmpeg, &toolset.ffprobe] {
        let output = run(
            tool,
            &[OsStr::new("-version")],
            root.path(),
            &RunLimits {
                timeout: Duration::from_secs(30),
                max_stdout: 1 << 16,
                max_stderr: 1 << 16,
            },
            &Cancel::new(),
        )
        .unwrap();
        assert!(output.status.success(), "{output:?}");
    }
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
