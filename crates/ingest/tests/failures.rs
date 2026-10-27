// SPDX-License-Identifier: GPL-3.0-or-later
//! Cancellation, timeouts and bad sources: each ends with an error, no process left running
//! and nothing left in the quarantine.
mod common;

use std::thread;
use std::time::{Duration, Instant};

use common::{Setup, setup, setup_with};
use spotless_ingest::{IngestError, Limits, Rejection, StorageMode};
use spotless_sidecar::Cancel;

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
