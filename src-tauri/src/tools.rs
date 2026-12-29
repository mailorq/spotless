// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands for the ffmpeg and ffprobe import needs.
use spotless_application::view::{CommandError, ToolsStatus};
use tauri::{AppHandle, WebviewWindow};

use crate::commands::{Core, blocking};
use crate::dialogs;

#[tauri::command]
pub async fn tools_status(app: AppHandle) -> Result<ToolsStatus, CommandError> {
    blocking(&app, CommandError::ImportUnavailable, |app| {
        Ok(app.tools_status())
    })
    .await
}

/// Downloads the pinned build and installs it. Progress arrives as `tools://progress` events.
#[tauri::command]
pub async fn tools_download(app: AppHandle) -> Result<(), CommandError> {
    blocking(&app, CommandError::InstallFailed, |app| {
        app.download_tools()
    })
    .await
}

/// Installs the pinned build from an archive the user picks. False when the dialog was closed.
#[tauri::command]
pub async fn tools_pick_archive(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<bool, CommandError> {
    let begun = blocking(&app, CommandError::InstallFailed, |app| {
        app.begin_installation()
    });
    let Some(installation) = begun.await? else {
        return Ok(true);
    };
    let picked = dialogs::pick(&window, |dialog| {
        dialog.add_filter("zip", &["zip"]).pick_file()
    })
    .await?;
    let Some(archive) = picked else {
        return Ok(false);
    };
    blocking(&app, CommandError::InstallFailed, move |app| {
        app.install_tools(installation, &archive)
    })
    .await?;
    Ok(true)
}

#[tauri::command]
pub fn tools_cancel(app: Core<'_>) {
    app.cancel_tools();
}
