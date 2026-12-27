// SPDX-License-Identifier: GPL-3.0-or-later
//! Values exchanged with the webview. The webview is untrusted: every input is validated here,
//! and errors cross the boundary as stable codes that the interface translates.
mod library;
mod playlists;
mod search;

use std::time::Duration;

use serde::{Deserialize, Serialize};
use spotless_audio::{MAX_QUEUE_LEN, PlaybackError, PlayerState, QueueEntry, QueueView};
use spotless_core::{PlaybackStatus, RepeatMode, TrackId, Volume};
use spotless_import::{Failure, ImportReport, Progress, Scan, Stop};
use spotless_ingest::{Rejection, SourceFormat, StorageMode};
use spotless_sidecar::Build;

pub use library::{
    AlbumItem, ArtistItem, Group, Groups, TrackDetails, TrackSummary, album_item, artist_item,
    track_details, track_summary,
};
pub use playlists::{
    AddOutcome, FolderPlaylist, ListSource, ListStart, OnDuplicates, PlaylistCard, PlaylistEntry,
    add_outcome, cover_error, folder_playlist, playlist_card, playlist_entry, playlist_error,
    playlist_items, track_list, tracks_to_add,
};
pub use search::{SearchResults, search_query, search_results};

/// Upper bound on one page of the track list.
pub const MAX_PAGE: u32 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandError {
    InvalidInput,
    PlayerUnavailable,
    LibraryUnavailable,
    /// Another process holds the library open.
    LibraryLocked,
    /// A newer version of the application wrote the library.
    LibraryTooNew,
    /// No location for the library is recorded yet.
    LibraryNotChosen,
    /// No library is at the recorded location any more.
    LibraryMissing,
    /// The database of the library is damaged, or gone while its tracks are still there.
    LibraryDamaged,
    /// The folder is on a network share, where the database cannot keep its log.
    NetworkFolder,
    /// The folder and its subfolder for the library both hold other things.
    FolderTaken,
    /// The folder belongs to the application or to a library.
    FolderReserved,
    /// The library is being opened or changed already.
    LibraryBusy,
    StorageFailed,
    /// ffmpeg and ffprobe are not available, so nothing can be imported.
    ImportUnavailable,
    /// Another scan or import is running.
    ImportRunning,
    /// The chosen folder is gone or cannot be read.
    FolderUnavailable,
    ScanCancelled,
    DownloadFailed,
    /// The downloaded or picked archive is not the pinned build.
    WrongArchive,
    NoSpace,
    InstallFailed,
    ToolsCancelled,
    /// Another installation of ffmpeg is running.
    ToolsBusy,
    /// New releases could not be asked for, or the answer was not usable.
    UpdateCheckFailed,
    #[cfg_attr(not(windows), allow(dead_code))]
    UpdateDownloadFailed,
    /// The downloaded setup is not the one the project signed.
    #[cfg_attr(not(windows), allow(dead_code))]
    UpdateRefused,
    #[cfg_attr(not(windows), allow(dead_code))]
    UpdateCancelled,
    /// Another download of an update is running.
    #[cfg_attr(not(windows), allow(dead_code))]
    UpdateBusy,
    /// The installer of the update did not start.
    #[cfg_attr(not(windows), allow(dead_code))]
    UpdateNotStarted,
    /// Another copy of the application runs, and the installer would close it.
    #[cfg_attr(not(windows), allow(dead_code))]
    UpdateOtherWindow,
    PlaylistMissing,
    /// An entry or a track the interface named is gone; it shows an older list.
    ListChanged,
    PlaylistFull,
    /// The name is empty, too long or has characters that cannot be shown.
    PlaylistName,
    /// The folder of the log is missing or did not open.
    LogUnavailable,
    /// The picked file is no picture a cover can be made from.
    PictureRefused,
    /// The system did not show its file dialog.
    DialogUnavailable,
}

/// Where the library is, or why none is open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum LibraryLocation {
    Open {
        path: String,
        available_bytes: Option<u64>,
    },
    /// The first start, or a settings file that could not be read.
    NotChosen { settings_lost: bool },
    /// The recorded library did not open.
    Failed {
        path: Option<String>,
        error: CommandError,
    },
}

