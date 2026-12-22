// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands for playlists. All of them run on the async runtime, so a slow disk never blocks
//! the window; two calls made without waiting for the first may finish in either order.
use spotless_core::{PlaylistId, PlaylistItemId};
use tauri::State;

use crate::commands::{AppState, library};
use crate::ipc::{self, AddOutcome, CommandError, OnDuplicates, PlaylistCard, PlaylistEntry};

fn playlist_id(id: &str) -> Result<PlaylistId, CommandError> {
    id.parse().map_err(|_| CommandError::InvalidInput)
}

#[tauri::command(async)]
pub fn playlist_list(
    state: State<'_, AppState>,
    limit: u32,
    offset: u32,
) -> Result<Vec<PlaylistCard>, CommandError> {
    let playlists = library(&state)?
        .playlists(ipc::page(limit)?, offset)
        .map_err(|error| ipc::playlist_error(&error))?;
    Ok(playlists.iter().map(ipc::playlist_card).collect())
}

#[tauri::command(async)]
pub fn playlist_tracks(
    state: State<'_, AppState>,
    playlist: String,
    limit: u32,
    offset: u32,
) -> Result<Vec<PlaylistEntry>, CommandError> {
    let entries = library(&state)?
        .playlist_tracks(playlist_id(&playlist)?, ipc::page(limit)?, offset)
        .map_err(|error| ipc::playlist_error(&error))?;
    Ok(entries.iter().map(ipc::playlist_entry).collect())
}

#[tauri::command(async)]
pub fn playlist_create(
    state: State<'_, AppState>,
    name: String,
    track_ids: Vec<String>,
) -> Result<PlaylistCard, CommandError> {
    let playlist = library(&state)?
        .create_playlist(&name, &ipc::tracks_to_add(&track_ids)?)
        .map_err(|error| ipc::playlist_error(&error))?;
    Ok(ipc::playlist_card(&playlist))
}

#[tauri::command(async)]
pub fn playlist_rename(
    state: State<'_, AppState>,
    playlist: String,
    name: String,
) -> Result<PlaylistCard, CommandError> {
    let playlist = library(&state)?
        .rename_playlist(playlist_id(&playlist)?, &name)
        .map_err(|error| ipc::playlist_error(&error))?;
    Ok(ipc::playlist_card(&playlist))
}

#[tauri::command(async)]
pub fn playlist_delete(state: State<'_, AppState>, playlist: String) -> Result<(), CommandError> {
    library(&state)?
        .delete_playlist(playlist_id(&playlist)?)
        .map_err(|error| ipc::playlist_error(&error))
}

#[tauri::command(async)]
pub fn playlist_add(
    state: State<'_, AppState>,
    playlist: String,
    track_ids: Vec<String>,
    duplicates: OnDuplicates,
) -> Result<AddOutcome, CommandError> {
    let added = library(&state)?
        .add_to_playlist(
            playlist_id(&playlist)?,
            &ipc::tracks_to_add(&track_ids)?,
            duplicates.into(),
        )
        .map_err(|error| ipc::playlist_error(&error))?;
    Ok(ipc::add_outcome(&added))
}

#[tauri::command(async)]
pub fn playlist_remove(
    state: State<'_, AppState>,
    playlist: String,
    items: Vec<i64>,
) -> Result<(), CommandError> {
    library(&state)?
        .remove_from_playlist(playlist_id(&playlist)?, &ipc::playlist_items(&items)?)
        .map_err(|error| ipc::playlist_error(&error))
}

#[tauri::command(async)]
pub fn playlist_move(
    state: State<'_, AppState>,
    playlist: String,
    items: Vec<i64>,
    before: Option<i64>,
) -> Result<(), CommandError> {
    library(&state)?
        .move_in_playlist(
            playlist_id(&playlist)?,
            &ipc::playlist_items(&items)?,
            before.map(PlaylistItemId),
        )
        .map_err(|error| ipc::playlist_error(&error))
}
