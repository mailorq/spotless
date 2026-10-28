// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared setup for the ingest tests. ffmpeg and ffprobe are taken from `PATH`; without them
//! the tests are skipped, unless `SPOTLESS_REQUIRE_FFMPEG` is `1`, as on CI.
#![allow(dead_code)]

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use spotless_audio::DecodeCheck;
use spotless_core::AudioCheck;
use spotless_ingest::{Ingest, Limits, Quarantine};
use spotless_sidecar::Toolset;
use tempfile::TempDir;

pub struct Setup {
    pub dir: TempDir,
    pub tools: PathBuf,
    pub quarantine: PathBuf,
    pub ingest: Ingest,
}

impl Setup {
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Runs ffmpeg with `args` after the common options; a failure fails the test.
    pub fn ffmpeg(&self, args: &[&str]) {
        let output = Command::new(
            self.tools
                .join(format!("ffmpeg{}", env::consts::EXE_SUFFIX)),
        )
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"])
        .args(args)
        .output()
        .unwrap();
        assert!(
            output.status.success(),
            "ffmpeg {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// A stereo 44.1 kHz sine of `seconds` seconds encoded with `codec_args`.
    pub fn tone(&self, name: &str, seconds: u32, codec_args: &[&str]) -> PathBuf {
        // The sine source reads a duration of zero as endless.
        assert!(seconds > 0, "a tone needs a length");
        let path = self.path(name);
        let source = format!("sine=frequency=440:sample_rate=44100:duration={seconds}");
        let mut args = vec!["-f", "lavfi", "-i", &source, "-ac", "2"];
        args.extend(codec_args);
        args.push(path.to_str().unwrap());
        self.ffmpeg(&args);
        path
    }

    /// One value ffprobe reports for `path`, such as `stream=bits_per_raw_sample`.
    pub fn probe_entry(&self, path: &Path, entry: &str) -> String {
        let ffprobe = self
            .tools
            .join(format!("ffprobe{}", env::consts::EXE_SUFFIX));
        let output = Command::new(ffprobe)
            .args(["-v", "error", "-show_entries", entry])
            .args(["-of", "default=noprint_wrappers=1:nokey=1"])
            .arg(path)
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// Work directories left in the quarantine.
    pub fn leftovers(&self) -> Vec<PathBuf> {
        std::fs::read_dir(&self.quarantine)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect()
    }
}

pub fn tool_dir() -> Option<PathBuf> {
    let names = [
        format!("ffmpeg{}", env::consts::EXE_SUFFIX),
        format!("ffprobe{}", env::consts::EXE_SUFFIX),
    ];
    let found = env::var_os("PATH").and_then(|path| {
        env::split_paths(&path).find(|dir| names.iter().all(|name| dir.join(name).is_file()))
    });
    if found.is_none() {
        assert!(
            env::var("SPOTLESS_REQUIRE_FFMPEG").as_deref() != Ok("1"),
            "ffmpeg and ffprobe are required but not on PATH"
        );
        eprintln!("skipped: ffmpeg and ffprobe are not installed");
    }
    found
}

pub fn setup_with(limits: Limits) -> Option<Setup> {
    setup_at(limits, 0)
}

/// Like `setup_with`, with the quarantine nested until its path is at least `depth` long.
pub fn setup_at(limits: Limits, depth: usize) -> Option<Setup> {
    setup_full(limits, depth, Arc::new(DecodeCheck))
}

/// Like `setup_at`, with `check` in place of the player's decoder.
pub fn setup_full(limits: Limits, depth: usize, check: Arc<dyn AudioCheck>) -> Option<Setup> {
    let tools = tool_dir()?;
    let dir = tempfile::tempdir().unwrap();
    let mut parent = dir.path().to_path_buf();
    while parent.as_os_str().len() < depth {
        parent.push("a-rather-long-directory-name");
    }
    let quarantine = parent.join("quarantine");
    std::fs::create_dir_all(&quarantine).unwrap();
    let ingest = Ingest::new(
        Toolset::unpinned(&tools).unwrap(),
        Quarantine::open(quarantine.clone()).unwrap(),
        check,
        limits,
        2,
    );
    Some(Setup {
        dir,
        tools,
        quarantine,
        ingest,
    })
}

pub fn setup() -> Option<Setup> {
    setup_with(Limits::default())
}

pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}
