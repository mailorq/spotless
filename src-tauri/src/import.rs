// SPDX-License-Identifier: GPL-3.0-or-later
//! Import of folders the user picks. The path of a picked folder stays on this side; the
//! webview refers to it by an id, so it can never point the import at a path of its own.
use std::collections::HashMap;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use spotless_audio::DecodeCheck;
use spotless_import::{ImportReport, Progress, Scan, ScanError, ScanLimits, import, scan};
use spotless_ingest::{Ingest, Limits, Quarantine};
use spotless_sidecar::{Cancel, TARGET, Toolset, build_for};
use spotless_storage::Library;
use tauri::{AppHandle, Emitter, State, WebviewWindow};

use crate::commands::AppState;
use crate::ipc::{self, CommandError};

/// A folder with ffmpeg and ffprobe for development builds, which use them without a hash
/// check. Release builds only run the pinned build installed in the tool folder.
const DEV_TOOLS_VAR: &str = "SPOTLESS_TOOLS_DIR";
/// Files checked at once, each with its own ffmpeg and ffprobe processes.
const MAX_WORKERS: usize = 4;

struct Folder {
    path: PathBuf,
    scan: Option<Arc<Scan>>,
}

pub struct Imports {
    ingest: Option<Arc<Ingest>>,
    workers: usize,
    folders: Mutex<HashMap<u64, Folder>>,
    next_id: AtomicU64,
    /// The cancellation of the scan or import that runs; one runs at a time.
    running: Arc<Mutex<Option<Cancel>>>,
}

/// A scan or import that runs. Dropping it, also when its thread panics, lets the next one
/// start.
struct Running {
    cancel: Cancel,
    slot: Arc<Mutex<Option<Cancel>>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl Imports {
    pub fn new(library: Option<&Library>, tool_folder: Option<&Path>) -> Self {
        let workers = thread::available_parallelism()
            .map_or(1, usize::from)
            .clamp(1, MAX_WORKERS);
        let ingest = library.and_then(|library| {
            let tools = tools(tool_folder)?;
            let quarantine = library
                .quarantine_dir()
                .map_err(|error| error.to_string())
                .and_then(|dir| Quarantine::open(dir).map_err(|error| error.to_string()))
                .inspect_err(|error| eprintln!("the quarantine could not be opened: {error}"))
                .ok()?;
            Some(Arc::new(Ingest::new(
                tools,
                quarantine,
                Arc::new(DecodeCheck),
                Limits::default(),
                workers,
            )))
        });
        Self {
            ingest,
            workers,
            folders: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            running: Arc::new(Mutex::new(None)),
        }
    }

    /// Keeps `path` as the folder to scan and import and returns its id. Only the latest
    /// choice is kept, with its scan; an import that runs holds its own scan.
    fn remember(&self, path: PathBuf) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut folders = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        folders.clear();
        folders.insert(id, Folder { path, scan: None });
        id
    }

    fn folder_path(&self, id: u64) -> Result<PathBuf, CommandError> {
        self.folders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .map(|folder| folder.path.clone())
            .ok_or(CommandError::InvalidInput)
    }

    /// Without ffmpeg and ffprobe nothing can be imported, so a folder is not even picked.
    fn ensure_available(&self) -> Result<(), CommandError> {
        if self.ingest.is_some() {
            Ok(())
        } else {
            Err(CommandError::ImportUnavailable)
        }
    }

    /// Asks the scan or import that runs, if any, to stop.
    fn cancel(&self) {
        if let Some(cancel) = self
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            cancel.cancel();
        }
    }

    /// Cancels what runs and waits up to `timeout` for it to end, which also stops its ffmpeg
    /// and ffprobe processes: the exit of the application does not wait for other threads.
    /// Returns whether it ended in time.
    pub fn stop(&self, timeout: Duration) -> bool {
        self.cancel();
        let deadline = Instant::now() + timeout;
        while self
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
        {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
        true
    }

    /// Marks an operation as running until the returned value is dropped.
    fn begin(&self) -> Result<Running, CommandError> {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if running.is_some() {
            return Err(CommandError::ImportRunning);
        }
        let cancel = Cancel::new();
        *running = Some(cancel.clone());
        Ok(Running {
            cancel,
            slot: Arc::clone(&self.running),
        })
    }
}

fn tools(tool_folder: Option<&Path>) -> Option<Toolset> {
    let found = match std::env::var_os(DEV_TOOLS_VAR) {
        Some(dir) if cfg!(debug_assertions) => Toolset::unpinned(Path::new(&dir)),
        _ => Toolset::installed(tool_folder?, build_for(TARGET)?),
    };
    found
        .inspect_err(|error| eprintln!("ffmpeg and ffprobe are not available: {error}"))
        .ok()
}

