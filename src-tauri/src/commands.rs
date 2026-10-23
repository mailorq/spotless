// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands the webview may call. Each one is also listed in `build.rs` and granted in
//! `capabilities/default.json`; anything not granted is rejected by Tauri.
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use spotless_audio::{Command, EntryId, Player};
use spotless_storage::Library;
use tauri::State;

use crate::ipc::{self, CommandError, Repeat, Snapshot, TrackSummary};

/// How long the exit waits for the engine thread before it gives up on it.
const PLAYER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

pub struct AppState {
    player: Mutex<Option<Player>>,
    /// The reason is the code the webview shows when the library could not be opened.
    pub library: Result<Arc<Library>, CommandError>,
    pub snapshot: Arc<Mutex<Snapshot>>,
}

impl AppState {
    pub fn new(
        player: Option<Player>,
        library: Result<Arc<Library>, CommandError>,
        snapshot: Arc<Mutex<Snapshot>>,
    ) -> Self {
        Self {
            player: Mutex::new(player),
            library,
            snapshot,
        }
    }

    pub(crate) fn send(&self, command: Command) -> Result<(), CommandError> {
        let player = self.player.lock().unwrap_or_else(PoisonError::into_inner);
        match player.as_ref() {
            Some(player) if player.send(command) => Ok(()),
            _ => Err(CommandError::PlayerUnavailable),
        }
    }

    /// The last position the engine reported.
    pub(crate) fn position(&self) -> Duration {
        let snapshot = self.snapshot.lock().unwrap_or_else(PoisonError::into_inner);
        Duration::from_millis(snapshot.position.map_or(0, |position| position.position_ms))
    }

    /// Stops playback and writes the library's write-ahead log into its database file. The
    /// event loop ends the process without running destructors, so the managed state is never
    /// dropped and this has to run from the exit event.
    pub(crate) fn shutdown(&self) {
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
        if let Ok(library) = &self.library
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
    let library = state.library.as_ref().map_err(|error| *error)?;
    let tracks = library
        .tracks(limit, offset)
        .map_err(|_| CommandError::StorageFailed)?;
    Ok(tracks.iter().map(ipc::track_summary).collect())
}
