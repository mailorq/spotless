// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands that choose where the library lives.
use spotless_application::view::{CommandError, FolderOffer, LibraryLocation, UseOutcome};
use tauri::{AppHandle, WebviewWindow};

use crate::commands::{Core, blocking};
use crate::dialogs;

/// Runs on the async runtime: free space is asked from a disk that may have to spin up.
#[tauri::command(async)]
pub fn library_location(app: Core<'_>) -> LibraryLocation {
    app.library_location()
}

#[tauri::command(async)]
pub fn library_suggest(app: Core<'_>) -> Result<FolderOffer, CommandError> {
    app.suggest_library()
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
    blocking(&app, CommandError::FolderUnavailable, move |app| {
        app.offer_library(&folder)
    })
    .await
    .map(Some)
}

/// Puts the library into the offered folder, by way of a restart when one is open.
#[tauri::command]
pub async fn library_use(app: AppHandle, folder: u64) -> Result<UseOutcome, CommandError> {
    let outcome = blocking(&app, CommandError::LibraryUnavailable, move |app| {
        app.use_library(folder)
    })
    .await?;
    if outcome == UseOutcome::Restarting {
        app.request_restart();
    }
    Ok(outcome)
}

#[tauri::command]
pub async fn library_retry(app: AppHandle) -> Result<(), CommandError> {
    blocking(&app, CommandError::LibraryUnavailable, |app| {
        app.retry_library()
    })
    .await
}
