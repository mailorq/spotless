// SPDX-License-Identifier: GPL-3.0-or-later
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use spotless_sidecar::{Cancel, RunError, RunLimits, Tool, ToolKind, run};

const CHILD: &str = env!("CARGO_BIN_EXE_spotless-test-child");

const LIMITS: RunLimits = RunLimits {
    timeout: Duration::from_secs(20),
    max_stdout: 1 << 20,
    max_stderr: 64 << 10,
};

fn child() -> Tool {
    Tool::open(ToolKind::Ffprobe, Path::new(CHILD), None).unwrap()
}

fn run_child(args: &[&str], limits: &RunLimits) -> Result<spotless_sidecar::Output, RunError> {
    let dir = tempfile::tempdir().unwrap();
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    run(&child(), &args, dir.path(), limits, &Cancel::new())
}

fn lines(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn arguments_reach_the_process_verbatim() {
    let tricky = [
        "plain",
        "with space",
        "quote\"inside",
        "back\\slash\\",
        "& | > < ^",
        "%PATH% $HOME `id`",
        "--",
        "-i",
        "юникод",
    ];
    let mut args = vec!["echo"];
    args.extend(tricky);
    let output = run_child(&args, &LIMITS).unwrap();
    assert!(output.status.success());
    assert_eq!(lines(&output.stdout), tricky);
}

#[test]
fn the_environment_is_emptied() {
    let dir = tempfile::tempdir().unwrap();
    let output = run(
        &child(),
        &[OsStr::new("env")],
        dir.path(),
        &LIMITS,
        &Cancel::new(),
    )
    .unwrap();
    let mut names: Vec<String> = lines(&output.stdout)
        .iter()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name.to_uppercase()))
        .collect();
    names.sort();
    let expected: &[&str] = if cfg!(windows) {
        &["SYSTEMROOT", "TEMP", "TMP"]
    } else {
        &["TMPDIR"]
    };
    assert_eq!(names, expected);
    let temp = lines(&output.stdout)
        .into_iter()
        .find_map(|line| {
            line.split_once('=')
                .filter(|(name, _)| name.eq_ignore_ascii_case("TMP") || *name == "TMPDIR")
                .map(|(_, value)| PathBuf::from(value))
        })
        .unwrap();
    assert_eq!(temp, dir.path());
}

#[test]
fn the_process_runs_in_the_directory_of_its_binary() {
    let dir = tempfile::tempdir().unwrap();
    let output = run(
        &child(),
        &[OsStr::new("cwd")],
        dir.path(),
        &LIMITS,
        &Cancel::new(),
    )
    .unwrap();
    let reported = PathBuf::from(lines(&output.stdout)[0].clone());
    assert_eq!(
        fs::canonicalize(reported).unwrap(),
        fs::canonicalize(Path::new(CHILD).parent().unwrap()).unwrap()
    );
}