/// What choosing a folder did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UseOutcome {
    /// No library was open; this one is now.
    Opened,
    /// It is the library that is open already.
    Current,
    /// The folder is recorded and the application restarts into it.
    Restarting,
}

/// A folder the library can go into, shown before the user confirms it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderOffer {
    pub id: u64,
    /// Where the library goes, which may be a subfolder of the picked folder.
    pub path: String,
    /// A library is there already and is opened as it is.
    pub existing: bool,
    pub available_bytes: Option<u64>,
    pub low_space: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolsState {
    Ready,
    /// The pinned build can be installed.
    Missing,
    /// There is no build for this platform.
    Unsupported,
}

/// What the user is told before the download.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsOffer {
    pub source: &'static str,
    /// The archive, for a user who fetches it elsewhere.
    pub url: &'static str,
    pub download_bytes: u64,
    pub installed_bytes: u64,
    pub license: &'static str,
}

pub fn tools_offer(build: &Build) -> ToolsOffer {
    ToolsOffer {
        source: build.source,
        url: build.url,
        download_bytes: build.archive_bytes,
        installed_bytes: build.files.iter().map(|file| file.bytes).sum(),
        license: build.license,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsStatus {
    pub state: ToolsState,
    pub offer: Option<ToolsOffer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolsPhase {
    Downloading,
    /// The archive is checked and unpacked.
    Installing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolsProgress {
    pub phase: ToolsPhase,
    /// Bytes of the archive downloaded so far.
    pub received: u64,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    /// The text of the release, shown as it is.
    pub notes: Option<String>,
    /// Whether this copy can install it, or only show its page.
    pub can_install: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum UpdatePhase {
    Downloading,
    Installing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct UpdateProgress {
    pub phase: UpdatePhase,
    /// Bytes of the setup downloaded so far.
    pub received: u64,
    pub total: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Repeat {
    Off,
    One,
    All,
}

impl From<Repeat> for RepeatMode {
    fn from(repeat: Repeat) -> Self {
        match repeat {
            Repeat::Off => Self::Off,
            Repeat::One => Self::One,
            Repeat::All => Self::All,
        }
    }
}

impl From<RepeatMode> for Repeat {
    fn from(repeat: RepeatMode) -> Self {
        match repeat {
            RepeatMode::Off => Self::Off,
            RepeatMode::One => Self::One,
            RepeatMode::All => Self::All,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PlayerError {
    FileMissing,
    UnsupportedFormat,
    DecodeFailed,
    DeviceUnavailable,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub entry_id: u64,
    pub track_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub status: Status,
    pub current: Option<Entry>,
    pub duration_ms: Option<u64>,
    pub volume: f32,
    pub repeat: Repeat,
    pub shuffle: bool,
    pub error: Option<PlayerError>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    pub current: Option<Entry>,
    pub upcoming: Vec<Entry>,
    pub upcoming_total: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
}

/// What the interface asks for after it starts, before the first event arrives.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub state: Option<State>,
    pub queue: Option<Queue>,
    pub position: Option<Position>,
}

pub fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

pub fn entry(entry: QueueEntry) -> Entry {
    Entry {
        entry_id: entry.id.get(),
        track_id: entry.track.to_string(),
    }
}

pub fn state(state: &PlayerState) -> State {
    State {
        status: match state.status {
            PlaybackStatus::Stopped => Status::Stopped,
            PlaybackStatus::Playing => Status::Playing,
            PlaybackStatus::Paused => Status::Paused,
        },
        current: state.current.map(entry),
        duration_ms: state.duration.map(millis),
        volume: state.volume.level(),
        repeat: state.repeat.into(),
        shuffle: state.shuffle,
        error: state.error.map(|error| match error {
            PlaybackError::FileMissing => PlayerError::FileMissing,
            PlaybackError::UnsupportedFormat => PlayerError::UnsupportedFormat,
            PlaybackError::DecodeFailed => PlayerError::DecodeFailed,
            PlaybackError::DeviceUnavailable => PlayerError::DeviceUnavailable,
        }),
    }
}

pub fn queue(view: &QueueView) -> Queue {
    Queue {
        current: view.current.map(entry),
        upcoming: view.upcoming.iter().copied().map(entry).collect(),
        upcoming_total: view.upcoming_total,
    }
}

pub fn track_ids(ids: &[String]) -> Result<Vec<TrackId>, CommandError> {
    if ids.len() > MAX_QUEUE_LEN {
        return Err(CommandError::InvalidInput);
    }
    ids.iter()
        .map(|id| id.parse().map_err(|_| CommandError::InvalidInput))
        .collect()
}

/// As many ids as a page has rows at most.
pub fn page_of_ids(ids: &[String]) -> Result<Vec<TrackId>, CommandError> {
    if ids.len() > MAX_PAGE as usize {
        return Err(CommandError::InvalidInput);
    }
    track_ids(ids)
}

pub fn volume(level: f32) -> Result<Volume, CommandError> {
    Volume::new(level).map_err(|_| CommandError::InvalidInput)
}

/// A folder the user picked. Its path stays on this side; the webview refers to it by id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderChoice {
    pub id: u64,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Container {
    Mp3,
    Flac,
    Ogg,
    Wav,
    Mp4,
    Matroska,
}

impl From<SourceFormat> for Container {
    fn from(format: SourceFormat) -> Self {
        match format {
            SourceFormat::Mp3 => Self::Mp3,
            SourceFormat::Flac => Self::Flac,
            SourceFormat::Ogg => Self::Ogg,
            SourceFormat::Wav => Self::Wav,
            SourceFormat::Mp4 => Self::Mp4,
            SourceFormat::Matroska => Self::Matroska,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatCount {
    pub container: Container,
    pub files: u64,
}

/// What a scan found, before anything is imported.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanPreview {
    pub audio_files: u64,
    pub audio_bytes: u64,
    pub formats: Vec<FormatCount>,
    pub not_audio: u64,
    pub links: u64,
    pub too_large: u64,
    pub not_files: u64,
    pub unreadable: Vec<String>,
    pub truncated: bool,
}

pub fn scan_preview(scan: &Scan) -> ScanPreview {
    let mut formats: Vec<FormatCount> = Vec::new();
    for candidate in &scan.candidates {
        let container = Container::from(candidate.format);
        match formats
            .iter_mut()
            .find(|count| count.container == container)
        {
            Some(count) => count.files += 1,
            None => formats.push(FormatCount {
                container,
                files: 1,
            }),
        }
    }
    ScanPreview {
        audio_files: scan.candidates.len() as u64,
        audio_bytes: scan.candidates.iter().map(|candidate| candidate.len).sum(),
        formats,
        not_audio: scan.not_audio,
        links: scan.links,
        too_large: scan.too_large,
        not_files: scan.not_files,
        unreadable: scan
            .unreadable
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        truncated: scan.truncated,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Storage {
    Original,
    Mp3,
}

impl From<Storage> for StorageMode {
    fn from(storage: Storage) -> Self {
        match storage {
            Storage::Original => Self::Original,
            Storage::Mp3 => Self::Mp3,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgress {
    pub total: usize,
    pub done: usize,
    pub imported: usize,
    pub duplicates: usize,
    pub refused: usize,
    pub failed: usize,
    pub updated: usize,
}

impl From<Progress> for ImportProgress {
    fn from(progress: Progress) -> Self {
        Self {
            total: progress.total,
            done: progress.done,
            imported: progress.imported,
            duplicates: progress.duplicates,
            refused: progress.refused,
            failed: progress.failed,
            updated: progress.updated,
        }
    }
}

/// Why a file was refused, one stable code per ingest rejection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RefusalCode {
    TooLarge,
    UnknownFormat,
    FormatMismatch,
    Unreadable,
    NoAudio,
    MultipleAudioStreams,
    ExtraStreams,
    UnsupportedCodec,
    UnsupportedAudio,
    CoverTooLarge,
    TooShort,
    TooLong,
    BitrateOutOfRange,
    Truncated,
    Undecodable,
    TimedOut,
    StillWriting,
}

impl From<Rejection> for RefusalCode {
    fn from(rejection: Rejection) -> Self {
        match rejection {
            Rejection::TooLarge => Self::TooLarge,
            Rejection::UnknownFormat => Self::UnknownFormat,
            Rejection::FormatMismatch => Self::FormatMismatch,
            Rejection::Unreadable => Self::Unreadable,
            Rejection::NoAudio => Self::NoAudio,
            Rejection::MultipleAudioStreams => Self::MultipleAudioStreams,
            Rejection::ExtraStreams => Self::ExtraStreams,
            Rejection::UnsupportedCodec => Self::UnsupportedCodec,
            Rejection::UnsupportedAudio => Self::UnsupportedAudio,
            Rejection::CoverTooLarge => Self::CoverTooLarge,
            Rejection::TooShort => Self::TooShort,
            Rejection::TooLong => Self::TooLong,
            Rejection::BitrateOutOfRange => Self::BitrateOutOfRange,
            Rejection::Truncated => Self::Truncated,
            Rejection::Undecodable => Self::Undecodable,
            Rejection::TimedOut => Self::TimedOut,
            Rejection::StillWriting => Self::StillWriting,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FailureCode {
    Tool,
    Io,
    Storage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StopCode {
    Cancelled,
    NoSpace,
    /// The import ended on an internal error; the counts are those reported last.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileProblem<T> {
    pub path: String,
    pub reason: T,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFinished {
    pub progress: ImportProgress,
    pub refused: Vec<FileProblem<RefusalCode>>,
    pub failed: Vec<FileProblem<FailureCode>>,
    /// Paths of the files stored as MP3 although the original was to be kept.
    pub converted: Vec<String>,
    pub stopped: Option<StopCode>,
    /// Present when the import was asked to make a playlist.
    pub playlist: Option<FolderPlaylist>,
}

pub fn import_finished(report: &ImportReport, playlist: Option<FolderPlaylist>) -> ImportFinished {
    let path = |path: &std::path::Path| path.to_string_lossy().into_owned();
    ImportFinished {
        progress: report.progress.into(),
        refused: report
            .refused
            .iter()
            .map(|(file, rejection)| FileProblem {
                path: path(file),
                reason: (*rejection).into(),
            })
            .collect(),
        failed: report
            .failed
            .iter()
            .map(|(file, failure)| FileProblem {
                path: path(file),
                reason: match failure {
                    Failure::Tool => FailureCode::Tool,
                    Failure::Io => FailureCode::Io,
                    Failure::Storage => FailureCode::Storage,
                },
            })
            .collect(),
        converted: report.converted.iter().map(|file| path(file)).collect(),
        stopped: report.stopped.map(|stop| match stop {
            Stop::Cancelled => StopCode::Cancelled,
            Stop::NoSpace => StopCode::NoSpace,
        }),
        playlist,
    }
}

/// The report of an import that ended on an internal error before it could report.
pub fn import_failed(progress: Progress, playlist: Option<FolderPlaylist>) -> ImportFinished {
    ImportFinished {
        progress: progress.into(),
        refused: Vec::new(),
        failed: Vec::new(),
        converted: Vec::new(),
        stopped: Some(StopCode::Failed),
        playlist,
    }
}

pub fn page(limit: u32) -> Result<u32, CommandError> {
    if (1..=MAX_PAGE).contains(&limit) {
        Ok(limit)
    } else {
        Err(CommandError::InvalidInput)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_ids_must_all_be_valid_and_bounded() {
        let id = TrackId::generate();
        assert_eq!(track_ids(&[id.to_string()]), Ok(vec![id]));
        for bad in [
            "",
            "not-an-id",
            "../../etc/passwd",
            "0190a0a0-0000-7000-8000-00000000000G",
        ] {
            assert_eq!(
                track_ids(&[id.to_string(), bad.to_owned()]),
                Err(CommandError::InvalidInput),
                "{bad}"
            );
        }
        let too_many = vec![id.to_string(); MAX_QUEUE_LEN + 1];
        assert_eq!(track_ids(&too_many), Err(CommandError::InvalidInput));
    }

    #[test]
    fn volume_and_page_sizes_are_validated() {
        assert!(volume(0.5).is_ok());
        for bad in [-1.0, 1.5, f32::NAN] {
            assert_eq!(volume(bad), Err(CommandError::InvalidInput));
        }
        assert_eq!(page(100), Ok(100));
        for bad in [0, MAX_PAGE + 1] {
            assert_eq!(page(bad), Err(CommandError::InvalidInput));
        }
    }

    #[test]
    fn values_cross_the_boundary_in_camel_case() {
        let state = State {
            status: Status::Playing,
            current: Some(Entry {
                entry_id: 3,
                track_id: "t".into(),
            }),
            duration_ms: Some(1_000),
            volume: 0.5,
            repeat: Repeat::All,
            shuffle: false,
            error: Some(PlayerError::FileMissing),
        };
        let json = serde_json::to_value(&state).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "status": "playing",
                "current": { "entryId": 3, "trackId": "t" },
                "durationMs": 1000,
                "volume": 0.5,
                "repeat": "all",
                "shuffle": false,
                "error": "fileMissing",
            })
        );
        for (error, code) in [
            (CommandError::LibraryUnavailable, "libraryUnavailable"),
            (CommandError::LibraryLocked, "libraryLocked"),
            (CommandError::LibraryTooNew, "libraryTooNew"),
            (CommandError::LibraryNotChosen, "libraryNotChosen"),
            (CommandError::LibraryDamaged, "libraryDamaged"),
            (CommandError::NetworkFolder, "networkFolder"),
            (CommandError::FolderReserved, "folderReserved"),
            (CommandError::LibraryBusy, "libraryBusy"),
            (CommandError::DialogUnavailable, "dialogUnavailable"),
        ] {
            assert_eq!(serde_json::to_value(error).unwrap(), code);
        }
        let repeat: Repeat = serde_json::from_str("\"one\"").unwrap();
        assert_eq!(RepeatMode::from(repeat), RepeatMode::One);
        assert!(serde_json::from_str::<Repeat>("\"forever\"").is_err());
    }

    #[test]
    fn a_scan_is_summed_up_per_container() {
        use std::path::PathBuf;

        let candidate = |name: &str, len, format| spotless_import::Candidate {
            path: PathBuf::from(name),
            relative: PathBuf::from(name),
            len,
            format,
        };
        let scan = Scan {
            candidates: vec![
                candidate("a.flac", 10, SourceFormat::Flac),
                candidate("b.mp3", 5, SourceFormat::Mp3),
                candidate("c.flac", 1, SourceFormat::Flac),
            ],
            not_audio: 2,
            links: 1,
            unreadable: vec![PathBuf::from("closed")],
            ..Scan::default()
        };
        assert_eq!(
            serde_json::to_value(scan_preview(&scan)).unwrap(),
            serde_json::json!({
                "audioFiles": 3,
                "audioBytes": 16,
                "formats": [
                    { "container": "flac", "files": 2 },
                    { "container": "mp3", "files": 1 },
                ],
                "notAudio": 2,
                "links": 1,
                "tooLarge": 0,
                "notFiles": 0,
                "unreadable": ["closed"],
                "truncated": false,
            })
        );
    }

    #[test]
    fn an_import_report_crosses_as_codes() {
        use std::path::PathBuf;

        let report = ImportReport {
            progress: Progress {
                total: 3,
                done: 2,
                imported: 1,
                duplicates: 0,
                refused: 1,
                failed: 0,
                updated: 0,
            },
            refused: vec![(PathBuf::from("cut.flac"), Rejection::Truncated)],
            failed: vec![(PathBuf::from("gone.mp3"), Failure::Io)],
            causes: Vec::new(),
            cover_failure: None,
            converted: vec![PathBuf::from("voice.opus")],
            tracks: Vec::new(),
            stopped: Some(Stop::NoSpace),
        };
        assert_eq!(
            serde_json::to_value(import_finished(&report, None)).unwrap(),
            serde_json::json!({
                "progress": {
                    "total": 3, "done": 2, "imported": 1,
                    "duplicates": 0, "refused": 1, "failed": 0, "updated": 0,
                },
                "refused": [{ "path": "cut.flac", "reason": "truncated" }],
                "failed": [{ "path": "gone.mp3", "reason": "io" }],
                "converted": ["voice.opus"],
                "stopped": "noSpace",
                "playlist": null,
            })
        );
        let storage: Storage = serde_json::from_str("\"mp3\"").unwrap();
        assert_eq!(StorageMode::from(storage), StorageMode::Mp3);
        assert!(serde_json::from_str::<Storage>("\"flac\"").is_err());
        assert_eq!(
            serde_json::to_value(CommandError::ImportRunning).unwrap(),
            "importRunning"
        );
        assert_eq!(
            serde_json::to_value(import_failed(report.progress, None)).unwrap()["stopped"],
            "failed"
        );
    }
}
