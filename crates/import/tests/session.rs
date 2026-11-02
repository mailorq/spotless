// SPDX-License-Identifier: GPL-3.0-or-later
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use spotless_audio::DecodeCheck;
use spotless_import::{Progress, Scan, ScanLimits, Stop, import, scan};
use spotless_ingest::{Ingest, Limits, Quarantine, Rejection, StorageMode};
use spotless_sidecar::{Cancel, Toolset};
use spotless_storage::Library;

struct Setup {
    _dir: tempfile::TempDir,
    music: PathBuf,
    tools: PathBuf,
    library: Library,
    ingest: Ingest,
}

fn tool_dir() -> Option<PathBuf> {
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

fn setup() -> Option<Setup> {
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
        _dir: dir,
        music,
        tools,
        library,
        ingest,
    })
}

impl Setup {
    /// Writes a tone with `args` (codec, tags) to `relative` below the music folder.
    fn tone(&self, relative: &str, args: &[&str]) -> PathBuf {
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

    fn scan(&self) -> Scan {
        scan(&self.music, &ScanLimits::default(), &Cancel::new()).unwrap()
    }

    fn run(&self, scan: &Scan, cancel: &Cancel) -> spotless_import::ImportReport {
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

    fn quarantine_is_empty(&self) -> bool {
        fs::read_dir(self.library.quarantine_dir().unwrap())
            .unwrap()
            .next()
            .is_none()
    }
}

fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>, SystemTime)> {
    let mut files: Vec<_> = walk(root)
        .into_iter()
        .map(|path| {
            let modified = fs::metadata(&path).unwrap().modified().unwrap();
            (path.clone(), fs::read(&path).unwrap(), modified)
        })
        .collect();
    files.sort();
    files
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}

#[test]
fn a_folder_is_imported_with_its_tags_and_a_report() {
    let Some(setup) = setup() else { return };
    setup.tone(
        "Band/Disc/01 Song.mp3",
        &[
            "-c:a",
            "libmp3lame",
            "-metadata",
            "title=Song",
            "-metadata",
            "artist=One;Two",
            "-metadata",
            "album=Disc",
            "-metadata",
            "date=2004",
            "-metadata",
            "track=1/9",
        ],
    );
    let untagged = setup.tone("loose/Untagged Name.flac", &["-c:a", "flac"]);
    fs::copy(&untagged, setup.music.join("loose/copy.flac")).unwrap();
    let mut cut = fs::read(&untagged).unwrap();
    cut.truncate(cut.len() / 2);
    fs::write(setup.music.join("broken.flac"), cut).unwrap();
    fs::write(setup.music.join("notes.txt"), "not audio").unwrap();
    let before = snapshot(&setup.music);

    let scan = setup.scan();
    assert_eq!(scan.candidates.len(), 4);
    assert_eq!(scan.not_audio, 1);
    let calls = Mutex::new(Vec::<Progress>::new());
    let report = import(
        &scan.candidates,
        &setup.ingest,
        &setup.library,
        StorageMode::Original,
        4,
        &Cancel::new(),
        &|progress| calls.lock().unwrap().push(progress),
    );
    assert_eq!(report.stopped, None);
    assert_eq!(
        (
            report.progress.imported,
            report.progress.duplicates,
            report.progress.refused
        ),
        (2, 1, 1)
    );
    assert_eq!(
        report.refused,
        [(PathBuf::from("broken.flac"), Rejection::Truncated)]
    );
    assert!(report.failed.is_empty());
    assert_eq!(calls.lock().unwrap().last(), Some(&report.progress));

    let tracks = setup.library.tracks(10, 0).unwrap();
    assert_eq!(tracks.len(), 2);
    let song = tracks.iter().find(|track| track.title == "Song").unwrap();
    assert_eq!(song.artists, ["One", "Two"]);
    assert_eq!(song.track_number, Some(1));
    // Both untagged files hold the same audio; whichever is imported first names the track.
    assert!(
        tracks
            .iter()
            .any(|track| track.title == "Untagged Name" || track.title == "copy")
    );

    assert_eq!(snapshot(&setup.music), before);
    assert!(setup.quarantine_is_empty());

    // The same folder again: nothing new, nothing refused anew.
    let again = setup.run(&setup.scan(), &Cancel::new());
    assert_eq!((again.progress.imported, again.progress.duplicates), (0, 3));
    assert_eq!(setup.library.tracks(10, 0).unwrap().len(), 2);
}

#[test]
fn a_cancelled_import_stops_and_leaves_nothing_behind() {
    let Some(setup) = setup() else { return };
    for n in 0..12 {
        setup.tone(&format!("{n:02}.flac"), &["-c:a", "flac"]);
    }
    let scan = setup.scan();
    let cancel = Cancel::new();
    let report = import(
        &scan.candidates,
        &setup.ingest,
        &setup.library,
        StorageMode::Original,
        2,
        &cancel,
        &|progress| {
            if progress.done >= 2 {
                cancel.cancel();
            }
        },
    );
    assert_eq!(report.stopped, Some(Stop::Cancelled));
    assert!(report.progress.done < 12, "{:?}", report.progress);
    assert!(setup.quarantine_is_empty());
}

#[test]
fn files_with_broken_tags_are_imported_under_their_file_names() {
    let Some(setup) = setup() else { return };
    let source = setup.tone(
        "source.mp3",
        &[
            "-c:a",
            "libmp3lame",
            "-metadata",
            "title=Original",
            "-metadata",
            "artist=Someone",
        ],
    );
    let bytes = fs::read(&source).unwrap();
    fs::remove_file(&source).unwrap();
    assert_eq!(&bytes[..3], b"ID3");
    let tag_len = 10
        + bytes[6..10]
            .iter()
            .fold(0usize, |size, byte| (size << 7) | usize::from(*byte));
    // Each copy gets its tag body overwritten with a different garbage pattern, and some
    // claim frame sizes far beyond the tag.
    for n in 0..40u8 {
        let mut broken = bytes.clone();
        for (index, byte) in broken[10..tag_len].iter_mut().enumerate() {
            *byte = (index as u8).wrapping_mul(n).wrapping_add(n) | 0x01;
        }
        if n % 2 == 0 {
            broken[10..14].copy_from_slice(b"TIT2");
            broken[14..18].copy_from_slice(&[0x7F, 0x7F, 0x7F, 0x7F]);
        }
        fs::write(setup.music.join(format!("broken {n:02}.mp3")), broken).unwrap();
    }
    let report = setup.run(&setup.scan(), &Cancel::new());
    assert_eq!(report.stopped, None);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    let imported = report.progress.imported + report.progress.duplicates;
    assert_eq!(imported + report.progress.refused, 40, "{:?}", report);
    for track in setup.library.tracks(100, 0).unwrap() {
        assert!(track.title.starts_with("broken ") || track.title == "Original");
    }
}
