// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use spotless_core::{
    AlbumUpdate, ContentHash, NewAlbum, NewTrack, TagUpdate, TextKind, TrackId, storable_text,
};
use spotless_ingest::{Ingest, IngestError, Ingested, Rejection, StorageMode};
use spotless_sidecar::Cancel;
use spotless_storage::{Library, StorageError};

use crate::compilation::{Member, shared_albums};
use crate::cover::{CoverError, Covers};
use crate::folder_playlist::listening_order;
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
    /// Tracks that were in the library before and got other tags. Known once all files
    /// are done.
    pub updated: usize,
}

#[derive(Debug, Default)]
pub struct ImportReport {
    pub progress: Progress,
    /// Files refused for their content, by their path below the chosen folder.
    pub refused: Vec<(PathBuf, Rejection)>,
    pub failed: Vec<(PathBuf, Failure)>,
    /// What the first failure of each kind came from.
    pub causes: Vec<(Failure, Cause)>,
    /// Why the first cover was not made although its picture was not refused. Its tracks are in
    /// the library without it.
    pub cover_failure: Option<CoverError>,
    /// New tracks stored as MP3 although the original was to be kept, because the player does
    /// not decode their codec.
    pub converted: Vec<PathBuf>,
    /// The tracks of all files that are in the library now, each once, in the order a person
    /// numbers files.
    pub tracks: Vec<TrackId>,
    pub stopped: Option<Stop>,
}

/// The error behind a failure.
pub type Cause = Box<dyn Error + Send + Sync>;

impl ImportReport {
    fn fail(&mut self, relative: PathBuf, failure: Failure, cause: Cause) {
        self.progress.failed += 1;
        self.failed.push((relative, failure));
        self.explain(failure, cause);
    }

    fn explain(&mut self, failure: Failure, cause: Cause) {
        if self.causes.iter().all(|(known, _)| *known != failure) {
            self.causes.push((failure, cause));
        }
    }
}

/// A file that reached the library, as a new track or as a copy of one already there.
struct Seen {
    /// Its place among the candidates.
    index: usize,
    track: TrackId,
    created: bool,
    /// Stored as MP3 although the original was to be kept.
    converted: bool,
    tags: TagUpdate,
    /// The title the track gets when no file of its content states one.
    stand_in: String,
    /// Present when the file states an album; after the albums of folders are known, only
    /// when its album is to be changed.
    member: Option<Member>,
    relative: PathBuf,
}

enum Outcome {
    Imported(Box<Seen>),
    Duplicate(Box<Seen>),
    Refused(Rejection),
    Failed(Failure, Cause),
    Stopped(Stop),
}

