// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use rfd::FileDialog;
use spotless_application::view::CommandError;
use tauri::WebviewWindow;

use crate::journal;

/// Shows the native dialog `open` asks for over `window`; `None` when the user closed it. The
/// dialog library answers the same when the system refused to show the dialog.
pub async fn pick(
    window: &WebviewWindow,
    open: impl FnOnce(FileDialog) -> Option<PathBuf> + Send + 'static,
) -> Result<Option<PathBuf>, CommandError> {
    let (sender, receiver) = mpsc::channel();
    let parent = window.clone();
    // macOS shows panels only from the main thread; the other platforms accept it too.
    window
        .run_on_main_thread(move || {
            let _ = sender.send(open(FileDialog::new().set_parent(&parent)));
        })
        .map_err(|error| {
            journal::failed("the system dialog did not open", &error);
            CommandError::DialogUnavailable
        })?;
    tauri::async_runtime::spawn_blocking(move || answer(&receiver))
        .await
        .map_err(|_| CommandError::DialogUnavailable)?
}

/// Waits for what was picked; the sender is gone without a word when the dialog never ran.
fn answer(picked: &Receiver<Option<PathBuf>>) -> Result<Option<PathBuf>, CommandError> {
    picked.recv().map_err(|_| {
        journal::warn("the system dialog ended without an answer");
        CommandError::DialogUnavailable
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dialog_that_never_ran_is_no_closed_dialog() {
        let (sender, receiver) = mpsc::channel();
        sender.send(None).unwrap();
        assert_eq!(answer(&receiver), Ok(None));
        sender.send(Some(PathBuf::from("music"))).unwrap();
        assert_eq!(answer(&receiver), Ok(Some(PathBuf::from("music"))));
        drop(sender);
        assert_eq!(answer(&receiver), Err(CommandError::DialogUnavailable));
    }
}
