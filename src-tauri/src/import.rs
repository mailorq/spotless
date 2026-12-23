// SPDX-License-Identifier: GPL-3.0-or-later
//! Import of folders the user picks. The path of a picked folder stays on this side; the
//! webview refers to it by an id, so it can never point the import at a path of its own.
use std::collections::HashMap;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

use spotless_audio::DecodeCheck;
use spotless_import::{
    ImportReport, Progress, Scan, ScanError, ScanLimits, folder_playlist, import, scan,
};
use spotless_ingest::{Ingest, Limits, Quarantine};
use spotless_sidecar::Toolset;
use spotless_storage::Library;
use tauri::{AppHandle, Emitter, State, WebviewWindow};

use crate::commands::AppState;
use crate::dialogs;
use crate::ipc::{self, CommandError};
use crate::slot::{Running, Slot};

/// Files checked at once, each with its own ffmpeg and ffprobe processes.
const MAX_WORKERS: usize = 4;

struct Folder {
    path: PathBuf,
    scan: Option<Arc<Scan>>,
}

/// The name the interface shows for a folder; a drive has none, so its path stands in.
fn folder_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy())
        .into_owned()
}

pub struct Imports {
    /// Where files are checked; unknown until a library is open.
    quarantine: OnceLock<PathBuf>,
    /// Tools found before a library opened, enabled once one does.
    waiting: Mutex<Option<Toolset>>,
    /// Set once ffmpeg and ffprobe are there, at the start or when they get installed.
    ingest: OnceLock<Arc<Ingest>>,
    workers: usize,
    folders: Mutex<HashMap<u64, Folder>>,
    next_id: AtomicU64,
    /// A scan or an import; one runs at a time.
    running: Slot,
    /// The making of a cover from a picked picture.
    pub(crate) cover: Slot,
}

impl Imports {
    pub fn new(tools: Option<Toolset>) -> Self {
        let workers = thread::available_parallelism()
            .map_or(1, usize::from)
            .clamp(1, MAX_WORKERS);
        Self {
            quarantine: OnceLock::new(),
            waiting: Mutex::new(tools),
            ingest: OnceLock::new(),
            workers,
            folders: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            running: Slot::default(),
            cover: Slot::default(),
        }
    }

    /// Checks files in the quarantine of `library` from now on, with the tools found earlier.
    pub fn attach(&self, library: &Library) {
        match library.quarantine_dir() {
            Ok(dir) => {
                let _ = self.quarantine.set(dir);
            }
            Err(error) => {
                eprintln!("the quarantine could not be opened: {error}");
                return;
            }
        }
        let waiting = self
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(tools) = waiting {
            // The reason is logged; import then stays unavailable.
            let _ = self.enable(tools);
        }
    }

    /// Lets import use `tools` from now on. Fails when there is no place to check files.
    pub fn enable(&self, tools: Toolset) -> Result<(), CommandError> {
        let Some(dir) = self.quarantine.get() else {
            return Err(CommandError::LibraryUnavailable);
        };
        if self.ingest.get().is_some() {
            return Ok(());
        }
        let quarantine = Quarantine::open(dir.clone()).map_err(|error| {
            eprintln!("the quarantine could not be opened: {error}");
            CommandError::StorageFailed
        })?;
        let _ = self.ingest.set(Arc::new(Ingest::new(
            tools,
            quarantine,
            Arc::new(DecodeCheck),
            Limits::default(),
            self.workers,
        )));
        Ok(())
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
        self.ingest().map(drop)
    }

    pub(crate) fn ingest(&self) -> Result<Arc<Ingest>, CommandError> {
        self.ingest
            .get()
            .cloned()
            .ok_or(CommandError::ImportUnavailable)
    }

    /// Cancels what runs and waits up to `timeout` for each to end, which also stops its ffmpeg
    /// and ffprobe processes: the exit of the application does not wait for other threads.
    /// Returns whether all ended in time.
    pub fn stop(&self, timeout: Duration) -> bool {
        self.cover.cancel();
        let ended = self.running.stop(timeout);
        self.cover.stop(timeout) && ended
    }

    fn begin(&self) -> Result<Running, CommandError> {
        self.running.begin().ok_or(CommandError::ImportRunning)
    }
}

