// SPDX-License-Identifier: GPL-3.0-or-later
//! Binds the media keys and the media overlay of the system (docs/decisions/media-controls.md).
//! Windows only for now; elsewhere playback works without them.
use spotless_application::media::MediaControls;
use tauri::AppHandle;

#[cfg(not(windows))]
pub fn attach(_app: &AppHandle) -> Option<Box<dyn MediaControls>> {
    None
}

/// Attaches to the main window. Returns `None`, after logging why, when the system media controls
/// are not available.
#[cfg(windows)]
pub fn attach(app: &AppHandle) -> Option<Box<dyn MediaControls>> {
    match windows::Controls::attach(app) {
        Ok(controls) => Some(Box::new(controls)),
        Err(error) => {
            // The window and the media controls name system errors only, no path.
            crate::journal::warn(&format!("media keys are unavailable: {error}"));
            None
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    use souvlaki::{
        MediaControlEvent, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
        SeekDirection,
    };
    use spotless_application::App;
    use spotless_application::media::{Direction, MediaControls, MediaKey, MediaTrack};
    use spotless_application::view::Status;
    use tauri::{AppHandle, Manager};

    /// A resource of the application (`tauri.conf.json`).
    const NO_COVER: &str = "icon.png";

    pub struct Controls {
        inner: souvlaki::MediaControls,
        /// Shown for a track without a cover.
        no_cover: Option<PathBuf>,
    }

    /// Requests to open URIs, quit or change the volume are ignored.
    fn key(event: MediaControlEvent) -> Option<MediaKey> {
        let direction = |direction| match direction {
            SeekDirection::Forward => Direction::Forward,
            SeekDirection::Backward => Direction::Backward,
        };
        Some(match event {
            MediaControlEvent::Play => MediaKey::Play,
            MediaControlEvent::Pause => MediaKey::Pause,
            MediaControlEvent::Toggle => MediaKey::Toggle,
            MediaControlEvent::Next => MediaKey::Next,
            MediaControlEvent::Previous => MediaKey::Previous,
            MediaControlEvent::Stop => MediaKey::Stop,
            MediaControlEvent::SetPosition(MediaPosition(to)) => MediaKey::SetPosition(to),
            MediaControlEvent::Seek(to) => MediaKey::Seek(direction(to)),
            MediaControlEvent::SeekBy(to, step) => MediaKey::SeekBy(direction(to), step),
            _ => return None,
        })
    }

    /// The address of a picture for the overlay, which opens neither the verbatim form of a path
    /// nor one with slashes.
    fn picture_url(path: &Path) -> Option<String> {
        let path = path.to_str()?;
        let plain = path.strip_prefix(r"\\?\").unwrap_or(path);
        Some(format!("file://{}", plain.replace('/', r"\")))
    }

    impl Controls {
        pub fn attach(app: &AppHandle) -> Result<Self, String> {
            let window = app
                .get_webview_window("main")
                .ok_or("the main window is missing")?;
            let hwnd = window.hwnd().map_err(|error| error.to_string())?;
            let mut inner = souvlaki::MediaControls::new(PlatformConfig {
                display_name: "Spotless",
                dbus_name: "spotless",
                hwnd: Some(hwnd.0),
            })
            .map_err(|error| error.to_string())?;
            let handle = app.clone();
            inner
                .attach(move |event| {
                    if let Some((app, key)) = handle.try_state::<Arc<App>>().zip(key(event)) {
                        app.press(key);
                    }
                })
                .map_err(|error| error.to_string())?;
            Ok(Self {
                inner,
                no_cover: app.path().resource_dir().ok().map(|dir| dir.join(NO_COVER)),
            })
        }
    }

    impl MediaControls for Controls {
        fn show_track(&mut self, track: &MediaTrack) {
            // The overlay keeps the picture of the previous track until it gets another, and takes
            // nothing new at all with one it cannot open.
            let pictures: Vec<String> = [track.cover.as_deref(), self.no_cover.as_deref()]
                .into_iter()
                .flatten()
                .filter_map(picture_url)
                .collect();
            let attempts = pictures.iter().map(|url| Some(url.as_str())).chain([None]);
            for cover_url in attempts {
                // souvlaki only writes the fields that are set, so empty values clear what the
                // previous track left.
                let metadata = MediaMetadata {
                    title: Some(&track.title),
                    artist: Some(&track.artists),
                    album: Some(&track.album),
                    cover_url,
                    duration: track.duration,
                };
                if self.inner.set_metadata(metadata).is_ok() {
                    break;
                }
            }
        }

        fn show_playback(&mut self, status: Status, position: Duration) {
            let progress = Some(MediaPosition(position));
            let playback = match status {
                Status::Playing => MediaPlayback::Playing { progress },
                Status::Paused => MediaPlayback::Paused { progress },
                Status::Stopped => MediaPlayback::Stopped,
            };
            let _ = self.inner.set_playback(playback);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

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
        fn only_requests_to_the_player_are_keys() {
            let to = Duration::from_secs(5);
            assert_eq!(key(MediaControlEvent::Toggle), Some(MediaKey::Toggle));
            assert_eq!(
                key(MediaControlEvent::SeekBy(SeekDirection::Backward, to)),
                Some(MediaKey::SeekBy(Direction::Backward, to))
            );
            for other in [
                MediaControlEvent::Quit,
                MediaControlEvent::Raise,
                MediaControlEvent::SetVolume(0.5),
                MediaControlEvent::OpenUri("file:///c:/a.mp3".into()),
            ] {
                assert_eq!(key(other), None);
            }
        }
    }
}
