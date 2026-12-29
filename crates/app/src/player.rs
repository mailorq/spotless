// SPDX-License-Identifier: GPL-3.0-or-later
//! What the interface asks the player to do and what it hears from it.
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use spotless_audio::{
    Command, EntryId, Event as PlayerEvent, OnEvent, Player, ResolveTrack, nearest_position,
    queue_window,
};
use spotless_core::{PlaybackStatus, TrackId};
use spotless_storage::{Library, StorageError};

use crate::app::App;
use crate::journal;
use crate::listening::{Change, Listening};
use crate::location::SharedLibrary;
use crate::media::{self, MediaKey, Overlay};
use crate::shell::{Event, Shell};
use crate::view::{self, CommandError, ListSource, ListStart, Repeat, Snapshot};

impl App {
    /// The latest of each event, for an interface that began to listen later.
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn play_tracks(&self, track_ids: &[String], start: usize) -> Result<(), CommandError> {
        let request = self.begin_play();
        let tracks = view::track_ids(track_ids)?;
        if start >= tracks.len() {
            return Err(CommandError::InvalidInput);
        }
        self.play(request, tracks, Some(start))
    }

    /// Plays a whole list, whatever part of it the interface has loaded.
    pub fn play_list(
        &self,
        source: &ListSource,
        from: Option<&ListStart>,
    ) -> Result<(), CommandError> {
        let request = self.begin_play();
        let (tracks, start) = list_to_play(self.library()?, source, from)?;
        self.play(request, tracks, start)
    }

    pub fn pause(&self) -> Result<(), CommandError> {
        self.send(Command::Pause)
    }

    pub fn resume(&self) -> Result<(), CommandError> {
        self.send(Command::Resume)
    }

    pub fn toggle(&self) -> Result<(), CommandError> {
        self.send(Command::Toggle)
    }

    pub fn stop(&self) -> Result<(), CommandError> {
        self.send(Command::Stop)
    }

    pub fn next(&self) -> Result<(), CommandError> {
        self.send(Command::Next)
    }

    pub fn previous(&self) -> Result<(), CommandError> {
        self.send(Command::Previous)
    }

    pub fn seek(&self, position_ms: u64) -> Result<(), CommandError> {
        self.send(Command::Seek(Duration::from_millis(position_ms)))
    }

    pub fn set_volume(&self, level: f32) -> Result<(), CommandError> {
        self.send(Command::SetVolume(view::volume(level)?))
    }

    pub fn set_repeat(&self, repeat: Repeat) -> Result<(), CommandError> {
        self.send(Command::SetRepeat(repeat.into()))
    }

    pub fn set_shuffle(&self, on: bool) -> Result<(), CommandError> {
        self.send(Command::SetShuffle(on))
    }

    pub fn enqueue(&self, track_ids: &[String]) -> Result<(), CommandError> {
        self.send(Command::Enqueue(view::track_ids(track_ids)?))
    }

    pub fn play_next(&self, track_ids: &[String]) -> Result<(), CommandError> {
        self.send(Command::PlayNext(view::track_ids(track_ids)?))
    }

    pub fn remove_entry(&self, entry_id: u64) -> Result<(), CommandError> {
        self.send(Command::Remove(EntryId::from_raw(entry_id)))
    }

    pub fn move_entry(&self, entry_id: u64, to: usize) -> Result<(), CommandError> {
        self.send(Command::Move {
            entry: EntryId::from_raw(entry_id),
            to,
        })
    }

    pub fn clear_queue(&self) -> Result<(), CommandError> {
        self.send(Command::Clear)
    }

    /// Does what the system asked for with a media key.
    pub fn press(&self, key: MediaKey) {
        let position = {
            let snapshot = self.snapshot.lock().unwrap_or_else(PoisonError::into_inner);
            Duration::from_millis(snapshot.position.map_or(0, |position| position.position_ms))
        };
        let _ = self.send(media::command_for(key, position));
    }

