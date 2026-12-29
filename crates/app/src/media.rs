// SPDX-License-Identifier: GPL-3.0-or-later
//! What the media overlay of the system shows and what its keys do
//! (docs/decisions/media-controls.md). The binding to the system is that of the shell.
use std::path::PathBuf;
use std::time::{Duration, Instant};

use spotless_audio::Command;
use spotless_storage::{CoverSize, Library};

use crate::view::{State, Status};

/// How far a plain seek request from the operating system moves.
const SEEK_STEP: Duration = Duration::from_secs(10);
/// The overlay extrapolates a playing track by itself, so it only needs a new position when
/// the real one left the extrapolation: after a seek, a repeat or a restart.
const RESYNC_DRIFT: Duration = Duration::from_millis(1_500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Forward,
    Backward,
}

/// What the system asks for: a key, a button of the overlay or its position slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKey {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    SetPosition(Duration),
    Seek(Direction),
    SeekBy(Direction, Duration),
}

/// What a media key asks the player to do. `position` is the current position, needed for
/// relative seeks.
pub(crate) fn command_for(key: MediaKey, position: Duration) -> Command {
    let seek_by = |direction: Direction, step: Duration| match direction {
        Direction::Forward => Command::Seek(position + step),
        Direction::Backward => Command::Seek(position.saturating_sub(step)),
    };
    match key {
        MediaKey::Play => Command::Resume,
        MediaKey::Pause => Command::Pause,
        MediaKey::Toggle => Command::Toggle,
        MediaKey::Next => Command::Next,
        MediaKey::Previous => Command::Previous,
        MediaKey::Stop => Command::Stop,
        MediaKey::SetPosition(to) => Command::Seek(to),
        MediaKey::Seek(direction) => seek_by(direction, SEEK_STEP),
        MediaKey::SeekBy(direction, step) => seek_by(direction, step),
    }
}

/// The current track as the overlay shows it; all empty when there is none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaTrack {
    pub title: String,
    pub artists: String,
    pub album: String,
    pub cover: Option<PathBuf>,
    pub duration: Option<Duration>,
}

/// The media overlay of the system.
pub trait MediaControls: Send {
    /// Takes the place of all that was shown of the track before.
    fn show_track(&mut self, track: &MediaTrack);
    fn show_playback(&mut self, status: Status, position: Duration);
}

/// A position the overlay was last told, and when.
#[derive(Clone, Copy)]
struct Reported {
    position: Duration,
    at: Instant,
}

fn drifted(reported: Option<Reported>, playing: bool, position: Duration, now: Instant) -> bool {
    let Some(reported) = reported else {
        return true;
    };
    let expected = if playing {
        reported.position + now.saturating_duration_since(reported.at)
    } else {
        reported.position
    };
    position.abs_diff(expected) > RESYNC_DRIFT
}

/// Tells the overlay what it does not show yet.
pub(crate) struct Overlay {
    controls: Box<dyn MediaControls>,
    shown: Option<(String, Option<u64>)>,
    status: Status,
    reported: Option<Reported>,
}

impl Overlay {
    pub fn new(controls: Box<dyn MediaControls>) -> Self {
        Self {
            controls,
            shown: None,
            status: Status::Stopped,
            reported: None,
        }
    }

    pub fn update(&mut self, state: &State, position: Duration, library: Option<&Library>) {
        let shown = state
            .current
            .as_ref()
            .map(|entry| (entry.track_id.clone(), state.duration_ms));
        if shown != self.shown {
            self.controls.show_track(&media_track(state, library));
            self.shown = shown;
        }
        self.controls.show_playback(state.status, position);
        self.status = state.status;
        self.reported = Some(Reported {
            position,
            at: Instant::now(),
        });
    }

    /// Tells the overlay a new position when the real one no longer matches what the overlay
    /// shows by itself.
    pub fn sync_position(&mut self, position: Duration) {
        if self.status == Status::Stopped {
            return;
        }
        let now = Instant::now();
        let playing = self.status == Status::Playing;
        if drifted(self.reported, playing, position, now) {
            self.controls.show_playback(self.status, position);
            self.reported = Some(Reported { position, at: now });
        }
    }
}

