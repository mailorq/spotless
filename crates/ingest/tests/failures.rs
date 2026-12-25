// SPDX-License-Identifier: GPL-3.0-or-later
//! Cancellation, timeouts and bad sources: each ends with an error, no process left running
//! and nothing left in the quarantine.
mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use common::{Setup, setup, setup_full, setup_with};
use spotless_audio::DecodeCheck;
use spotless_core::{AudioCheck, AudioCheckError, AudioContainer, DecodedAudio};
use spotless_ingest::{IngestError, Limits, Rejection, StorageMode};
use spotless_sidecar::Cancel;

/// The player's decoder, with the user cancelling the import while it runs.
struct CancelWhileDecoding(Cancel);

impl AudioCheck for CancelWhileDecoding {
    fn check(
        &self,
        path: &Path,
        container: AudioContainer,
    ) -> Result<DecodedAudio, AudioCheckError> {
        self.0.cancel();
        DecodeCheck.check(path, container)
    }
}

/// A decoder that finds the drive of the work directory gone.
struct LoseWorkDirectory;

impl AudioCheck for LoseWorkDirectory {
    fn check(&self, path: &Path, _: AudioContainer) -> Result<DecodedAudio, AudioCheckError> {
        fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
        Err(AudioCheckError::Missing)
    }
}

fn assert_clean(setup: &Setup) {
    // On Windows a work directory cannot be removed while a process still holds a file in it,
    // so an empty quarantine also shows that ffmpeg has exited.
    assert!(setup.leftovers().is_empty(), "{:?}", setup.leftovers());
}

#[test]
fn an_import_cancelled_before_it_starts_does_nothing() {
    let Some(setup) = setup() else { return };
    let source = setup.tone("tone.flac", 3, &["-c:a", "flac"]);
    let cancel = Cancel::new();
    cancel.cancel();
    let result = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Original, &cancel);
    assert!(matches!(result, Err(IngestError::Cancelled)), "{result:?}");
    assert_clean(&setup);
}

#[test]
fn cancelling_a_conversion_stops_ffmpeg_and_cleans_up() {
    let Some(setup) = setup() else { return };
    let source = setup.tone("long.flac", 600, &["-c:a", "flac"]);
    let cancel = Cancel::new();
    let canceller = {
        let cancel = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(500));
            cancel.cancel();
        })
    };
    let started = Instant::now();
    let result = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Mp3, &cancel);
    canceller.join().unwrap();
    assert!(matches!(result, Err(IngestError::Cancelled)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_clean(&setup);
}

#[test]
fn a_cancellation_during_the_last_checks_is_not_ignored() {
    let cancel = Cancel::new();
    let Some(setup) = setup_full(
        Limits::default(),
        0,
        Arc::new(CancelWhileDecoding(cancel.clone())),
    ) else {
        return;
    };
    let source = setup.tone("tone.mp3", 3, &["-c:a", "libmp3lame"]);
    let result = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Original, &cancel);
    assert!(matches!(result, Err(IngestError::Cancelled)), "{result:?}");
    assert_clean(&setup);
}

#[test]
fn a_work_directory_that_went_away_is_not_blamed_on_the_file() {
    let Some(setup) = setup_full(Limits::default(), 0, Arc::new(LoseWorkDirectory)) else {
        return;
    };
    let source = setup.tone("tone.mp3", 3, &["-c:a", "libmp3lame"]);
    let result = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Original, &Cancel::new());
    assert!(matches!(result, Err(IngestError::Io { .. })), "{result:?}");
}

#[test]
fn a_probe_that_runs_out_of_time_refuses_the_file() {
    let Some(setup) = setup_with(Limits {
        probe_timeout: Duration::ZERO,
        ..Limits::default()
    }) else {
        return;
    };
    let source = setup.tone("tone.flac", 3, &["-c:a", "flac"]);
    let result = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Original, &Cancel::new());
    assert!(
        matches!(result, Err(IngestError::Rejected(Rejection::TimedOut))),
        "{result:?}"
    );
    assert_clean(&setup);
}

#[test]
fn a_conversion_that_runs_out_of_time_refuses_the_file() {
    let Some(setup) = setup_with(Limits {
        min_process_timeout: Duration::ZERO,
        min_speed: u32::MAX,
        ..Limits::default()
    }) else {
        return;
    };
    let source = setup.tone("tone.flac", 3, &["-c:a", "flac"]);
    let result = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Mp3, &Cancel::new());
    assert!(
        matches!(result, Err(IngestError::Rejected(Rejection::TimedOut))),
        "{result:?}"
    );
    assert_clean(&setup);
}

#[cfg(unix)]
#[test]
fn a_named_pipe_is_refused_without_waiting_for_a_writer() {
    let Some(setup) = setup() else { return };
    let fifo = setup.path("song.mp3");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(made.success());
    let (done, finished) = std::sync::mpsc::channel();
    let setup = Arc::new(setup);
    let worker = {
        let (setup, fifo) = (Arc::clone(&setup), fifo.clone());
        thread::spawn(move || {
            let result =
                setup
                    .ingest
                    .ingest_file(&fifo, None, StorageMode::Original, &Cancel::new());
            let _ = done.send(matches!(
                result,
                Err(IngestError::Rejected(Rejection::Unreadable))
            ));
        })
    };
    let refused = finished.recv_timeout(Duration::from_secs(10));
    if refused.is_err() {
        // Unblock the open so the test process can end.
        let _ = std::fs::OpenOptions::new().write(true).open(&fifo);
    }
    worker.join().unwrap();
    assert_eq!(refused, Ok(true));
    assert_clean(&setup);
}

#[test]
fn a_missing_source_or_a_directory_is_an_error() {
    let Some(setup) = setup() else { return };
    for source in [setup.path("absent.flac"), setup.path("quarantine")] {
        let result = setup
            .ingest
            .ingest_file(&source, None, StorageMode::Original, &Cancel::new());
        assert!(result.is_err(), "{source:?}");
        assert_clean(&setup);
    }
}

#[cfg(windows)]
#[test]
fn a_file_another_program_is_writing_is_refused() {
    let Some(setup) = setup() else { return };
    let source = setup.path("song.flac");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=duration=3",
        source.to_str().unwrap(),
    ]);
    let writer = std::fs::OpenOptions::new()
        .append(true)
        .open(&source)
        .unwrap();
    let refused = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Original, &Cancel::new());
    assert!(
        matches!(refused, Err(IngestError::Rejected(Rejection::StillWriting))),
        "{refused:?}"
    );
    drop(writer);
    setup
        .ingest
        .ingest_file(&source, None, StorageMode::Original, &Cancel::new())
        .unwrap();
}
