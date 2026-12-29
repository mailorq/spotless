// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands the webview may call. Each one is also listed in `build.rs` and granted in
//! `capabilities/default.json`; anything not granted is rejected by Tauri. Those that read or write
//! the library run on the async runtime, so a slow disk never blocks the window; two of them called
//! without waiting for the first may finish in either order.
use std::sync::Arc;

use spotless_application::App;
use spotless_application::view::{
    AddOutcome, AlbumItem, ArtistItem, CommandError, Group, Groups, ListSource, ListStart,
    OnDuplicates, PlaylistCard, PlaylistEntry, Repeat, SearchResults, Snapshot, TrackDetails,
    TrackSummary,
};
use tauri::{AppHandle, Manager, State};

pub type Core<'a> = State<'a, Arc<App>>;

/// Runs `work` on a thread that may wait for long. `lost` is the answer when it panicked.
pub async fn blocking<T: Send + 'static>(
    app: &AppHandle,
    lost: CommandError,
    work: impl FnOnce(&App) -> Result<T, CommandError> + Send + 'static,
) -> Result<T, CommandError> {
    let app = Arc::clone(&app.state::<Arc<App>>());
    tauri::async_runtime::spawn_blocking(move || work(&app))
        .await
        .unwrap_or(Err(lost))
}

#[tauri::command]
pub fn player_snapshot(app: Core<'_>) -> Snapshot {
    app.snapshot()
}

#[tauri::command]
pub fn player_play_tracks(
    app: Core<'_>,
    track_ids: Vec<String>,
    start: usize,
) -> Result<(), CommandError> {
    app.play_tracks(&track_ids, start)
}

#[tauri::command(async)]
pub fn player_play_list(
    app: Core<'_>,
    source: ListSource,
    from: Option<ListStart>,
) -> Result<(), CommandError> {
    app.play_list(&source, from.as_ref())
}

#[tauri::command]
pub fn player_pause(app: Core<'_>) -> Result<(), CommandError> {
    app.pause()
}

#[tauri::command]
pub fn player_resume(app: Core<'_>) -> Result<(), CommandError> {
    app.resume()
}

#[tauri::command]
pub fn player_toggle(app: Core<'_>) -> Result<(), CommandError> {
    app.toggle()
}

#[tauri::command]
pub fn player_stop(app: Core<'_>) -> Result<(), CommandError> {
    app.stop()
}

#[tauri::command]
pub fn player_next(app: Core<'_>) -> Result<(), CommandError> {
    app.next()
}

#[tauri::command]
pub fn player_previous(app: Core<'_>) -> Result<(), CommandError> {
    app.previous()
}

#[tauri::command]
pub fn player_seek(app: Core<'_>, position_ms: u64) -> Result<(), CommandError> {
    app.seek(position_ms)
}

#[tauri::command]
pub fn player_set_volume(app: Core<'_>, level: f32) -> Result<(), CommandError> {
    app.set_volume(level)
}

#[tauri::command]
pub fn player_set_repeat(app: Core<'_>, repeat: Repeat) -> Result<(), CommandError> {
    app.set_repeat(repeat)
}

#[tauri::command]
pub fn player_set_shuffle(app: Core<'_>, on: bool) -> Result<(), CommandError> {
    app.set_shuffle(on)
}

#[tauri::command]
pub fn player_enqueue(app: Core<'_>, track_ids: Vec<String>) -> Result<(), CommandError> {
    app.enqueue(&track_ids)
}

#[tauri::command]
pub fn player_play_next(app: Core<'_>, track_ids: Vec<String>) -> Result<(), CommandError> {
    app.play_next(&track_ids)
}

#[tauri::command]
pub fn player_remove(app: Core<'_>, entry_id: u64) -> Result<(), CommandError> {
    app.remove_entry(entry_id)
}

#[tauri::command]
pub fn player_move(app: Core<'_>, entry_id: u64, to: usize) -> Result<(), CommandError> {
    app.move_entry(entry_id, to)
}

#[tauri::command]
pub fn player_clear(app: Core<'_>) -> Result<(), CommandError> {
    app.clear_queue()
}

#[tauri::command(async)]
pub fn library_tracks(
    app: Core<'_>,
    limit: u32,
    offset: u32,
) -> Result<Vec<TrackSummary>, CommandError> {
    app.tracks(limit, offset)
}