fn media_track(state: &State, library: Option<&Library>) -> MediaTrack {
    let track = state
        .current
        .as_ref()
        .and_then(|entry| entry.track_id.parse().ok())
        .and_then(|id| library?.track(id).ok().flatten());
    let duration = state.duration_ms.map(Duration::from_millis);
    let Some(track) = track else {
        return MediaTrack {
            duration,
            ..MediaTrack::default()
        };
    };
    MediaTrack {
        title: track.title,
        artists: track.artists.join(", "),
        album: track.album.map(|album| album.title).unwrap_or_default(),
        cover: track
            .cover
            .zip(library)
            .and_then(|(cover, library)| library.cover_file(&cover, CoverSize::Full)),
        duration,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::view::{Entry, Repeat};

    #[test]
    fn the_overlay_is_resynced_only_when_the_position_left_its_extrapolation() {
        let start = Instant::now();
        let reported = Some(Reported {
            position: Duration::from_secs(30),
            at: start,
        });
        let after = |seconds| start + Duration::from_secs(seconds);
        // Never told yet.
        assert!(drifted(None, true, Duration::ZERO, start));
        // A playing track that advanced as expected, with a tick of jitter.
        assert!(!drifted(
            reported,
            true,
            Duration::from_millis(40_100),
            after(10)
        ));
        // A seek back, a seek forward and a restart of the same track.
        assert!(drifted(reported, true, Duration::from_secs(5), after(10)));
        assert!(drifted(reported, true, Duration::from_secs(120), after(10)));
        assert!(drifted(reported, true, Duration::ZERO, after(10)));
        // A paused track does not advance.
        assert!(!drifted(
            reported,
            false,
            Duration::from_secs(30),
            after(60)
        ));
        assert!(drifted(reported, false, Duration::from_secs(90), after(60)));
    }

    /// Writes down what it was told.
    #[derive(Clone, Default)]
    struct Told(Arc<Mutex<Vec<String>>>);

    impl MediaControls for Told {
        fn show_track(&mut self, track: &MediaTrack) {
            self.0
                .lock()
                .unwrap()
                .push(format!("track {:?}", track.duration));
        }

        fn show_playback(&mut self, status: Status, position: Duration) {
            self.0
                .lock()
                .unwrap()
                .push(format!("{status:?} at {position:?}"));
        }
    }

    #[test]
    fn the_overlay_hears_of_a_track_once_and_of_nothing_while_it_plays_on() {
        let told = Told::default();
        let mut overlay = Overlay::new(Box::new(told.clone()));
        let heard = || std::mem::take(&mut *told.0.lock().unwrap());
        let state = |entry_id: u64, status| State {
            status,
            current: Some(Entry {
                entry_id,
                track_id: format!("t{entry_id}"),
            }),
            duration_ms: Some(9_000),
            volume: 1.0,
            repeat: Repeat::Off,
            shuffle: false,
            error: None,
        };
        overlay.sync_position(Duration::from_secs(5));
        assert!(heard().is_empty(), "nothing plays");
        overlay.update(&state(1, Status::Playing), Duration::ZERO, None);
        assert_eq!(heard(), ["track Some(9s)", "Playing at 0ns"]);
        overlay.sync_position(Duration::from_millis(100));
        assert!(heard().is_empty());
        overlay.sync_position(Duration::from_secs(7));
        assert_eq!(heard(), ["Playing at 7s"]);
        overlay.update(&state(1, Status::Paused), Duration::from_secs(7), None);
        assert_eq!(heard(), ["Paused at 7s"]);
        overlay.update(&state(2, Status::Playing), Duration::ZERO, None);
        assert_eq!(heard(), ["track Some(9s)", "Playing at 0ns"]);
    }

    #[test]
    fn media_keys_map_to_player_commands() {
        let at = Duration::from_secs(30);
        assert_eq!(command_for(MediaKey::Toggle, at), Command::Toggle);
        assert_eq!(command_for(MediaKey::Play, at), Command::Resume);
        assert_eq!(command_for(MediaKey::Pause, at), Command::Pause);
        assert_eq!(command_for(MediaKey::Next, at), Command::Next);
        assert_eq!(command_for(MediaKey::Previous, at), Command::Previous);
        assert_eq!(command_for(MediaKey::Stop, at), Command::Stop);
        assert_eq!(
            command_for(MediaKey::SetPosition(Duration::from_secs(5)), at),
            Command::Seek(Duration::from_secs(5))
        );
        assert_eq!(
            command_for(MediaKey::Seek(Direction::Forward), at),
            Command::Seek(Duration::from_secs(40))
        );
        assert_eq!(
            command_for(
                MediaKey::SeekBy(Direction::Backward, Duration::from_secs(60)),
                at
            ),
            Command::Seek(Duration::ZERO)
        );
    }
}
