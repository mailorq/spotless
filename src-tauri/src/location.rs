// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands that choose where the library lives.
use tauri::{AppHandle, State, WebviewWindow};

use crate::commands::{AppState, blocking};
use crate::dialogs;
use crate::ipc::{CommandError, FolderOffer, LibraryLocation, UseOutcome};

/// Runs on the async runtime: free space is asked from a disk that may have to spin up.
#[tauri::command(async)]
pub fn library_location(state: State<'_, AppState>) -> LibraryLocation {
    state.location.status(&state.library)
}

#[tauri::command(async)]
pub fn library_suggest(state: State<'_, AppState>) -> Result<FolderOffer, CommandError> {
    state.location.suggest(&state.library)
}

/// Lets the user pick a folder; `None` when the dialog was closed.
#[tauri::command]
pub async fn library_choose_folder(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<Option<FolderOffer>, CommandError> {
    let picked = dialogs::pick(&window, |dialog| dialog.pick_folder()).await?;
    let Some(folder) = picked else {
        return Ok(None);
    };
    blocking(&app, CommandError::FolderUnavailable, move |state| {
        state.location.offer_picked(&folder)
    })
    .await
    .map(Some)
}

/// Puts the library into the offered folder, by way of a restart when one is open; the running
/// import, if any, stops on the way.
#[tauri::command]
pub async fn library_use(app: AppHandle, folder: u64) -> Result<UseOutcome, CommandError> {
    let outcome = blocking(&app, CommandError::LibraryUnavailable, move |state| {
        let bind = |library| state.bind(library);
        state.location.use_offer(folder, &state.library, bind)
    })
    .await?;
    if outcome == UseOutcome::Restarting {
        app.request_restart();
    }
    Ok(outcome)
}

#[tauri::command]
pub async fn library_retry(app: AppHandle) -> Result<(), CommandError> {
    blocking(&app, CommandError::LibraryUnavailable, |state| {
        let bind = |library| state.bind(library);
        state.location.retry(&state.library, bind)
    })
    .await
}
