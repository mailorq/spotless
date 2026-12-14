// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::PathBuf;
use std::sync::mpsc;

use rfd::FileDialog;
use tauri::WebviewWindow;

/// Shows the native dialog `open` asks for over `window`; `None` when the user closed it.
pub async fn pick(
    window: &WebviewWindow,
    open: impl FnOnce(FileDialog) -> Option<PathBuf> + Send + 'static,
) -> Result<Option<PathBuf>, tauri::Error> {
    let (sender, receiver) = mpsc::channel();
    let parent = window.clone();
    // macOS shows panels only from the main thread; the other platforms accept it too.
    window.run_on_main_thread(move || {
        let _ = sender.send(open(FileDialog::new().set_parent(&parent)));
    })?;
    Ok(
        tauri::async_runtime::spawn_blocking(move || receiver.recv().ok().flatten())
            .await
            .ok()
            .flatten(),
    )
}