#[test]
fn a_temporary_directory_beyond_max_path_does_not_stop_the_process() {
    let dir = tempfile::tempdir().unwrap();
    let mut deep = dir.path().to_path_buf();
    while deep.as_os_str().len() < 300 {
        deep.push("a-rather-long-directory-name");
    }
    fs::create_dir_all(&deep).unwrap();
    let output = run(
        &child(),
        &[OsStr::new("echo"), OsStr::new("deep")],
        &deep,
        &LIMITS,
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(lines(&output.stdout), ["deep"]);
}

#[test]
fn the_exit_code_is_reported() {
    let output = run_child(&["exit", "3"], &LIMITS).unwrap();
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn a_process_that_runs_too_long_is_killed() {
    let limits = RunLimits {
        timeout: Duration::from_millis(300),
        ..LIMITS
    };
    let started = Instant::now();
    let result = run_child(&["sleep", "60000"], &limits);
    assert!(matches!(result, Err(RunError::TimedOut)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_process_left_behind_with_the_output_open_does_not_hold_the_run() {
    let started = Instant::now();
    let result = run_child(&["orphan", "20000"], &LIMITS);
    assert!(matches!(result, Err(RunError::TimedOut)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn cancellation_stops_the_process() {
    let dir = tempfile::tempdir().unwrap();
    let cancel = Cancel::new();
    let canceller = {
        let cancel = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            cancel.cancel();
        })
    };
    let started = Instant::now();
    let result = run(
        &child(),
        &[OsStr::new("sleep"), OsStr::new("60000")],
        dir.path(),
        &LIMITS,
        &cancel,
    );
    canceller.join().unwrap();
    assert!(matches!(result, Err(RunError::Cancelled)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn endless_output_is_cut_off_on_either_stream() {
    for mode in ["flood", "flood-stderr"] {
        let started = Instant::now();
        let result = run_child(&[mode], &LIMITS);
        assert!(
            matches!(result, Err(RunError::OutputTooLarge)),
            "{mode}: {result:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(10), "{mode}");
    }
}

#[test]
fn output_within_the_limit_is_kept_whole() {
    let words: Vec<String> = (0..2000).map(|index| format!("line-{index}")).collect();
    let mut args = vec!["echo"];
    args.extend(words.iter().map(String::as_str));
    let output = run_child(&args, &LIMITS).unwrap();
    assert_eq!(lines(&output.stdout), words);
}

fn copy_child(dir: &Path, kind: ToolKind) -> PathBuf {
    let path = dir.join(kind.file_name());
    fs::copy(CHILD, &path).unwrap();
    path
}

#[cfg(windows)]
#[test]
fn a_held_binary_still_runs() {
    let dir = tempfile::tempdir().unwrap();
    let path = copy_child(dir.path(), ToolKind::Ffmpeg);
    let tool = Tool::open(ToolKind::Ffmpeg, &path, None).unwrap();
    let work = tempfile::tempdir().unwrap();
    let output = run(
        &tool,
        &[OsStr::new("echo"), OsStr::new("held")],
        work.path(),
        &LIMITS,
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(lines(&output.stdout), ["held"]);
}

#[cfg(windows)]
#[test]
fn a_directory_link_turned_elsewhere_after_the_check_does_not_change_the_binary() {
    let dir = tempfile::tempdir().unwrap();
    let checked = dir.path().join("checked");
    let other = dir.path().join("other");
    fs::create_dir_all(&checked).unwrap();
    fs::create_dir_all(&other).unwrap();
    copy_child(&checked, ToolKind::Ffmpeg);
    fs::write(other.join(ToolKind::Ffmpeg.file_name()), b"not a program").unwrap();
    let link = dir.path().join("link");
    let junction = |target: &Path| {
        let made = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(&link)
            .arg(target)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    };
    junction(&checked);
    let tool = Tool::open(
        ToolKind::Ffmpeg,
        &link.join(ToolKind::Ffmpeg.file_name()),
        None,
    )
    .unwrap();

    // Removing a junction leaves its target alone; the directory of the held file itself
    // cannot be moved aside.
    fs::remove_dir(&link).unwrap();
    junction(&other);
    assert!(fs::rename(&checked, dir.path().join("moved")).is_err());
    let work = tempfile::tempdir().unwrap();
    let output = run(
        &tool,
        &[OsStr::new("echo"), OsStr::new("checked")],
        work.path(),
        &LIMITS,
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(lines(&output.stdout), ["checked"]);
}

#[cfg(unix)]
#[test]
fn a_binary_rewritten_in_place_with_its_old_time_is_not_started() {
    use std::io::{Seek, SeekFrom, Write};

    let dir = tempfile::tempdir().unwrap();
    let path = copy_child(dir.path(), ToolKind::Ffmpeg);
    let tool = Tool::open(ToolKind::Ffmpeg, &path, None).unwrap();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    // Status change times can be coarse; a pause keeps the rewrite in a later tick.
    thread::sleep(Duration::from_millis(50));
    let mut file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    let len = file.metadata().unwrap().len();
    file.seek(SeekFrom::Start(len - 1)).unwrap();
    file.write_all(&[0]).unwrap();
    file.set_modified(modified).unwrap();
    drop(file);
    assert_eq!(fs::metadata(&path).unwrap().len(), len);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);

    let work = tempfile::tempdir().unwrap();
    let result = run(
        &tool,
        &[OsStr::new("echo")],
        work.path(),
        &LIMITS,
        &Cancel::new(),
    );
    assert!(
        matches!(
            result,
            Err(RunError::Tool(spotless_sidecar::ToolError::Changed(
                ToolKind::Ffmpeg
            )))
        ),
        "{result:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_binary_replaced_after_the_check_is_not_started() {
    let dir = tempfile::tempdir().unwrap();
    let path = copy_child(dir.path(), ToolKind::Ffmpeg);
    let tool = Tool::open(ToolKind::Ffmpeg, &path, None).unwrap();
    let other = dir.path().join("other");
    fs::copy(CHILD, &other).unwrap();
    fs::rename(&other, &path).unwrap();
    let work = tempfile::tempdir().unwrap();
    let result = run(
        &tool,
        &[OsStr::new("echo")],
        work.path(),
        &LIMITS,
        &Cancel::new(),
    );
    assert!(
        matches!(
            result,
            Err(RunError::Tool(spotless_sidecar::ToolError::Changed(
                ToolKind::Ffmpeg
            )))
        ),
        "{result:?}"
    );
}
