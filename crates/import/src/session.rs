// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use spotless_core::{NewAlbum, NewTrack, TextKind, storable_text};
use spotless_ingest::{Ingest, IngestError, Ingested, Rejection, StorageMode};
use spotless_sidecar::Cancel;
use spotless_storage::Library;

use crate::scan::Candidate;

/// The shortest time between two progress reports; the last one always comes.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// Why a file could not be imported although nothing was wrong with its content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// ffmpeg or ffprobe could not be run.
    Tool,
    /// The file could not be read, or the work directory not written.
    Io,
    /// The library did not take the track.
    Storage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Cancelled,
    /// The volume of the library is full; the files after this one were not tried.
    NoSpace,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub total: usize,
    pub done: usize,
    pub imported: usize,
    pub duplicates: usize,
    pub refused: usize,
    pub failed: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub progress: Progress,
    /// Files refused for their content, by their path below the chosen folder.
    pub refused: Vec<(PathBuf, Rejection)>,
    pub failed: Vec<(PathBuf, Failure)>,
    pub stopped: Option<Stop>,
}

enum Outcome {
    Imported,
    Duplicate,
    Refused(Rejection),
    Failed(Failure),
    Stopped(Stop),
}

/// Imports the scanned files, `workers` at a time: each goes through the ingest pipeline
/// and, if it passes, into the library with the metadata its tags give. The source files are
/// only read. `progress` hears from the import at most ten times a second and once at the
/// end.
pub fn import(
    candidates: &[Candidate],
    ingest: &Ingest,
    library: &Library,
    mode: StorageMode,
    workers: usize,
    cancel: &Cancel,
    progress: &(dyn Fn(Progress) + Sync),
) -> ImportReport {
    let next = AtomicUsize::new(0);
    let stopping = AtomicBool::new(false);
    let report = Mutex::new(ImportReport {
        progress: Progress {
            total: candidates.len(),
            ..Progress::default()
        },
        ..ImportReport::default()
    });
    let reported = Mutex::new(None::<Instant>);
    let worker = || {
        loop {
            if stopping.load(Ordering::SeqCst) {
                return;
            }
            let Some(candidate) = candidates.get(next.fetch_add(1, Ordering::SeqCst)) else {
                return;
            };
            let outcome = import_one(candidate, ingest, library, mode, cancel);
            let mut report = report.lock().unwrap_or_else(PoisonError::into_inner);
            if record(&mut report, candidate, outcome) {
                stopping.store(true, Ordering::SeqCst);
            }
            let mut last = reported.lock().unwrap_or_else(PoisonError::into_inner);
            if last.is_none_or(|last| last.elapsed() >= PROGRESS_INTERVAL) {
                *last = Some(Instant::now());
                progress(report.progress);
            }
        }
    };
    thread::scope(|scope| {
        for _ in 0..workers.max(1) {
            scope.spawn(worker);
        }
    });
    let mut report = report.into_inner().unwrap_or_else(PoisonError::into_inner);
    if report.stopped.is_none() && cancel.is_cancelled() {
        report.stopped = Some(Stop::Cancelled);
    }
    report.refused.sort_by(|a, b| a.0.cmp(&b.0));
    report.failed.sort_by(|a, b| a.0.cmp(&b.0));
    progress(report.progress);
    report
}

/// Adds the outcome of one file and returns whether the import has to stop.
fn record(report: &mut ImportReport, candidate: &Candidate, outcome: Outcome) -> bool {
    let relative = candidate.relative.clone();
    match outcome {
        Outcome::Imported => report.progress.imported += 1,
        Outcome::Duplicate => report.progress.duplicates += 1,
        Outcome::Refused(rejection) => {
            report.progress.refused += 1;
            report.refused.push((relative, rejection));
        }
        Outcome::Failed(failure) => {
            report.progress.failed += 1;
            report.failed.push((relative, failure));
        }
        Outcome::Stopped(stop) => {
            report.stopped.get_or_insert(stop);
            return true;
        }
    }
    report.progress.done += 1;
    false
}

fn import_one(
    candidate: &Candidate,
    ingest: &Ingest,
    library: &Library,
    mode: StorageMode,
    cancel: &Cancel,
) -> Outcome {
    if cancel.is_cancelled() {
        return Outcome::Stopped(Stop::Cancelled);
    }
    // The type found by the scan is declared, so a file that changed since is refused.
    let ingested = match ingest.ingest_file(&candidate.path, Some(candidate.format), mode, cancel) {
        Ok(ingested) => ingested,
        Err(IngestError::Rejected(rejection)) => return Outcome::Refused(rejection),
        Err(IngestError::Cancelled) => return Outcome::Stopped(Stop::Cancelled),
        Err(IngestError::NoSpace) => return Outcome::Stopped(Stop::NoSpace),
        Err(IngestError::Tool(_)) => return Outcome::Failed(Failure::Tool),
        Err(IngestError::Io { .. }) => return Outcome::Failed(Failure::Io),
    };
    let track = new_track(&ingested, &candidate.relative);
    match library.import_file(ingested.path(), &track) {
        Ok(outcome) if outcome.created => Outcome::Imported,
        Ok(_) => Outcome::Duplicate,
        Err(error) if error.is_disk_full() => Outcome::Stopped(Stop::NoSpace),
        Err(_) => Outcome::Failed(Failure::Storage),
    }
}

/// The metadata of a checked file: its tags, with the file name as the title where the tags
/// have none.
pub(crate) fn new_track(ingested: &Ingested, relative: &Path) -> NewTrack {
    let tags = &ingested.tags;
    let title = tags
        .title
        .clone()
        .or_else(|| {
            let stem = relative.file_stem()?.to_string_lossy();
            storable_text(&stem, TextKind::Title)
        })
        .unwrap_or_else(|| "Untitled".to_owned());
    NewTrack {
        title,
        artists: tags.artists.clone(),
        // An album is known by its title and artist; without an album artist tag the track's
        // first artist stands in, or two albums of the same name by different artists would
        // become one.
        album: tags.album.clone().map(|title| NewAlbum {
            title,
            artist: tags
                .album_artist
                .clone()
                .or_else(|| tags.artists.first().cloned()),
            year: tags.year,
        }),
        track_number: tags.track_number,
        disc_number: tags.disc_number,
        duration_ms: u64::try_from(ingested.duration.as_millis()).ok(),
        audio: ingested.audio.clone(),
    }
}