    pub(crate) fn send(&self, command: Command) -> Result<(), CommandError> {
        let player = self.player.lock().unwrap_or_else(PoisonError::into_inner);
        send_to(player.as_ref(), command)
    }

    fn begin_play(&self) -> u64 {
        self.plays.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Plays the tracks unless something else was asked for since `request` began: reading a
    /// long list takes a while, and it must not replace what the user chose after it.
    fn play(
        &self,
        request: u64,
        tracks: Vec<TrackId>,
        start: Option<usize>,
    ) -> Result<(), CommandError> {
        // Compared under the lock, so a later request always sends after this one.
        let player = self.player.lock().unwrap_or_else(PoisonError::into_inner);
        if self.plays.load(Ordering::SeqCst) != request {
            return Ok(());
        }
        send_to(player.as_ref(), Command::PlayTracks { tracks, start })
    }
}

fn send_to(player: Option<&Player>, command: Command) -> Result<(), CommandError> {
    match player {
        Some(player) if player.send(command) => Ok(()),
        _ => Err(CommandError::PlayerUnavailable),
    }
}

/// The part of the list that fits into the queue and the index to start at, if a row was chosen.
fn list_to_play(
    library: &Library,
    source: &ListSource,
    from: Option<&ListStart>,
) -> Result<(Vec<TrackId>, Option<usize>), CommandError> {
    let tracks = library
        .track_ids(view::track_list(source)?)
        .map_err(|error| view::playlist_error(&error))?;
    let chosen = match from {
        Some(from) => {
            let track = from
                .track_id
                .parse()
                .map_err(|_| CommandError::InvalidInput)?;
            Some(nearest_position(&tracks, track, from.position).ok_or(CommandError::ListChanged)?)
        }
        None if tracks.is_empty() => return Err(CommandError::ListChanged),
        None => None,
    };
    let (window, start) = queue_window(&tracks, chosen.unwrap_or(0));
    Ok((window.to_vec(), chosen.map(|_| start)))
}

/// Where the engine finds the file of a track.
pub(crate) fn resolver(library: Arc<SharedLibrary>) -> ResolveTrack {
    Box::new(move |id| {
        let unread = |error: &StorageError| {
            journal::failed("a track to play could not be looked up", error);
        };
        let library = library.opened()?;
        let track = library.track(id).inspect_err(unread).ok()??;
        let path = library.track_path(id).inspect_err(unread).ok()??;
        Some((path, track.audio.container))
    })
}

/// The position to show for `state` in the system overlay. The last reported position belongs
/// to the previous entry until the engine reports one for the new entry.
fn overlay_position(latest: &Snapshot, state: &view::State) -> u64 {
    let same_entry =
        latest.state.as_ref().map(|previous| &previous.current) == Some(&state.current);
    match latest.position {
        Some(position) if same_entry => position.position_ms,
        _ => 0,
    }
}

/// Forwards engine events to the shell and the system media overlay, and keeps the latest of
/// each for `App::snapshot`.
pub(crate) fn forwarder(
    shell: Arc<dyn Shell>,
    snapshot: Arc<Mutex<Snapshot>>,
    mut overlay: Option<Overlay>,
    library: Arc<SharedLibrary>,
    listening: Listening,
) -> OnEvent {
    Box::new(move |event| {
        let mut latest = snapshot.lock().unwrap_or_else(PoisonError::into_inner);
        match event {
            PlayerEvent::State(state) => {
                listening.note(Change::State {
                    repeat: state.repeat.into(),
                    playing: state.status == PlaybackStatus::Playing,
                });
                let state = view::state(&state);
                let position = overlay_position(&latest, &state);
                latest.state = Some(state.clone());
                // A media key reads the snapshot too; never call into the system media controls
                // while holding it.
                drop(latest);
                if let Some(overlay) = &mut overlay {
                    overlay.update(
                        &state,
                        Duration::from_millis(position),
                        library.opened().map(Arc::as_ref),
                    );
                }
                shell.tell(Event::State(state));
            }
            PlayerEvent::Contents(contents) => listening.note(Change::Contents(contents)),
            PlayerEvent::Queue(queue) => {
                listening.note(Change::Current {
                    cursor: queue.cursor,
                    entry: queue.current.map(|entry| entry.id),
                });
                let queue = view::queue(&queue);
                latest.queue = Some(queue.clone());
                drop(latest);
                shell.tell(Event::Queue(queue));
            }
            PlayerEvent::Position { position, duration } => {
                let position = view::Position {
                    position_ms: view::millis(position),
                    duration_ms: duration.map(view::millis),
                };
                listening.note(Change::Position {
                    position_ms: position.position_ms,
                    duration_ms: position.duration_ms,
                });
                latest.position = Some(position);
                // As for the state.
                drop(latest);
                if let Some(overlay) = &mut overlay {
                    overlay.sync_position(Duration::from_millis(position.position_ms));
                }
                shell.tell(Event::Position(position));
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::tests::import;

    #[test]
    fn a_playlist_plays_from_the_row_the_window_shows() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();
        let [a, b, c] = ["A", "B", "C"].map(|title| import(&library, title));
        let playlist = library.create_playlist("Mix", &[a, b, a]).unwrap();
        let source = ListSource::Playlist {
            id: playlist.id.to_string(),
        };
        let from = |position, track: TrackId| ListStart {
            position,
            track_id: track.to_string(),
        };
        let play = |from: Option<ListStart>| list_to_play(&library, &source, from.as_ref());

        assert_eq!(play(None), Ok((vec![a, b, a], None)));
        assert_eq!(play(Some(from(2, a))), Ok((vec![a, b, a], Some(2))));
        assert_eq!(play(Some(from(0, b))), Ok((vec![a, b, a], Some(1))));
        assert_eq!(play(Some(from(0, c))), Err(CommandError::ListChanged));
        assert_eq!(
            list_to_play(&library, &ListSource::All, Some(&from(9, c))),
            Ok((vec![a, b, c], Some(2)))
        );

        library.delete_playlist(playlist.id).unwrap();
        assert_eq!(play(None), Err(CommandError::PlaylistMissing));
        let empty = library.create_playlist("Empty", &[]).unwrap();
        let source = ListSource::Playlist {
            id: empty.id.to_string(),
        };
        assert_eq!(
            list_to_play(&library, &source, None),
            Err(CommandError::ListChanged)
        );
    }

    #[test]
    fn a_list_that_was_slow_to_read_does_not_replace_a_later_choice() {
        let app = App::without_player();
        let slow = app.begin_play();
        let later = app.begin_play();
        // Without a player every command that is really sent is refused.
        assert_eq!(app.play(slow, Vec::new(), None), Ok(()));
        assert_eq!(
            app.play(later, Vec::new(), None),
            Err(CommandError::PlayerUnavailable)
        );
    }

    #[test]
    fn the_overlay_position_restarts_with_a_new_entry() {
        let entry = |id: u64| view::Entry {
            entry_id: id,
            track_id: format!("t{id}"),
        };
        let state = |current: Option<view::Entry>| view::State {
            status: view::Status::Playing,
            current,
            duration_ms: Some(1_000),
            volume: 0.5,
            repeat: view::Repeat::Off,
            shuffle: false,
            error: None,
        };
        let latest = Snapshot {
            state: Some(state(Some(entry(1)))),
            queue: None,
            position: Some(view::Position {
                position_ms: 700,
                duration_ms: Some(1_000),
            }),
        };
        assert_eq!(overlay_position(&latest, &state(Some(entry(1)))), 700);
        assert_eq!(overlay_position(&latest, &state(Some(entry(2)))), 0);
        assert_eq!(overlay_position(&latest, &state(None)), 0);
        assert_eq!(
            overlay_position(&Snapshot::default(), &state(Some(entry(1)))),
            0
        );
    }
}