#[tauri::command]
pub async fn import_choose_folder(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<Option<ipc::FolderChoice>, CommandError> {
    state.imports.ensure_available()?;
    let picked = dialogs::pick(&window, |dialog| dialog.pick_folder())
        .await
        .map_err(|_| CommandError::FolderUnavailable)?;
    let Some(path) = picked else {
        return Ok(None);
    };
    let name = folder_name(&path);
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
    let library = state.library.get()?.root().to_path_buf();
    let running = imports.begin()?;
    let limits = ScanLimits {
        max_file_bytes: Limits::default().max_bytes,
        ..ScanLimits::default()
    };
    let scanned = tauri::async_runtime::spawn_blocking(move || {
        scan(&path, Some(&library), &limits, &running.cancel)
    })
    .await;
    let scanned = match scanned {
        Ok(Ok(scanned)) => Arc::new(scanned),
        Ok(Err(ScanError::Cancelled)) => return Err(CommandError::ScanCancelled),
        Ok(Err(ScanError::Excluded)) => return Err(CommandError::FolderReserved),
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

/// Starts importing what the last scan of `folder` found, and with `playlist` makes a playlist
/// of it afterwards. Progress arrives as
/// `import://progress` events, the report as `import://finished`, and `library://changed`
/// follows.
#[tauri::command]
pub fn import_start(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: u64,
    storage: ipc::Storage,
    playlist: bool,
) -> Result<(), CommandError> {
    let library = Arc::clone(state.library.get()?);
    let imports = &state.imports;
    let ingest = imports.ingest()?;
    let (name, scanned) = imports
        .folders
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&folder)
        .and_then(|folder| Some((folder_name(&folder.path), folder.scan.clone()?)))
        .ok_or(CommandError::InvalidInput)?;
    let running = imports.begin()?;
    let workers = imports.workers;
    thread::spawn(move || {
        let last = Mutex::new(Progress::default());
        // The interface leaves the import only on its report, so even a panic sends one.
        let report = panic::catch_unwind(AssertUnwindSafe(|| {
            let report = import(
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
            );
            let made =
                playlist.then(|| ipc::folder_playlist(folder_playlist(&library, &name, &report)));
            (report, made)
        }));
        drop(running);
        let last = *last.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = app.emit("import://finished", finished(report, last, playlist));
        let _ = app.emit("library://changed", ());
    });
    Ok(())
}

/// The report the interface gets, also when the import panicked: the counts reported last
/// and the internal error as the reason it stopped.
fn finished(
    report: thread::Result<(ImportReport, Option<ipc::FolderPlaylist>)>,
    last: Progress,
    playlist: bool,
) -> ipc::ImportFinished {
    match report {
        Ok((report, made)) => ipc::import_finished(&report, made),
        Err(_) => ipc::import_failed(last, playlist.then_some(ipc::FolderPlaylist::Skipped)),
    }
}

/// Stops the scan or import that runs, if any.
#[tauri::command]
pub fn import_cancel(state: State<'_, AppState>) {
    state.imports.running.cancel();
}

#[cfg(test)]
mod tests {
    use spotless_sidecar::ToolKind;

    use super::*;

    #[test]
    fn a_panicked_import_still_reports_how_far_it_came() {
        let last = Progress {
            total: 5,
            done: 2,
            imported: 2,
            ..Progress::default()
        };
        let report = finished(Err(Box::new("the import failed")), last, true);
        assert_eq!(report.playlist, Some(ipc::FolderPlaylist::Skipped));
        assert_eq!(report.stopped, Some(ipc::StopCode::Failed));
        assert_eq!(report.progress, ipc::ImportProgress::from(last));
        let report = finished(Ok((ImportReport::default(), None)), last, false);
        assert_eq!((report.stopped, report.playlist), (None, None));
    }

    #[test]
    fn without_ffmpeg_no_folder_is_picked_or_scanned() {
        assert!(matches!(
            Imports::new(None).ensure_available(),
            Err(CommandError::ImportUnavailable)
        ));
    }

    #[test]
    fn only_the_latest_folder_choice_is_kept() {
        let imports = Imports::new(None);
        let first = imports.remember(PathBuf::from("one"));
        let second = imports.remember(PathBuf::from("two"));
        assert_ne!(first, second);
        assert!(matches!(
            imports.folder_path(first),
            Err(CommandError::InvalidInput)
        ));
        assert_eq!(imports.folder_path(second).unwrap(), PathBuf::from("two"));
    }

    fn tools_in(dir: &std::path::Path) -> Toolset {
        for kind in [ToolKind::Ffmpeg, ToolKind::Ffprobe] {
            std::fs::write(dir.join(kind.file_name()), b"tool").unwrap();
        }
        Toolset::unpinned(dir).unwrap()
    }

    #[test]
    fn tools_do_not_enable_import_without_a_place_to_check_files() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            Imports::new(None).enable(tools_in(dir.path())),
            Err(CommandError::LibraryUnavailable)
        );

        let library = Library::create(dir.path().join("library")).unwrap();
        let imports = Imports::new(None);
        imports.attach(&library);
        let quarantine = library.quarantine_dir().unwrap();
        std::fs::remove_dir_all(&quarantine).unwrap();
        std::fs::write(&quarantine, b"").unwrap();
        assert_eq!(
            imports.enable(tools_in(dir.path())),
            Err(CommandError::StorageFailed)
        );
        assert!(imports.ensure_available().is_err());
    }

    #[test]
    fn tools_found_before_the_library_are_used_once_it_opens() {
        let dir = tempfile::tempdir().unwrap();
        let tools = tempfile::tempdir().unwrap();
        let imports = Imports::new(Some(tools_in(tools.path())));
        assert!(imports.ensure_available().is_err());
        imports.attach(&Library::create(dir.path().join("library")).unwrap());
        assert!(imports.ensure_available().is_ok());
    }

    #[test]
    fn one_scan_or_import_runs_at_a_time() {
        let imports = Imports::new(None);
        let _running = imports.begin().unwrap();
        assert!(matches!(imports.begin(), Err(CommandError::ImportRunning)));
    }

    #[test]
    fn the_exit_stops_an_import_and_the_making_of_a_cover() {
        let imports = Imports::new(None);
        let workers = [imports.begin().unwrap(), imports.cover.begin().unwrap()].map(|running| {
            thread::spawn(move || {
                while !running.cancel.is_cancelled() {
                    thread::sleep(Duration::from_millis(5));
                }
            })
        });
        assert!(imports.stop(Duration::from_secs(5)));
        for worker in workers {
            worker.join().unwrap();
        }
        let _held = imports.cover.begin().unwrap();
        assert!(!imports.stop(Duration::from_millis(20)));
    }
}
