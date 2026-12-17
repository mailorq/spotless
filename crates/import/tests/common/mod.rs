// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(dead_code)]
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use spotless_audio::DecodeCheck;
use spotless_import::{Scan, ScanLimits, import, scan};
use spotless_ingest::{Ingest, Limits, Quarantine, StorageMode};
use spotless_sidecar::{Cancel, Toolset};
use spotless_storage::Library;

pub struct Setup {
    pub dir: tempfile::TempDir,
    pub music: PathBuf,
    pub tools: PathBuf,
    pub library: Library,
    pub ingest: Ingest,
}

pub fn tool_dir() -> Option<PathBuf> {
    let names = ["ffmpeg", "ffprobe"].map(|name| format!("{name}{}", env::consts::EXE_SUFFIX));
    let found = env::var_os("PATH").and_then(|path| {
        env::split_paths(&path).find(|dir| names.iter().all(|name| dir.join(name).is_file()))
    });
    if found.is_none() {
        assert_ne!(
            env::var("SPOTLESS_REQUIRE_FFMPEG").as_deref(),
            Ok("1"),
            "ffmpeg and ffprobe are required but not on PATH"
        );
        eprintln!("skipped: ffmpeg and ffprobe are not installed");
    }
    found
}

pub fn setup() -> Option<Setup> {
    let tools = tool_dir()?;
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    fs::create_dir(&music).unwrap();
    let library = Library::create(dir.path().join("library")).unwrap();
    let ingest = Ingest::new(
        Toolset::unpinned(&tools).unwrap(),
        Quarantine::open(library.quarantine_dir().unwrap()).unwrap(),
        Arc::new(DecodeCheck),
        Limits::default(),
        4,
    );
    Some(Setup {
        dir,
        music,
        tools,
        library,
        ingest,
    })
}

impl Setup {
    /// Writes a tone with `args` (codec, tags) to `relative` below the music folder.
    pub fn tone(&self, relative: &str, args: &[&str]) -> PathBuf {
        let path = self.music.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let ffmpeg = self
            .tools
            .join(format!("ffmpeg{}", env::consts::EXE_SUFFIX));
        let status = Command::new(ffmpeg)
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=duration=3",
                "-ac",
                "2",
            ])
            .args(args)
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success(), "{relative}");
        path
    }

    pub fn scan(&self) -> Scan {
        scan(&self.music, None, &ScanLimits::default(), &Cancel::new()).unwrap()
    }

    pub fn run(&self, scan: &Scan, cancel: &Cancel) -> spotless_import::ImportReport {
        import(
            &scan.candidates,
            &self.ingest,
            &self.library,
            StorageMode::Original,
            4,
            cancel,
            &|_| {},
        )
    }

    pub fn quarantine_is_empty(&self) -> bool {
        fs::read_dir(self.library.quarantine_dir().unwrap())
            .unwrap()
            .next()
            .is_none()
    }
}