/// Imports the scanned files, `workers` at a time: each goes through the ingest pipeline
/// and, if it passes, into the library with the metadata its tags give. A file whose content
/// is already there updates that track with the tags it states. The source files are only
/// read. `progress` hears from the import at most ten times a second and once at the end.
pub fn import(
    candidates: &[Candidate],
    ingest: &Ingest,
    library: &Library,
    mode: StorageMode,
    workers: usize,
    cancel: &Cancel,
    progress: &(dyn Fn(Progress) + Sync),
) -> ImportReport {
    let covers = Covers::new(ingest, library, cancel);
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
    let seen = Mutex::new(Vec::new());
    let worker = || {
        loop {
            if stopping.load(Ordering::SeqCst) {
                return;
            }
            let index = next.fetch_add(1, Ordering::SeqCst);
            let Some(candidate) = candidates.get(index) else {
                return;
            };
            let mut outcome = import_one(candidate, ingest, library, &covers, mode, cancel);
            if let Outcome::Imported(file) | Outcome::Duplicate(file) = &mut outcome {
                file.index = index;
            }
            let mut report = report.lock().unwrap_or_else(PoisonError::into_inner);
            let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
            if record(&mut report, &mut seen, candidate, outcome) {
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
    let seen = seen.into_inner().unwrap_or_else(PoisonError::into_inner);
    report.tracks = tracks_in_order(&seen);
    // An import that stopped changes no tags: it saw only part of the files, and a folder
    // seen in part can look like another kind of album.
    if report.stopped.is_none() {
        apply_tags(library, seen, cancel, &mut report);
    }
    report.cover_failure = covers.finish();
    report.refused.sort_by(|a, b| a.0.cmp(&b.0));
    report.failed.sort_by(|a, b| a.0.cmp(&b.0));
    report.converted.sort();
    progress(report.progress);
    report
}

fn tracks_in_order(seen: &[Seen]) -> Vec<TrackId> {
    let mut files: Vec<&Seen> = seen.iter().collect();
    files.sort_by_cached_key(|file| (listening_order(&file.relative), file.index));
    let mut listed = HashSet::new();
    files
        .into_iter()
        .map(|file| file.track)
        .filter(|track| listed.insert(*track))
        .collect()
}

/// Gives every track the tags of all files that hold its content, those of the first file
/// first, so the result does not depend on which worker finished first, and files the albums
/// that several artists share.
fn apply_tags(library: &Library, mut seen: Vec<Seen>, cancel: &Cancel, report: &mut ImportReport) {
    seen.sort_by_key(|file| file.index);
    let members: Vec<Member> = seen.iter().filter_map(|file| file.member.clone()).collect();
    let mut albums = shared_albums(&members).into_iter();
    for file in &mut seen {
        let Some(member) = file.member.take() else {
            continue;
        };
        let Some(album) = albums.next().flatten() else {
            continue;
        };
        if member.album_artist.is_none() {
            file.tags.album = Some(AlbumUpdate {
                title: member.album.clone(),
                artist: Some(album.artist),
                year: album.year,
            });
        } else if let Some(own) = &mut file.tags.album
            && own.year.is_none()
            && matches!(album.year, Some(Some(_)))
        {
            own.year = album.year;
        } else {
            continue;
        }
        file.member = Some(member);
    }

    let mut tracks: BTreeMap<TrackId, Vec<Seen>> = BTreeMap::new();
    for file in seen {
        tracks.entry(file.track).or_default().push(file);
    }
    let mut updates = Vec::new();
    // Per update: whether the import created the track, and its first file.
    let mut changed_files = Vec::new();
    for (track, mut files) in tracks {
        let created = files.iter().any(|file| file.created);
        // A new track of one file already holds its tags unless its album is shared.
        if created && files.len() == 1 && files[0].member.is_none() {
            continue;
        }
        let mut tags = files
            .iter()
            .rev()
            .fold(TagUpdate::default(), |tags, file| TagUpdate {
                title: file.tags.title.clone().or(tags.title),
                artists: if file.tags.artists.is_empty() {
                    tags.artists
                } else {
                    file.tags.artists.clone()
                },
                album: merge_albums(file.tags.album.clone(), tags.album),
                track_number: file.tags.track_number.or(tags.track_number),
                disc_number: file.tags.disc_number.or(tags.disc_number),
                cover: file.tags.cover.or(tags.cover),
            });
        // A copy elsewhere knows less of the album than the folder does. A new track holds
        // the year of whichever copy was stored first, so the folder's lack of one is
        // written too.
        if let Some(folder) = files
            .iter()
            .find(|file| file.member.is_some())
            .and_then(|file| file.tags.album.clone())
            && tags
                .album
                .as_ref()
                .is_some_and(|album| album.title == folder.title)
        {
            let year = if created {
                Some(folder.year.flatten())
            } else {
                folder.year
            };
            tags.album = Some(AlbumUpdate { year, ..folder });
        }
        // A new track was named after whichever copy a worker stored first.
        if created && tags.title.is_none() {
            tags.title = Some(files[0].stand_in.clone());
        }
        updates.push((track, tags));
        changed_files.push((created, files.swap_remove(0).relative));
    }

    // One transaction: tags written for some tracks of an album and not for others would
    // split it.
    match library.update_tags(&updates, &|| cancel.is_cancelled()) {
        Ok(changed) => {
            report.progress.updated += changed
                .into_iter()
                .zip(&changed_files)
                .filter(|(changed, (created, _))| *changed && !created)
                .count();
        }
        Err(StorageError::Cancelled) => report.stopped = Some(Stop::Cancelled),
        Err(error) if error.is_disk_full() => report.stopped = Some(Stop::NoSpace),
        // Each of these files was counted as imported or duplicate; it counts as failed
        // instead.
        Err(error) => {
            report.explain(Failure::Storage, error.into());
            for (created, relative) in changed_files {
                let counted = if created {
                    &mut report.progress.imported
                } else {
                    &mut report.progress.duplicates
                };
                *counted = counted.saturating_sub(1);
                report.progress.failed += 1;
                report.failed.push((relative, Failure::Storage));
            }
        }
    }
}

/// Adds the outcome of one file and returns whether the import has to stop.
fn record(
    report: &mut ImportReport,
    seen: &mut Vec<Seen>,
    candidate: &Candidate,
    outcome: Outcome,
) -> bool {
    let relative = candidate.relative.clone();
    match outcome {
        Outcome::Imported(file) => {
            report.progress.imported += 1;
            if file.converted {
                report.converted.push(relative);
            }
            seen.push(*file);
        }
        Outcome::Duplicate(file) => {
            report.progress.duplicates += 1;
            seen.push(*file);
        }
        Outcome::Refused(rejection) => {
            report.progress.refused += 1;
            report.refused.push((relative, rejection));
        }
        Outcome::Failed(failure, cause) => report.fail(relative, failure, cause),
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
    covers: &Covers,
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
        Err(IngestError::Tool(error)) => {
            return Outcome::Failed(Failure::Tool, error.into());
        }
        Err(error @ IngestError::Io { .. }) => {
            return Outcome::Failed(Failure::Io, error.into());
        }
    };
    let cover = match ingested.picture().map(|picture| covers.keep(picture)) {
        Some(Ok(cover)) => cover,
        Some(Err(stop)) => return Outcome::Stopped(stop),
        None => None,
    };
    let track = new_track(&ingested, &candidate.relative, cover);
    let seen = |track_id, created| {
        Box::new(Seen {
            stand_in: track.title.clone(),
            index: 0,
            track: track_id,
            created,
            converted: ingested.transcoded && mode == StorageMode::Original,
            tags: stated_tags(&ingested, cover),
            member: member(&ingested, &candidate.relative, track_id),
            relative: candidate.relative.clone(),
        })
    };
    match library.import_file(ingested.path(), &track) {
        Ok(outcome) if outcome.created => Outcome::Imported(seen(outcome.track_id, true)),
        Ok(outcome) => Outcome::Duplicate(seen(outcome.track_id, false)),
        Err(error) if error.is_disk_full() => Outcome::Stopped(Stop::NoSpace),
        Err(error) => Outcome::Failed(Failure::Storage, error.into()),
    }
}

/// The tags the file states, without the stand-ins of `new_track`.
fn stated_tags(ingested: &Ingested, cover: Option<ContentHash>) -> TagUpdate {
    let tags = &ingested.tags;
    TagUpdate {
        title: tags.title.clone(),
        artists: tags.artists.clone(),
        album: tags.album.clone().map(|title| AlbumUpdate {
            title,
            artist: tags.album_artist.clone(),
            year: tags.year.map(Some),
        }),
        track_number: tags.track_number,
        disc_number: tags.disc_number,
        cover,
    }
}

/// The album of an earlier file over that of a later one; for one title, field by field. A
/// file that knows the album artist, from its tag or its folder, also decides the year: a
/// stray copy would otherwise move a track to an album of another year.
fn merge_albums(first: Option<AlbumUpdate>, later: Option<AlbumUpdate>) -> Option<AlbumUpdate> {
    match (first, later) {
        (Some(first), Some(later)) if first.title == later.title => {
            let (decides, other) = if first.artist.is_none() && later.artist.is_some() {
                (later, first)
            } else {
                (first, later)
            };
            Some(AlbumUpdate {
                title: decides.title,
                artist: decides.artist.or(other.artist),
                year: decides.year.or(other.year),
            })
        }
        (first, later) => first.or(later),
    }
}

fn member(ingested: &Ingested, relative: &Path, content: TrackId) -> Option<Member> {
    let tags = &ingested.tags;
    Some(Member {
        content,
        folder: relative.parent().map(Path::to_path_buf).unwrap_or_default(),
        album: tags.album.clone()?,
        album_artist: tags.album_artist.clone(),
        artist: tags.artists.first().cloned(),
        disc: tags.disc_number,
        track: tags.track_number,
        year: tags.year,
    })
}

/// The metadata of a checked file: its tags, with the file name as the title where the tags
/// have none.
pub(crate) fn new_track(
    ingested: &Ingested,
    relative: &Path,
    cover: Option<ContentHash>,
) -> NewTrack {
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
        cover,
        audio: ingested.audio.clone(),
    }
}
