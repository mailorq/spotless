// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands the webview may call. Each one is also listed in `build.rs` and granted in
//! `capabilities/default.json`; anything not granted is rejected by Tauri.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use spotless_application::listening::Listening;
use spotless_application::location::{Location, SharedLibrary};
use spotless_audio::{Command, EntryId, Player, nearest_position, queue_window};
use spotless_core::{AlbumId, ArtistId, TrackId};
use spotless_storage::Library;
use tauri::{AppHandle, Manager, State};

use crate::import::Imports;
use crate::ipc::{
    self, AlbumItem, ArtistItem, CommandError, Group, Groups, ListSource, ListStart, Repeat,
    Snapshot, TrackDetails, TrackSummary,
};
use crate::journal;
use crate::slot::Slot;
use crate::tools::Tools;

/// How long the exit waits for the engine thread before it gives up on it.
const PLAYER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
/// How long the exit waits for the listening state to reach the disk.
const LISTENING_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);
/// How long the exit waits for a running import to stop its processes.
const IMPORT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

pub struct AppState {
    player: Mutex<Option<Player>>,
    /// Counts the requests to play something else, see `play`.
    plays: AtomicU64,
    pub library: Arc<SharedLibrary>,
    pub location: Location,
    pub snapshot: Arc<Mutex<Snapshot>>,
    pub imports: Imports,
    pub tools: Tools,
    /// The download of an update; one at a time.
    pub updating: Slot,
    listening: Listening,
}

impl AppState {
    pub fn new(
        player: Option<Player>,
        library: Arc<SharedLibrary>,
        location: Location,
        snapshot: Arc<Mutex<Snapshot>>,
        imports: Imports,
        tools: Tools,
        listening: Listening,
    ) -> Self {
        Self {
            player: Mutex::new(player),
            plays: AtomicU64::new(0),
            library,
            location,
            snapshot,
            imports,
            tools,
            updating: Slot::default(),
            listening,
        }
    }

    /// Makes `library` the library of this process and lets import use it.
    pub(crate) fn bind(&self, library: Library) -> Result<(), CommandError> {
        let library = Arc::new(library);
        self.library.set(Arc::clone(&library))?;
        // Fails while ffmpeg is not found; import asks again.
        let _ = self.imports.ingest(&library);
        self.resume_listening(&library);
        Ok(())
    }

    /// Puts back the queue of the last run of this library, paused where it was left.
    fn resume_listening(&self, library: &Library) {
        if let Some(kept) = self.listening.attach(library.root()) {
            // Without a player there is nothing to resume, and the window says so.
            let _ = self.send(Command::Restore {
                contents: kept.contents,
                cursor: kept.cursor,
                repeat: kept.repeat.into(),
                position: kept.position,
                duration: kept.duration,
            });
        }
    }

    /// The updater ends the process without the events of an exit, so the listening state is
    /// written first. Nothing is stopped: the installer may still fail to start.
    #[cfg(windows)]
    pub fn before_update(&self) {
        if !self.listening.flush(LISTENING_SHUTDOWN_TIMEOUT) {
            journal::warn("the listening state was not written in time");
        }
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

    /// The last position the engine reported, for the system media overlay.
    #[cfg(windows)]
    pub(crate) fn position(&self) -> Duration {
        let snapshot = self.snapshot.lock().unwrap_or_else(PoisonError::into_inner);
        Duration::from_millis(snapshot.position.map_or(0, |position| position.position_ms))
    }

    /// Stops playback and writes the library's write-ahead log into its database file. The
    /// event loop ends the process without running destructors, so the managed state is never
    /// dropped and this has to run from the exit event.
    pub(crate) fn shutdown(&self) {
        // A download that goes on would end in an installer that starts the application again.
        // It holds the two slots waited for below, so it is cancelled first.
        self.updating.cancel();
        // Waited for, so that it removes its partial files.
        if !self.tools.running.stop(IMPORT_SHUTDOWN_TIMEOUT) {
            journal::warn("the installation of ffmpeg did not stop in time");
        }
        if !self.imports.stop(IMPORT_SHUTDOWN_TIMEOUT) {
            journal::warn("the import did not stop in time");
        }
        let player = self
            .player
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(mut player) = player
            && !player.shutdown(PLAYER_SHUTDOWN_TIMEOUT)
        {
            journal::warn("the player did not stop in time");
        }
        // After the player, so that its last events are in.
        if !self.listening.stop(LISTENING_SHUTDOWN_TIMEOUT) {
            journal::warn("the listening state was not written in time");
        }
        if let Some(library) = self.library.opened()
            && let Err(error) = library.checkpoint()
        {
            journal::failed("the library could not be checkpointed", &error);
        }
    }
}

/// Runs `work` on a thread that may wait. `lost` is the answer when it panicked.
pub async fn blocking<T: Send + 'static>(
    app: &AppHandle,
    lost: CommandError,
    work: impl FnOnce(&AppState) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || work(&app.state::<AppState>()))
        .await
        .unwrap_or(Err(lost))
}

