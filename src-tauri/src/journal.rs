// SPDX-License-Identifier: GPL-3.0-or-later
//! The log file: what failed and how, for a user who reports a problem (docs/decisions/log.md). The
//! texts of errors hold paths, links and values of the library, so none of them is written.
use std::borrow::Borrow;
use std::error::Error;
use std::fs;
use std::io;
use std::panic;
use std::path::Path;

use log::{LevelFilter, error, info};
use spotless_storage::StorageError;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_log::{Builder, RotationStrategy, Target, TargetKind, attach_logger};

use crate::ipc::CommandError;

/// Records of other crates, which may hold tags and paths, never reach the file.
const TARGET: &str = "spotless";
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

/// The terminal of a developer gets the full text; a release has no terminal.
#[allow(clippy::print_stderr)]
fn echo(text: &str) {
    if cfg!(debug_assertions) {
        eprintln!("{text}");
    }
}

/// Writes `text`, which must hold nothing of the user: no path, name or tag.
pub fn note(text: &str) {
    info!(target: TARGET, "{text}");
}

/// The same for what went wrong without an error to tell.
pub fn warn(text: &str) {
    echo(text);
    error!(target: TARGET, "{text}");
}

/// Writes that `what` failed, with the kind of `error`.
pub fn failed(what: &str, error: &(dyn Error + 'static)) {
    echo(&format!("{what}: {error}"));
    error!(target: TARGET, "{what}: {}", kind(error));
}

/// Writes why the open library gave no answer. The window only hears that it did not.
pub fn unanswered(error: impl Borrow<StorageError>) -> CommandError {
    failed("the library could not be read or written", error.borrow());
    CommandError::StorageFailed
}

/// Names the error and what caused it: the variants, and the codes of the system and of SQLite.
fn kind(error: &(dyn Error + 'static)) -> String {
    let mut kinds = Vec::new();
    let mut next = Some(error);
    while let Some(error) = next {
        kinds.push(match error.downcast_ref::<io::Error>() {
            Some(error) => match error.raw_os_error() {
                Some(code) => format!("{:?} ({code})", error.kind()),
                None => format!("{:?}", error.kind()),
            },
            None => variant(error),
        });
        if let Some(code) = error
            .downcast_ref::<StorageError>()
            .and_then(StorageError::sqlite_code)
        {
            kinds.push(format!("SQLite {code}"));
            break;
        }
        next = error.source();
    }
    kinds.join(", ")
}

/// The leading name of the debug text; the values of the variant follow it.
fn variant(error: &(dyn Error + 'static)) -> String {
    let name: String = format!("{error:?}")
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric())
        .collect();
    if name.is_empty() {
        "Unknown".to_owned()
    } else {
        name
    }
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

/// Keeps the records of the thread of a test in place of the file.
#[cfg(test)]
pub mod recorder {
    use std::cell::RefCell;

    use log::{LevelFilter, Log, Metadata, Record};

    thread_local! {
        static WRITTEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    struct Recorder;

    impl Log for Recorder {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }

        fn log(&self, record: &Record<'_>) {
            WRITTEN.with_borrow_mut(|written| written.push(record.args().to_string()));
        }

        fn flush(&self) {}
    }

    /// The records since the last call; the first one starts the recording.
    pub fn written() -> Vec<String> {
        if log::set_logger(&Recorder).is_ok() {
            log::set_max_level(LevelFilter::Info);
        }
        WRITTEN.take()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use spotless_import::CoverError;
    use spotless_ingest::IngestError;
    use spotless_sidecar::{InstallError, RunError, ToolError};

    use super::recorder::written;
    use super::*;

    #[test]
    fn a_failure_of_the_library_is_written_without_its_path() {
        written();
        let gone = StorageError::Io {
            path: PathBuf::from(r"C:\Users\Maria\Music\tracks"),
            source: io::Error::from_raw_os_error(21),
        };
        assert_eq!(unanswered(gone), CommandError::StorageFailed);
        let records = written();
        assert_eq!(records.len(), 1, "{records:?}");
        assert!(records[0].starts_with("the library could not be read or written: Io, "));
        assert!(records[0].ends_with(" (21)"), "{records:?}");
    }

    #[test]
    fn an_error_is_named_without_the_path_and_the_text_it_holds() {
        let path = || PathBuf::from(r"C:\Users\Maria\Music\library.db");
        let denied = StorageError::Io {
            path: path(),
            source: io::Error::from_raw_os_error(5),
        };
        let named = kind(&denied);
        assert!(named.starts_with("Io, "), "{named}");
        assert!(named.ends_with(" (5)"), "{named}");
        assert_eq!(
            kind(&StorageError::UnsafeDirectory(path())),
            "UnsafeDirectory"
        );
        assert_eq!(kind(&InstallError::WrongArchive), "WrongArchive");
        let foreign = RunError::Tool(ToolError::Foreign(path()));
        assert_eq!(kind(&foreign), "Tool, Foreign");
        assert_eq!(
            kind(&CoverError::Ingest(IngestError::Tool(foreign))),
            "Ingest, Tool, Tool, Foreign"
        );
        assert_eq!(kind(&io::Error::other("Maria")), "Other");

        #[derive(Debug, thiserror::Error)]
        #[error("{0}")]
        struct Quoted(&'static str);
        assert_eq!(kind(&Quoted("Maria")), "Quoted");
    }

    #[test]
    fn a_database_error_keeps_the_code_of_sqlite() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        drop(spotless_storage::Library::create(&root).unwrap());
        let database = root.join("library.db");
        let mut bytes = std::fs::read(&database).unwrap();
        // The header still names the database of the application.
        bytes[100..].fill(0xff);
        std::fs::write(&database, bytes).unwrap();
        let error = spotless_storage::Library::open(&root).err().unwrap();
        assert!(error.sqlite_code().is_some(), "{error:?}");
        let named = kind(&error);
        assert!(named.starts_with("Sqlite, SQLite "), "{named}");
        assert!(!named.contains("library"), "{named}");
    }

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
