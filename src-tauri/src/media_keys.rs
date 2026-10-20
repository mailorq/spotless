// SPDX-License-Identifier: GPL-3.0-or-later
//! Media keys and the system media overlay (decision 0010). Windows only for now; elsewhere
//! playback works without them.
use std::time::Duration;

use spotless_audio::Command;

/// How far a plain seek request from the operating system moves.
const SEEK_STEP: Duration = Duration::from_secs(10);

/// What a media key asks the player to do. `position` is the current position, needed for
/// relative seeks. Requests to open URIs, quit or change the volume are ignored.
#[cfg_attr(not(windows), allow(dead_code))]
fn command_for(event: &souvlaki_types::Event, position: Duration) -> Option<Command> {
    use souvlaki_types::{Direction, Event};
    let seek_by = |direction: &Direction, step: Duration| match direction {
        Direction::Forward => Command::Seek(position + step),
        Direction::Backward => Command::Seek(position.saturating_sub(step)),
    };
    Some(match event {
        Event::Play => Command::Resume,
        Event::Pause => Command::Pause,
        Event::Toggle => Command::Toggle,
        Event::Next => Command::Next,
        Event::Previous => Command::Previous,
        Event::Stop => Command::Stop,
        Event::SetPosition(to) => Command::Seek(*to),
        Event::Seek(direction) => seek_by(direction, SEEK_STEP),
        Event::SeekBy(direction, step) => seek_by(direction, *step),
        Event::Other => return None,
    })
}

/// The subset of souvlaki's event type that the mapping needs, so it can be tested on every
/// platform.
mod souvlaki_types {
    use std::time::Duration;

    pub enum Direction {
        Forward,
        Backward,
    }

    pub enum Event {
        Play,
        Pause,
        Toggle,
        Next,
        Previous,
        Stop,
        SetPosition(Duration),
        Seek(Direction),
        SeekBy(Direction, Duration),
        Other,
    }
}

#[cfg(windows)]
mod platform {
    use std::sync::{Mutex, PoisonError};
    use std::time::Duration;

    use souvlaki::{
        MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition,
        PlatformConfig, SeekDirection,
    };
    use spotless_storage::Library;
    use tauri::{AppHandle, Manager};

    use super::souvlaki_types::{Direction, Event};
    use crate::commands::AppState;
    use crate::ipc::{self, Status};

    pub struct MediaKeys {
        controls: Mutex<Controls>,
    }

    struct Controls {
        inner: MediaControls,
        shown: Option<(String, Option<u64>)>,
    }

    fn convert(event: MediaControlEvent) -> Event {
        let direction = |direction| match direction {
            SeekDirection::Forward => Direction::Forward,
            SeekDirection::Backward => Direction::Backward,
        };
        match event {
            MediaControlEvent::Play => Event::Play,
            MediaControlEvent::Pause => Event::Pause,
            MediaControlEvent::Toggle => Event::Toggle,
            MediaControlEvent::Next => Event::Next,
            MediaControlEvent::Previous => Event::Previous,
            MediaControlEvent::Stop => Event::Stop,
            MediaControlEvent::SetPosition(MediaPosition(to)) => Event::SetPosition(to),
            MediaControlEvent::Seek(to) => Event::Seek(direction(to)),
            MediaControlEvent::SeekBy(to, step) => Event::SeekBy(direction(to), step),
            _ => Event::Other,
        }
    }

    impl MediaKeys {
        /// Attaches to the main window. Returns `None`, after logging why, when the system
        /// media controls are not available.
        pub fn create(app: &AppHandle) -> Option<Self> {
            let attach = || -> Result<MediaControls, String> {
                let window = app
                    .get_webview_window("main")
                    .ok_or("the main window is missing")?;
                let hwnd = window.hwnd().map_err(|error| error.to_string())?;
                let mut controls = MediaControls::new(PlatformConfig {
                    display_name: "Spotless",
                    dbus_name: "spotless",
                    hwnd: Some(hwnd.0),
                })
                .map_err(|error| error.to_string())?;
                let app = app.clone();
                controls
                    .attach(move |event| {
                        let Some(state) = app.try_state::<AppState>() else {
                            return;
                        };
                        let position = state.position();
                        if let Some(command) = super::command_for(&convert(event), position) {
                            let _ = state.send(command);
                        }
                    })
                    .map_err(|error| error.to_string())?;
                Ok(controls)
            };
            match attach() {
                Ok(inner) => Some(Self {
                    controls: Mutex::new(Controls { inner, shown: None }),
                }),
                Err(error) => {
                    eprintln!("media keys are unavailable: {error}");
                    None
                }
            }
        }

        /// Shows the current track and playback status in the system overlay.
        pub fn update(&self, state: &ipc::State, position: Duration, library: Option<&Library>) {
            let mut controls = self.controls.lock().unwrap_or_else(PoisonError::into_inner);
            let shown = state
                .current
                .as_ref()
                .map(|entry| (entry.track_id.clone(), state.duration_ms));
            if shown != controls.shown {
                let track = state
                    .current
                    .as_ref()
                    .and_then(|entry| entry.track_id.parse().ok())
                    .and_then(|id| library?.track(id).ok().flatten());
                let artists = track
                    .as_ref()
                    .map(|track| track.artists.join(", "))
                    .unwrap_or_default();
                // souvlaki only writes the fields that are set, so empty values clear what the
                // previous track left.
                let metadata = MediaMetadata {
                    title: Some(track.as_ref().map_or("", |track| track.title.as_str())),
                    artist: Some(artists.as_str()),
                    album: Some(
                        track
                            .as_ref()
                            .and_then(|track| track.album.as_ref())
                            .map_or("", |album| album.title.as_str()),
                    ),
                    cover_url: None,
                    duration: state.duration_ms.map(Duration::from_millis),
                };
                let _ = controls.inner.set_metadata(metadata);
                controls.shown = shown;
            }
            let progress = Some(MediaPosition(position));
            let playback = match state.status {
                Status::Playing => MediaPlayback::Playing { progress },
                Status::Paused => MediaPlayback::Paused { progress },
                Status::Stopped => MediaPlayback::Stopped,
            };
            let _ = controls.inner.set_playback(playback);
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::time::Duration;

    use spotless_storage::Library;
    use tauri::AppHandle;

    use crate::ipc;

    pub struct MediaKeys;

    impl MediaKeys {
        pub fn create(_app: &AppHandle) -> Option<Self> {
            None
        }

        pub fn update(&self, _state: &ipc::State, _position: Duration, _library: Option<&Library>) {
        }
    }
}

pub use platform::MediaKeys;

#[cfg(test)]
mod tests {
    use super::souvlaki_types::{Direction, Event};
    use super::*;

    #[test]
    fn media_keys_map_to_player_commands() {
        let at = Duration::from_secs(30);
        assert_eq!(command_for(&Event::Toggle, at), Some(Command::Toggle));
        assert_eq!(command_for(&Event::Play, at), Some(Command::Resume));
        assert_eq!(command_for(&Event::Next, at), Some(Command::Next));
        assert_eq!(
            command_for(&Event::SetPosition(Duration::from_secs(5)), at),
            Some(Command::Seek(Duration::from_secs(5)))
        );
        assert_eq!(
            command_for(&Event::Seek(Direction::Forward), at),
            Some(Command::Seek(Duration::from_secs(40)))
        );
        assert_eq!(
            command_for(
                &Event::SeekBy(Direction::Backward, Duration::from_secs(60)),
                at
            ),
            Some(Command::Seek(Duration::ZERO))
        );
        assert_eq!(command_for(&Event::Other, at), None);
    }
}
