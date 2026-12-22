// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands for the search. They run on the async runtime, like `library_tracks`.
use tauri::State;

use crate::commands::{AppState, library};
use crate::ipc::{self, CommandError, SearchResults, TrackSummary};

/// The best `limit` albums, artists and playlists for the query and the number of tracks.
#[tauri::command(async)]
pub fn library_search(
    state: State<'_, AppState>,
    query: String,
    limit: u32,
) -> Result<SearchResults, CommandError> {
    let query = ipc::search_query(&query)?;
    let results = library(&state)?
        .search(&query, ipc::page(limit)? as usize)
        .map_err(|_| CommandError::StorageFailed)?;
    Ok(ipc::search_results(&results))
}

#[tauri::command(async)]
pub fn library_search_tracks(
    state: State<'_, AppState>,
    query: String,
    limit: u32,
    offset: u32,
) -> Result<Vec<TrackSummary>, CommandError> {
    let query = ipc::search_query(&query)?;
    let tracks = library(&state)?
        .search_tracks(&query, ipc::page(limit)?, offset)
        .map_err(|_| CommandError::StorageFailed)?;
    Ok(tracks.iter().map(ipc::track_summary).collect())
}