#[tauri::command]
pub async fn import_choose_folder(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<Option<ipc::FolderChoice>, CommandError> {
    state.imports.ensure_available()?;
    let (sender, receiver) = mpsc::channel();
    let parent = window.clone();
    // macOS shows panels only from the main thread; the other platforms accept it too.
    window
        .run_on_main_thread(move || {
            let picked = rfd::FileDialog::new().set_parent(&parent).pick_folder();
            let _ = sender.send(picked);
        })
        .map_err(|_| CommandError::FolderUnavailable)?;
    let picked = tauri::async_runtime::spawn_blocking(move || receiver.recv().ok().flatten())
        .await
        .ok()
        .flatten();
    let Some(path) = picked else {
        return Ok(None);
    };
    let name = path
        .file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned();
    let id = state.imports.remember(path);
    Ok(Some(ipc::FolderChoice { id, name }))
}

#[tauri::command]
pub async fn import_scan(
    state: State<'_, AppState>,
    folder: u64,
) -> Result<ipc::ScanPreview, CommandError> {
    let imports = &state.imports;
    imports.ensure_available()?;
    let path = imports.folder_path(folder)?;
    let running = imports.begin()?;
    let limits = ScanLimits {
        max_file_bytes: Limits::default().max_bytes,
        ..ScanLimits::default()
    };
    let scanned =
        tauri::async_runtime::spawn_blocking(move || scan(&path, &limits, &running.cancel)).await;
    let scanned = match scanned {
        Ok(Ok(scanned)) => Arc::new(scanned),
        Ok(Err(ScanError::Cancelled)) => return Err(CommandError::ScanCancelled),
        Ok(Err(ScanError::NotAFolder)) | Err(_) => return Err(CommandError::FolderUnavailable),
    };
    let preview = ipc::scan_preview(&scanned);
    if let Some(entry) = imports
        .folders
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_mut(&folder)
    {
        entry.scan = Some(scanned);
    }
    Ok(preview)
}

/// Starts importing what the last scan of `folder` found. Progress arrives as
/// `import://progress` events, the report as `import://finished`, and `library://changed`
/// follows.
#[tauri::command]
pub fn import_start(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: u64,
    storage: ipc::Storage,
) -> Result<(), CommandError> {
    let library = Arc::clone(state.library.as_ref().map_err(|error| *error)?);
    let imports = &state.imports;
    let ingest = imports
        .ingest
        .clone()
        .ok_or(CommandError::ImportUnavailable)?;
    let scanned = imports
        .folders
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&folder)
        .and_then(|folder| folder.scan.clone())
        .ok_or(CommandError::InvalidInput)?;
    let running = imports.begin()?;
    let workers = imports.workers;
    thread::spawn(move || {
        let last = Mutex::new(Progress::default());
        // The interface leaves the import only on its report, so even a panic sends one.
        let report = panic::catch_unwind(AssertUnwindSafe(|| {
            import(
                &scanned.candidates,
                &ingest,
                &library,
                storage.into(),
                workers,
                &running.cancel,
                &|progress| {
                    *last.lock().unwrap_or_else(PoisonError::into_inner) = progress;
                    let _ = app.emit("import://progress", ipc::ImportProgress::from(progress));
                },
            )
        }));
        drop(running);
        let last = *last.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = app.emit("import://finished", finished(report, last));
        let _ = app.emit("library://changed", ());
    });
    Ok(())
}

/// The report the interface gets, also when the import panicked: the counts reported last
/// and the internal error as the reason it stopped.
fn finished(report: thread::Result<ImportReport>, last: Progress) -> ipc::ImportFinished {
    match report {
        Ok(report) => ipc::import_finished(&report),
        Err(_) => ipc::import_failed(last),
    }
}

/// Stops the scan or import that runs, if any.
#[tauri::command]
pub fn import_cancel(state: State<'_, AppState>) {
    state.imports.cancel();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panicked_import_still_reports_how_far_it_came() {
        let last = Progress {
            total: 5,
            done: 2,
            imported: 2,
            ..Progress::default()
        };
        let report = finished(Err(Box::new("the import failed")), last);
        assert_eq!(report.stopped, Some(ipc::StopCode::Failed));
        assert_eq!(report.progress, ipc::ImportProgress::from(last));
        let report = finished(Ok(ImportReport::default()), last);
        assert_eq!(report.stopped, None);
    }

    #[test]
    fn without_ffmpeg_no_folder_is_picked_or_scanned() {
        assert!(matches!(
            Imports::new(None, None).ensure_available(),
            Err(CommandError::ImportUnavailable)
        ));
    }

    #[test]
    fn only_the_latest_folder_choice_is_kept() {
        let imports = Imports::new(None, None);
        let first = imports.remember(PathBuf::from("one"));
        let second = imports.remember(PathBuf::from("two"));
        assert_ne!(first, second);
        assert!(matches!(
            imports.folder_path(first),
            Err(CommandError::InvalidInput)
        ));
        assert_eq!(imports.folder_path(second).unwrap(), PathBuf::from("two"));
    }

    #[test]
    fn stopping_cancels_what_runs_and_waits_for_it() {
        let imports = Imports::new(None, None);
        assert!(imports.stop(Duration::ZERO));

        let running = imports.begin().unwrap();
        let worker = thread::spawn(move || {
            while !running.cancel.is_cancelled() {
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(50));
            drop(running);
        });
        assert!(imports.stop(Duration::from_secs(5)));
        worker.join().unwrap();
        assert!(imports.begin().is_ok());
    }

    #[test]
    fn stopping_gives_up_on_an_operation_that_does_not_end() {
        let imports = Imports::new(None, None);
        let _held = imports.begin().unwrap();
        assert!(!imports.stop(Duration::from_millis(50)));
    }

    #[test]
    fn one_operation_runs_at_a_time_and_a_panic_ends_it() {
        let imports = Imports::new(None, None);
        let running = imports.begin().unwrap();
        assert!(matches!(imports.begin(), Err(CommandError::ImportRunning)));
        drop(running);
        let running = imports.begin().unwrap();
        let panicked = thread::spawn(move || {
            let _running = running;
            panic!("the import failed");
        })
        .join();
        assert!(panicked.is_err());
        assert!(imports.begin().is_ok());
    }
}
