// SPDX-License-Identifier: GPL-3.0-or-later
//! The file the records of `spotless_application::journal` go to, and its folder
//! (docs/decisions/log.md).
use std::error::Error;
use std::fs;
use std::io;
use std::panic;
use std::path::Path;

use log::{LevelFilter, error};
use spotless_application::journal::TARGET;
use spotless_application::journal::echo;
pub use spotless_application::journal::{failed, note, warn};
use spotless_application::view::CommandError;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_log::{Builder, RotationStrategy, Target, TargetKind, attach_logger};

const FILE_NAME: &str = "spotless";
const MAX_FILE_BYTES: u128 = 1 << 20;

/// Starts writing to the log folder of the application. Without one the application runs on.
pub fn start<R: Runtime>(app: &AppHandle<R>) {
    let file = TargetKind::LogDir {
        file_name: Some(FILE_NAME.to_owned()),
    };
    // The plugin itself is not registered: it would add a command for the webview.
    let attached = Builder::new()
        .level(LevelFilter::Info)
        .filter(|record| record.target() == TARGET)
        .targets([Target::new(file)])
        .max_file_size(MAX_FILE_BYTES)
        .rotation_strategy(RotationStrategy::KeepSome(1))
        .split(app)
        .map(|(_, level, log)| attach_logger(level, log));
    if !matches!(attached, Ok(Ok(()))) {
        echo("there is no log file");
    }
    note(&format!(
        "started {} on {} {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
}

/// Writes where the application panicked. The message may quote a tag or a path.
pub fn watch_panics() {
    let default = panic::take_hook();
    panic::set_hook(Box::new(move |panic| {
        let place = panic.location().map_or_else(String::new, |location| {
            format!(" at {}:{}", file_name(location.file()), location.line())
        });
        error!(target: TARGET, "panicked{place}");
        default(panic);
    }));
}

/// The folders above belong to the computer the application was built on.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Shows the folder of the log in the file manager of the system.
#[tauri::command(async)]
pub fn log_open_folder(app: AppHandle) -> Result<(), CommandError> {
    let failed = |error: &(dyn Error + 'static)| {
        self::failed("the log folder could not be opened", error);
        CommandError::LogUnavailable
    };
    let folder = app.path().app_log_dir().map_err(|error| failed(&error))?;
    open_folder(&folder).map_err(|error| failed(&error))
}

/// Reads the folder first: a file in its place would be handed to the program for such files.
fn open_folder(folder: &Path) -> io::Result<()> {
    fs::read_dir(folder)?;
    open::that_detached(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_in_place_of_the_log_folder_is_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("logs");
        fs::write(&file, b"").unwrap();
        assert!(open_folder(&file).is_err());
        assert!(open_folder(&dir.path().join("missing")).is_err());
    }

    #[test]
    fn a_panic_is_placed_without_the_folders_of_the_build() {
        assert_eq!(file_name(r"C:\Users\Maria\src\lib.rs"), "lib.rs");
        assert_eq!(file_name("crates/audio/src/engine.rs"), "engine.rs");
        assert_eq!(file_name("lib.rs"), "lib.rs");
    }
}
