// SPDX-License-Identifier: GPL-3.0-or-later
//! Commands for the import of folders. The path of a picked folder never reaches the webview.
use spotless_application::view::{CommandError, FolderChoice, ScanPreview, Storage};
use tauri::{AppHandle, WebviewWindow};

use crate::commands::{Core, blocking};
use crate::dialogs;

#[tauri::command]
pub async fn import_choose_folder(
    app: AppHandle,
    window: WebviewWindow,
    core: Core<'_>,
) -> Result<Option<FolderChoice>, CommandError> {
    blocking(&app, CommandError::ImportUnavailable, |app| {
        app.can_import()
    })
    .await?;
    let picked = dialogs::pick(&window, |dialog| dialog.pick_folder()).await?;
    Ok(picked.map(|folder| core.choose_import_folder(folder)))
}

#[tauri::command]
pub async fn import_scan(app: AppHandle, folder: u64) -> Result<ScanPreview, CommandError> {
    blocking(&app, CommandError::FolderUnavailable, move |app| {
        app.scan_import_folder(folder)
    })
    .await
}

/// Progress arrives as `import://progress` events, the report as `import://finished`, and
/// `library://changed` follows.
#[tauri::command]
pub fn import_start(
    app: Core<'_>,
    folder: u64,
    storage: Storage,
    playlist: bool,
) -> Result<(), CommandError> {
    app.start_import(folder, storage, playlist)
}

#[tauri::command]
pub fn import_cancel(app: Core<'_>) {
    app.cancel_import();
}