#[tauri::command]
pub fn player_snapshot(state: State<'_, AppState>) -> Snapshot {
    state
        .snapshot
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

#[tauri::command]
pub fn player_play_tracks(
    state: State<'_, AppState>,
    track_ids: Vec<String>,
    start: usize,
) -> Result<(), CommandError> {
    let request = state.begin_play();
    let tracks = ipc::track_ids(&track_ids)?;
    if start >= tracks.len() {
        return Err(CommandError::InvalidInput);
    }
    state.play(request, tracks, Some(start))
}

/// Plays a whole list, whatever part of it the window has loaded. Runs on the async runtime,
/// like `library_tracks`.
#[tauri::command(async)]
pub fn player_play_list(
    state: State<'_, AppState>,
    source: ListSource,
    from: Option<ListStart>,
) -> Result<(), CommandError> {
    let request = state.begin_play();
    let (tracks, start) = list_to_play(library(&state)?, &source, from.as_ref())?;
    state.play(request, tracks, start)
}

/// The part of the list that fits into the queue and the index to start at, if a row was chosen.
fn list_to_play(
    library: &Library,
    source: &ListSource,
    from: Option<&ListStart>,
) -> Result<(Vec<TrackId>, Option<usize>), CommandError> {
    let tracks = library
        .track_ids(ipc::track_list(source)?)
        .map_err(|error| ipc::playlist_error(&error))?;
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

#[tauri::command]
pub fn player_pause(state: State<'_, AppState>) -> Result<(), CommandError> {
    state.send(Command::Pause)
}

#[tauri::command]
pub fn player_resume(state: State<'_, AppState>) -> Result<(), CommandError> {
    state.send(Command::Resume)
}

#[tauri::command]
pub fn player_toggle(state: State<'_, AppState>) -> Result<(), CommandError> {
    state.send(Command::Toggle)
}

#[tauri::command]
pub fn player_stop(state: State<'_, AppState>) -> Result<(), CommandError> {
    state.send(Command::Stop)
}

#[tauri::command]
pub fn player_next(state: State<'_, AppState>) -> Result<(), CommandError> {
    state.send(Command::Next)
}

#[tauri::command]
pub fn player_previous(state: State<'_, AppState>) -> Result<(), CommandError> {
    state.send(Command::Previous)
}

#[tauri::command]
pub fn player_seek(state: State<'_, AppState>, position_ms: u64) -> Result<(), CommandError> {
    state.send(Command::Seek(Duration::from_millis(position_ms)))
}

#[tauri::command]
pub fn player_set_volume(state: State<'_, AppState>, level: f32) -> Result<(), CommandError> {
    state.send(Command::SetVolume(ipc::volume(level)?))
}

#[tauri::command]
pub fn player_set_repeat(state: State<'_, AppState>, repeat: Repeat) -> Result<(), CommandError> {
    state.send(Command::SetRepeat(repeat.into()))
}

#[tauri::command]
pub fn player_set_shuffle(state: State<'_, AppState>, on: bool) -> Result<(), CommandError> {
    state.send(Command::SetShuffle(on))
}

#[tauri::command]
pub fn player_enqueue(
    state: State<'_, AppState>,
    track_ids: Vec<String>,
) -> Result<(), CommandError> {
    state.send(Command::Enqueue(ipc::track_ids(&track_ids)?))
}

#[tauri::command]
pub fn player_play_next(
    state: State<'_, AppState>,
    track_ids: Vec<String>,
) -> Result<(), CommandError> {
    state.send(Command::PlayNext(ipc::track_ids(&track_ids)?))
}

#[tauri::command]
pub fn player_remove(state: State<'_, AppState>, entry_id: u64) -> Result<(), CommandError> {
    state.send(Command::Remove(EntryId::from_raw(entry_id)))
}

#[tauri::command]
pub fn player_move(
    state: State<'_, AppState>,
    entry_id: u64,
    to: usize,
) -> Result<(), CommandError> {
    state.send(Command::Move {
        entry: EntryId::from_raw(entry_id),
        to,
    })
}

#[tauri::command]
pub fn player_clear(state: State<'_, AppState>) -> Result<(), CommandError> {
    state.send(Command::Clear)
}

/// Runs on the async runtime, so a slow disk never blocks the window.
#[tauri::command(async)]
pub fn library_tracks(
    state: State<'_, AppState>,
    limit: u32,
    offset: u32,
) -> Result<Vec<TrackSummary>, CommandError> {
    let limit = ipc::page(limit)?;
    let tracks = library(&state)?
        .tracks(limit, offset)
        .map_err(journal::unanswered)?;
    Ok(tracks.iter().map(ipc::track_summary).collect())
}

/// Runs on the async runtime, like `library_tracks`.
#[tauri::command(async)]
pub fn library_tracks_by_id(
    state: State<'_, AppState>,
    track_ids: Vec<String>,
) -> Result<Vec<TrackSummary>, CommandError> {
    tracks_by_id(library(&state)?, &track_ids)
}

fn tracks_by_id(library: &Library, ids: &[String]) -> Result<Vec<TrackSummary>, CommandError> {
    let tracks = library
        .tracks_by_id(&ipc::page_of_ids(ids)?)
        .map_err(journal::unanswered)?;
    Ok(tracks.iter().map(ipc::track_summary).collect())
}

fn send_to(player: Option<&Player>, command: Command) -> Result<(), CommandError> {
    match player {
        Some(player) if player.send(command) => Ok(()),
        _ => Err(CommandError::PlayerUnavailable),
    }
}

pub(crate) fn library(state: &AppState) -> Result<&Library, CommandError> {
    state.library.get().map(Arc::as_ref)
}

/// Runs on the async runtime, like `library_tracks`.
#[tauri::command(async)]
pub fn library_albums(
    state: State<'_, AppState>,
    limit: u32,
    offset: u32,
) -> Result<Vec<AlbumItem>, CommandError> {
    let albums = library(&state)?
        .albums(ipc::page(limit)?, offset)
        .map_err(journal::unanswered)?;
    Ok(albums.iter().map(ipc::album_item).collect())
}

/// Runs on the async runtime, like `library_tracks`.
#[tauri::command(async)]
pub fn library_artists(
    state: State<'_, AppState>,
    limit: u32,
    offset: u32,
) -> Result<Vec<ArtistItem>, CommandError> {
    let artists = library(&state)?
        .artists(ipc::page(limit)?, offset)
        .map_err(journal::unanswered)?;
    Ok(artists.iter().map(ipc::artist_item).collect())
}

/// Runs on the async runtime, like `library_tracks`.
#[tauri::command(async)]
pub fn library_album_tracks(
    state: State<'_, AppState>,
    album: String,
    limit: u32,
    offset: u32,
) -> Result<Vec<TrackSummary>, CommandError> {
    let album: AlbumId = album.parse().map_err(|_| CommandError::InvalidInput)?;
    let tracks = library(&state)?
        .album_tracks(album, ipc::page(limit)?, offset)
        .map_err(journal::unanswered)?;
    Ok(tracks.iter().map(ipc::track_summary).collect())
}

/// Runs on the async runtime, like `library_tracks`.
#[tauri::command(async)]
pub fn library_artist_tracks(
    state: State<'_, AppState>,
    artist: String,
    limit: u32,
    offset: u32,
) -> Result<Vec<TrackSummary>, CommandError> {
    let artist: ArtistId = artist.parse().map_err(|_| CommandError::InvalidInput)?;
    let tracks = library(&state)?
        .artist_tracks(artist, ipc::page(limit)?, offset)
        .map_err(journal::unanswered)?;
    Ok(tracks.iter().map(ipc::track_summary).collect())
}

/// Runs on the async runtime, like `library_tracks`.
#[tauri::command(async)]
pub fn library_groups(state: State<'_, AppState>) -> Result<Groups, CommandError> {
    let tracks = library(&state)?
        .ungrouped_tracks()
        .map_err(journal::unanswered)?;
    Ok(tracks.into())
}

/// Runs on the async runtime, like `library_tracks`.
#[tauri::command(async)]
pub fn library_group_tracks(
    state: State<'_, AppState>,
    group: Group,
    limit: u32,
    offset: u32,
) -> Result<Vec<TrackSummary>, CommandError> {
    let limit = ipc::page(limit)?;
    let library = library(&state)?;
    let tracks = match group {
        Group::NoAlbum => library.tracks_without_album(limit, offset),
        Group::NoArtist => library.tracks_without_artist(limit, offset),
    };
    let tracks = tracks.map_err(journal::unanswered)?;
    Ok(tracks.iter().map(ipc::track_summary).collect())
}

/// Runs on the async runtime, like `library_tracks`.
#[tauri::command(async)]
pub fn library_track_details(
    state: State<'_, AppState>,
    track: String,
) -> Result<TrackDetails, CommandError> {
    let track: TrackId = track.parse().map_err(|_| CommandError::InvalidInput)?;
    let track = library(&state)?.track(track).map_err(journal::unanswered)?;
    track
        .as_ref()
        .map(ipc::track_details)
        .ok_or(CommandError::ListChanged)
}

#[cfg(test)]
mod tests {
    use spotless_core::{AudioContainer, AudioProperties, NewTrack};

    use super::*;

    fn import(library: &Library, title: &str) -> TrackId {
        let track = NewTrack {
            title: title.into(),
            artists: Vec::new(),
            album: None,
            track_number: None,
            disc_number: None,
            duration_ms: None,
            cover: None,
            audio: AudioProperties {
                container: AudioContainer::Flac,
                codec: "flac".into(),
                bitrate_kbps: None,
                sample_rate_hz: None,
                channels: None,
                lossless: true,
            },
        };
        library
            .import(&mut title.as_bytes(), &track)
            .unwrap()
            .track_id
    }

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
    fn tracks_are_named_by_id_up_to_one_page_of_them() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();
        let [a, b] = ["A", "B"].map(|title| import(&library, title).to_string());
        let gone = TrackId::generate().to_string();
        let titles = |ids: &[String]| {
            tracks_by_id(&library, ids)
                .map(|tracks| tracks.into_iter().map(|track| track.title).collect())
        };

        assert_eq!(
            titles(&[b, gone.clone(), a]),
            Ok(vec!["B".to_owned(), "A".to_owned()])
        );
        assert_eq!(
            titles(&["../a".to_owned()]),
            Err(CommandError::InvalidInput)
        );
        let page = ipc::MAX_PAGE as usize;
        assert_eq!(titles(&vec![gone.clone(); page]), Ok(Vec::new()));
        assert_eq!(
            titles(&vec![gone; page + 1]),
            Err(CommandError::InvalidInput)
        );
    }

    #[test]
    fn a_list_that_was_slow_to_read_does_not_replace_a_later_choice() {
        let state = AppState::new(
            None,
            Arc::new(SharedLibrary::default()),
            Location::new(None),
            Arc::new(Mutex::new(Snapshot::default())),
            Imports::new(),
            Tools::new(None),
            Listening::start(None),
        );
        let slow = state.begin_play();
        let later = state.begin_play();
        // Without a player every command that is really sent is refused.
        assert_eq!(state.play(slow, Vec::new(), None), Ok(()));
        assert_eq!(
            state.play(later, Vec::new(), None),
            Err(CommandError::PlayerUnavailable)
        );
    }
}
