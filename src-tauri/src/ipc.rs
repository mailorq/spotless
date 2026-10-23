// SPDX-License-Identifier: GPL-3.0-or-later
//! Values exchanged with the webview. The webview is untrusted: every input is validated here,
//! and errors cross the boundary as stable codes that the interface translates.
use std::time::Duration;

use serde::{Deserialize, Serialize};
use spotless_audio::{MAX_QUEUE_LEN, PlaybackError, PlayerState, QueueEntry, QueueView};
use spotless_core::{PlaybackStatus, RepeatMode, Track, TrackId, Volume};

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
    StorageFailed,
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

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackSummary {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub container: &'static str,
    pub codec: String,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub lossless: bool,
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

pub fn track_summary(track: &Track) -> TrackSummary {
    TrackSummary {
        id: track.id.to_string(),
        title: track.title.clone(),
        artists: track.artists.clone(),
        album: track.album.as_ref().map(|album| album.title.clone()),
        duration_ms: track.duration_ms,
        container: track.audio.container.extension(),
        codec: track.audio.codec.clone(),
        bitrate_kbps: track.audio.bitrate_kbps,
        sample_rate_hz: track.audio.sample_rate_hz,
        lossless: track.audio.lossless,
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

pub fn volume(level: f32) -> Result<Volume, CommandError> {
    Volume::new(level).map_err(|_| CommandError::InvalidInput)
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
        ] {
            assert_eq!(serde_json::to_value(error).unwrap(), code);
        }
        let repeat: Repeat = serde_json::from_str("\"one\"").unwrap();
        assert_eq!(RepeatMode::from(repeat), RepeatMode::One);
        assert!(serde_json::from_str::<Repeat>("\"forever\"").is_err());
    }
}
