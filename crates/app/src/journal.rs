// SPDX-License-Identifier: GPL-3.0-or-later
//! The records of the log: what failed and how, for a user who reports a problem
//! (docs/decisions/log.md). The texts of errors hold paths, links and values of the library, so none
//! of them is written.
use std::borrow::Borrow;
use std::error::Error;
use std::io;

use log::{error, info};
use spotless_storage::StorageError;

use crate::view::CommandError;

/// Of the records made here. Those of other crates, which may hold tags and paths, never reach the
/// file.
pub const TARGET: &str = "spotless";

/// The terminal of a developer gets the full text; a release has no terminal.
#[allow(clippy::print_stderr)]
pub fn echo(text: &str) {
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
}
