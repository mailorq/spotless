// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands the webview may call. Each one is also listed in `build.rs` and granted in
//! `capabilities/default.json`; anything not granted is rejected by Tauri.
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use spotless_audio::{Command, EntryId, Player};
use spotless_core::{AlbumId, ArtistId};
use spotless_storage::Library;
use tauri::State;

use crate::import::Imports;
use crate::ipc::{self, AlbumItem, ArtistItem, CommandError, Repeat, Snapshot, TrackSummary};
use crate::location::{Location, SharedLibrary};
use crate::tools::Tools;

/// How long the exit waits for the engine thread before it gives up on it.
const PLAYER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
/// How long the exit waits for a running import to stop its processes.
const IMPORT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

pub struct AppState {
    player: Mutex<Option<Player>>,
    pub library: Arc<SharedLibrary>,
    pub location: Location,
    pub snapshot: Arc<Mutex<Snapshot>>,
    pub imports: Imports,
    pub tools: Tools,
}

impl AppState {
    pub fn new(
        player: Option<Player>,
        library: Arc<SharedLibrary>,
        location: Location,
        snapshot: Arc<Mutex<Snapshot>>,
        imports: Imports,
        tools: Tools,
    ) -> Self {
        Self {
            player: Mutex::new(player),
            library,
            location,
            snapshot,
            imports,
            tools,
        }
    }

    /// Makes `library` the library of this process and lets import use it.
    pub(crate) fn bind(&self, library: Library) -> Result<(), CommandError> {
        let library = Arc::new(library);
        self.library.set(Arc::clone(&library))?;
        self.imports.attach(&library);
        Ok(())
    }

    pub(crate) fn send(&self, command: Command) -> Result<(), CommandError> {
        let player = self.player.lock().unwrap_or_else(PoisonError::into_inner);
        match player.as_ref() {
            Some(player) if player.send(command) => Ok(()),
            _ => Err(CommandError::PlayerUnavailable),
        }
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
        // Waited for, so that it removes its partial files.
        if !self.tools.running.stop(IMPORT_SHUTDOWN_TIMEOUT) {
            eprintln!("the installation of ffmpeg did not stop in time");
        }
        if !self.imports.stop(IMPORT_SHUTDOWN_TIMEOUT) {
            eprintln!("the import did not stop in time");
        }
        let player = self
            .player
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(mut player) = player
            && !player.shutdown(PLAYER_SHUTDOWN_TIMEOUT)
        {
            eprintln!("the player did not stop in time");
        }
        if let Some(library) = self.library.opened()
            && let Err(error) = library.checkpoint()
        {
            eprintln!("the library could not be checkpointed: {error}");
        }
    }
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
    let tracks = ipc::track_ids(&track_ids)?;
    if start >= tracks.len() {
        return Err(CommandError::InvalidInput);
    }
    state.send(Command::PlayTracks { tracks, start })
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
        .map_err(|_| CommandError::StorageFailed)?;
    Ok(tracks.iter().map(ipc::track_summary).collect())
}

fn library(state: &AppState) -> Result<&Library, CommandError> {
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
        .map_err(|_| CommandError::StorageFailed)?;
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
        .map_err(|_| CommandError::StorageFailed)?;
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
        .map_err(|_| CommandError::StorageFailed)?;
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
        .map_err(|_| CommandError::StorageFailed)?;
    Ok(tracks.iter().map(ipc::track_summary).collect())
}
