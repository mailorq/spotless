// SPDX-License-Identifier: GPL-3.0-or-later
//! Media keys and the system media overlay (docs/decisions/media-controls.md). Windows only for now; elsewhere
//! playback works without them.
use std::path::Path;
use std::time::{Duration, Instant};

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

/// A position the system overlay was last told, and when.
#[derive(Clone, Copy)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Reported {
    position: Duration,
    at: Instant,
}

/// The overlay extrapolates a playing track by itself, so it only needs a new position when
/// the real one left the extrapolation: after a seek, a repeat or a restart.
const RESYNC_DRIFT: Duration = Duration::from_millis(1_500);

#[cfg_attr(not(windows), allow(dead_code))]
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

/// The address of a picture for the overlay, which opens neither the verbatim form of a path
/// nor one with slashes.
#[cfg_attr(not(windows), allow(dead_code))]
fn picture_url(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    let plain = path.strip_prefix(r"\\?\").unwrap_or(path);
    Some(format!("file://{}", plain.replace('/', r"\")))
}

/// The subset of souvlaki's event type that the mapping needs, so it can be tested on every
/// platform.
#[cfg_attr(not(windows), allow(dead_code))]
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
    use std::path::PathBuf;
    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use souvlaki::{
        MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition,
        PlatformConfig, SeekDirection,
    };
    use spotless_storage::{CoverSize, Library};
    use tauri::{AppHandle, Manager};

    use super::souvlaki_types::{Direction, Event};
    use crate::commands::AppState;
    use crate::ipc::{self, Status};

    /// A resource of the application (`tauri.conf.json`).
    const NO_COVER: &str = "icon.png";

    pub struct MediaKeys {
        controls: Mutex<Controls>,
        /// Shown for a track without a cover.
        no_cover: Option<PathBuf>,
    }

    struct Controls {
        inner: MediaControls,
        shown: Option<(String, Option<u64>)>,
        status: Status,
        reported: Option<super::Reported>,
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
                    controls: Mutex::new(Controls {
                        inner,
                        shown: None,
                        status: Status::Stopped,
                        reported: None,
                    }),
                    no_cover: app.path().resource_dir().ok().map(|dir| dir.join(NO_COVER)),
                }),
                Err(error) => {
                    // The window and the media controls name system errors only, no path.
                    crate::journal::warn(&format!("media keys are unavailable: {error}"));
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
                let cover = track
                    .as_ref()
                    .and_then(|track| track.cover)
                    .zip(library)
                    .and_then(|(cover, library)| library.cover_file(&cover, CoverSize::Full));
                // The overlay keeps the picture of the previous track until it gets another,
                // and takes nothing new at all with one it cannot open.
                let pictures: Vec<String> = [cover.as_deref(), self.no_cover.as_deref()]
                    .into_iter()
                    .flatten()
                    .filter_map(super::picture_url)
                    .collect();
                let attempts = pictures.iter().map(|url| Some(url.as_str())).chain([None]);
                for cover_url in attempts {
                    // souvlaki only writes the fields that are set, so empty values clear what
                    // the previous track left.
                    let metadata = MediaMetadata {
                        title: Some(track.as_ref().map_or("", |track| track.title.as_str())),
                        artist: Some(artists.as_str()),
                        album: Some(
                            track
                                .as_ref()
                                .and_then(|track| track.album.as_ref())
                                .map_or("", |album| album.title.as_str()),
                        ),
                        cover_url,
                        duration: state.duration_ms.map(Duration::from_millis),
                    };
                    if controls.inner.set_metadata(metadata).is_ok() {
                        break;
                    }
                }
                controls.shown = shown;
            }
            let progress = Some(MediaPosition(position));
            let playback = match state.status {
                Status::Playing => MediaPlayback::Playing { progress },
                Status::Paused => MediaPlayback::Paused { progress },
                Status::Stopped => MediaPlayback::Stopped,
            };
            let _ = controls.inner.set_playback(playback);
            controls.status = state.status;
            controls.reported = Some(super::Reported {
                position,
                at: Instant::now(),
            });
        }

        /// Tells the overlay a new position when the real one no longer matches what the
        /// overlay shows by itself.
        pub fn sync_position(&self, position: Duration) {
            let mut controls = self.controls.lock().unwrap_or_else(PoisonError::into_inner);
            let status = controls.status;
            if status == Status::Stopped {
                return;
            }
            let now = Instant::now();
            if !super::drifted(controls.reported, status == Status::Playing, position, now) {
                return;
            }
            let progress = Some(MediaPosition(position));
            let playback = match status {
                Status::Playing => MediaPlayback::Playing { progress },
                _ => MediaPlayback::Paused { progress },
            };
            let _ = controls.inner.set_playback(playback);
            controls.reported = Some(super::Reported { position, at: now });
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

        pub fn sync_position(&self, _position: Duration) {}
    }
}

pub use platform::MediaKeys;

#[cfg(test)]
mod tests {
    use super::souvlaki_types::{Direction, Event};
    use super::*;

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

    #[test]
    fn the_overlay_gets_plain_windows_paths() {
        for (path, expected) in [
            (r"D:\Music\covers\a.jpg", r"file://D:\Music\covers\a.jpg"),
            (r"\\?\D:\Music\a.jpg", r"file://D:\Music\a.jpg"),
            ("D:/Music/covers/a.jpg", r"file://D:\Music\covers\a.jpg"),
        ] {
            assert_eq!(picture_url(Path::new(path)).as_deref(), Some(expected));
        }
    }

    #[test]
    fn media_keys_map_to_player_commands() {
        let at = Duration::from_secs(30);
        assert_eq!(command_for(&Event::Toggle, at), Some(Command::Toggle));
        assert_eq!(command_for(&Event::Play, at), Some(Command::Resume));
        assert_eq!(command_for(&Event::Pause, at), Some(Command::Pause));
        assert_eq!(command_for(&Event::Next, at), Some(Command::Next));
        assert_eq!(command_for(&Event::Previous, at), Some(Command::Previous));
        assert_eq!(command_for(&Event::Stop, at), Some(Command::Stop));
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