#[tauri::command(async)]
pub fn library_tracks_by_id(
    app: Core<'_>,
    track_ids: Vec<String>,
) -> Result<Vec<TrackSummary>, CommandError> {
    app.tracks_by_id(&track_ids)
}

#[tauri::command(async)]
pub fn library_albums(
    app: Core<'_>,
    limit: u32,
    offset: u32,
) -> Result<Vec<AlbumItem>, CommandError> {
    app.albums(limit, offset)
}

#[tauri::command(async)]
pub fn library_artists(
    app: Core<'_>,
    limit: u32,
    offset: u32,
) -> Result<Vec<ArtistItem>, CommandError> {
    app.artists(limit, offset)
}

#[tauri::command(async)]
pub fn library_album_tracks(
    app: Core<'_>,
    album: String,
    limit: u32,
    offset: u32,
) -> Result<Vec<TrackSummary>, CommandError> {
    app.album_tracks(&album, limit, offset)
}

#[tauri::command(async)]
pub fn library_artist_tracks(
    app: Core<'_>,
    artist: String,
    limit: u32,
    offset: u32,
) -> Result<Vec<TrackSummary>, CommandError> {
    app.artist_tracks(&artist, limit, offset)
}

#[tauri::command(async)]
pub fn library_groups(app: Core<'_>) -> Result<Groups, CommandError> {
    app.groups()
}

#[tauri::command(async)]
pub fn library_group_tracks(
    app: Core<'_>,
    group: Group,
    limit: u32,
    offset: u32,
) -> Result<Vec<TrackSummary>, CommandError> {
    app.group_tracks(group, limit, offset)
}

#[tauri::command(async)]
pub fn library_track_details(app: Core<'_>, track: String) -> Result<TrackDetails, CommandError> {
    app.track_details(&track)
}

#[tauri::command(async)]
pub fn library_search(
    app: Core<'_>,
    query: String,
    limit: u32,
) -> Result<SearchResults, CommandError> {
    app.search(&query, limit)
}

#[tauri::command(async)]
pub fn library_search_tracks(
    app: Core<'_>,
    query: String,
    limit: u32,
    offset: u32,
) -> Result<Vec<TrackSummary>, CommandError> {
    app.search_tracks(&query, limit, offset)
}

#[tauri::command(async)]
pub fn playlist_list(
    app: Core<'_>,
    limit: u32,
    offset: u32,
) -> Result<Vec<PlaylistCard>, CommandError> {
    app.playlists(limit, offset)
}

#[tauri::command(async)]
pub fn playlist_tracks(
    app: Core<'_>,
    playlist: String,
    limit: u32,
    offset: u32,
) -> Result<Vec<PlaylistEntry>, CommandError> {
    app.playlist_tracks(&playlist, limit, offset)
}

#[tauri::command(async)]
pub fn playlist_create(
    app: Core<'_>,
    name: String,
    track_ids: Vec<String>,
) -> Result<PlaylistCard, CommandError> {
    app.create_playlist(&name, &track_ids)
}

#[tauri::command(async)]
pub fn playlist_rename(
    app: Core<'_>,
    playlist: String,
    name: String,
) -> Result<PlaylistCard, CommandError> {
    app.rename_playlist(&playlist, &name)
}

#[tauri::command(async)]
pub fn playlist_delete(app: Core<'_>, playlist: String) -> Result<(), CommandError> {
    app.delete_playlist(&playlist)
}

#[tauri::command(async)]
pub fn playlist_add(
    app: Core<'_>,
    playlist: String,
    track_ids: Vec<String>,
    duplicates: OnDuplicates,
) -> Result<AddOutcome, CommandError> {
    app.add_to_playlist(&playlist, &track_ids, duplicates)
}

#[tauri::command(async)]
pub fn playlist_remove(
    app: Core<'_>,
    playlist: String,
    items: Vec<i64>,
) -> Result<(), CommandError> {
    app.remove_from_playlist(&playlist, &items)
}

#[tauri::command(async)]
pub fn playlist_move(
    app: Core<'_>,
    playlist: String,
    items: Vec<i64>,
    before: Option<i64>,
) -> Result<(), CommandError> {
    app.move_in_playlist(&playlist, &items, before)
}
