// SPDX-License-Identifier: GPL-3.0-or-later
//! Import of folders the user picks. The path of a picked folder stays on this side; the
//! interface refers to it by an id, so it can never point the import at a path of its own.
use std::collections::HashMap;
use std::error::Error;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use spotless_audio::DecodeCheck;
use spotless_import::{
    Failure, ImportReport, Progress, Scan, ScanError, ScanLimits, folder_playlist, import, scan,
};
use spotless_ingest::{Ingest, Limits, Quarantine};
use spotless_sidecar::Toolset;
use spotless_storage::Library;

use crate::app::App;
use crate::journal;
use crate::shell::Event;
use crate::slot::{Running, Slot};
use crate::view::{self, CommandError};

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

/// What files are checked with: nothing until ffmpeg and ffprobe are found.
#[derive(Default)]
struct Checks {
    /// The tools until the first use, which needs the quarantine of an open library.
    tools: Option<Toolset>,
    ingest: Option<Arc<Ingest>>,
    /// Opened once: opening it again would remove the files of an import that still runs with
    /// the tools from before.
    quarantine: Option<Quarantine>,
}

fn quarantine(library: &Library) -> Result<Quarantine, CommandError> {
    let failed = |error: &(dyn Error + 'static)| {
        journal::failed("the quarantine could not be opened", error);
        CommandError::StorageFailed
    };
    let dir = library.quarantine_dir().map_err(|error| failed(&error))?;
    Quarantine::open(dir).map_err(|error| failed(&error))
}

pub(crate) struct Imports {
    checks: Mutex<Checks>,
    workers: usize,
    folders: Mutex<HashMap<u64, Folder>>,
    next_id: AtomicU64,
    /// A scan or an import; one runs at a time.
    running: Slot,
    /// The making of a cover from a picked picture.
    pub cover: Slot,
}

impl Imports {
    pub fn new() -> Self {
        let workers = thread::available_parallelism()
            .map_or(1, usize::from)
            .clamp(1, MAX_WORKERS);
        Self {
            checks: Mutex::default(),
            workers,
            folders: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            running: Slot::default(),
            cover: Slot::default(),
        }
    }

    fn checks(&self) -> MutexGuard<'_, Checks> {
        self.checks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Lets import use `tools` from now on.
    pub fn equip(&self, tools: Toolset) {
        let mut checks = self.checks();
        checks.tools = Some(tools);
        checks.ingest = None;
    }

    pub fn has_tools(&self) -> bool {
        let checks = self.checks();
        checks.tools.is_some() || checks.ingest.is_some()
    }

    /// Removes what an import that was killed left in the quarantine. What fails here fails again
    /// at the next import, which reports it.
    pub fn empty_quarantine(&self, library: &Library) {
        let mut checks = self.checks();
        if checks.quarantine.is_none() {
            checks.quarantine = quarantine(library).ok();
        }
    }

    /// Checks files in the quarantine of `library`, the only library this process opens.
    pub fn ingest(&self, library: &Library) -> Result<Arc<Ingest>, CommandError> {
        let mut checks = self.checks();
        if let Some(ingest) = &checks.ingest {
            return Ok(Arc::clone(ingest));
        }
        if checks.tools.is_none() {
            return Err(CommandError::ImportUnavailable);
        }
        let quarantine = match &checks.quarantine {
            Some(opened) => opened.clone(),
            None => checks.quarantine.insert(quarantine(library)?).clone(),
        };
        let tools = checks.tools.take().ok_or(CommandError::ImportUnavailable)?;
        let ingest = Arc::new(Ingest::new(
            tools,
            quarantine,
            Arc::new(DecodeCheck),
            Limits::default(),
            self.workers,
        ));
        checks.ingest = Some(Arc::clone(&ingest));
        Ok(ingest)
    }

    /// Gives the tools up after one of them did not run, so that they are looked for again and
    /// can be replaced. What still uses them holds them until it ends.
    pub fn drop_tools(&self) {
        let mut checks = self.checks();
        checks.tools = None;
        checks.ingest = None;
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

    /// What the last scan of the folder found, with the name of the folder.
    fn scanned(&self, id: u64) -> Result<(String, Arc<Scan>), CommandError> {
        self.folders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .and_then(|folder| Some((folder_name(&folder.path), folder.scan.clone()?)))
            .ok_or(CommandError::InvalidInput)
    }

    /// Dropped when another folder was chosen while this one was scanned.
    fn keep_scan(&self, id: u64, scan: Arc<Scan>) {
        if let Some(folder) = self
            .folders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(&id)
        {
            folder.scan = Some(scan);
        }
    }

    /// Cancels what runs and waits up to `timeout` for each to end, which also stops its ffmpeg
    /// and ffprobe processes: the exit of the application does not wait for other threads.
    /// Returns whether all ended in time.
    pub fn stop(&self, timeout: Duration) -> bool {
        self.cover.cancel();
        let ended = self.running.stop(timeout);
        self.cover.stop(timeout) && ended
    }

    pub fn begin(&self) -> Result<Running, CommandError> {
        self.running.begin().ok_or(CommandError::ImportRunning)
    }
}

impl App {
    /// What checks files for the open library, once ffmpeg was looked for.
    pub(crate) fn checker(&self) -> Result<Arc<Ingest>, CommandError> {
        let library = self.library.get()?;
        self.look_for_tools();
        self.imports.ingest(library)
    }

    /// Whether music can be imported, which takes an open library and ffmpeg. Asked before the
    /// user picks a folder that would be of no use.
    pub fn can_import(&self) -> Result<(), CommandError> {
        self.checker().map(drop)
    }

    /// Takes the folder the user picked as the one to scan and import.
    pub fn choose_import_folder(&self, folder: PathBuf) -> view::FolderChoice {
        let name = folder_name(&folder);
        let id = self.imports.remember(folder);
        view::FolderChoice { id, name }
    }

    pub fn scan_import_folder(&self, folder: u64) -> Result<view::ScanPreview, CommandError> {
        self.can_import()?;
        let path = self.imports.folder_path(folder)?;
        let library = self.library.get()?.root();
        let running = self.imports.begin()?;
        let limits = ScanLimits {
            max_file_bytes: Limits::default().max_bytes,
            ..ScanLimits::default()
        };
        let scanned = match scan(&path, Some(library), &limits, &running.cancel) {
            Ok(scanned) => Arc::new(scanned),
            Err(ScanError::Cancelled) => return Err(CommandError::ScanCancelled),
            Err(ScanError::Excluded) => return Err(CommandError::FolderReserved),
            Err(ScanError::NotAFolder) => return Err(CommandError::FolderUnavailable),
        };
        let preview = view::scan_preview(&scanned);
        self.imports.keep_scan(folder, scanned);
        Ok(preview)
    }

    /// Starts importing what the last scan of `folder` found, and with `playlist` makes a
    /// playlist of it afterwards. The shell hears of the progress, then of the report and of the
    /// change of the library.
    pub fn start_import(
        self: &Arc<Self>,
        folder: u64,
        storage: view::Storage,
        playlist: bool,
    ) -> Result<(), CommandError> {
        let library = Arc::clone(self.library.get()?);
        let ingest = self.imports.ingest(&library)?;
        let (name, scanned) = self.imports.scanned(folder)?;
        let running = self.imports.begin()?;
        let app = Arc::clone(self);
        thread::spawn(move || {
            let last = Mutex::new(Progress::default());
            // The interface leaves the import only on its report, so even a panic sends one.
            let report = panic::catch_unwind(AssertUnwindSafe(|| {
                let report = import(
                    &scanned.candidates,
                    &ingest,
                    &library,
                    storage.into(),
                    app.imports.workers,
                    &running.cancel,
                    &|progress| {
                        *last.lock().unwrap_or_else(PoisonError::into_inner) = progress;
                        app.shell.tell(Event::ImportProgress(progress.into()));
                    },
                );
                let made = playlist
                    .then(|| view::folder_playlist(folder_playlist(&library, &name, &report)));
                (report, made)
            }));
            // Released first: the interface may ask for another import or for new tools at once.
            drop(running);
            drop(ingest);
            if let Ok((report, _)) = &report {
                if a_tool_failed(report) {
                    app.imports.drop_tools();
                }
                write_down(report);
            }
            let last = *last.lock().unwrap_or_else(PoisonError::into_inner);
            app.shell
                .tell(Event::ImportFinished(finished(report, last, playlist)));
            app.shell.tell(Event::LibraryChanged);
        });
        Ok(())
    }

    /// Stops the scan or import that runs, if any.
    pub fn cancel_import(&self) {
        self.imports.running.cancel();
    }
}

fn write_down(report: &ImportReport) {
    journal::note(&summary(report));
    for (failure, cause) in &report.causes {
        journal::failed(first_of(*failure), &**cause);
    }
    if let Some(error) = &report.cover_failure {
        journal::failed("the first cover that could not be made", error);
    }
}

/// How the import ended, in numbers: the names of files stay out of the log.
fn summary(report: &ImportReport) -> String {
    let done = &report.progress;
    let because = |kind| {
        let same = |(_, failure): &&(PathBuf, Failure)| *failure == kind;
        report.failed.iter().filter(same).count()
    };
    let end = match report.stopped {
        Some(stop) => format!("stopped ({stop:?})"),
        None => "ended".to_owned(),
    };
    format!(
        "an import of {} files {end}: {} new, {} known, {} refused, {} failed (tool {}, file {}, library {})",
        done.total,
        done.imported,
        done.duplicates,
        done.refused,
        done.failed,
        because(Failure::Tool),
        because(Failure::Io),
        because(Failure::Storage),
    )
}

/// Says which failures of an import the cause that follows stands for.
fn first_of(failure: Failure) -> &'static str {
    match failure {
        Failure::Tool => "the first file ffmpeg or ffprobe did not run for",
        Failure::Io => "the first file that could not be read or checked",
        Failure::Storage => "the first file the library did not take",
    }
}

fn a_tool_failed(report: &ImportReport) -> bool {
    report
        .failed
        .iter()
        .any(|(_, failure)| *failure == Failure::Tool)
}

/// The report the interface gets, also when the import panicked: the counts reported last
/// and the internal error as the reason it stopped.
fn finished(
    report: thread::Result<(ImportReport, Option<view::FolderPlaylist>)>,
    last: Progress,
    playlist: bool,
) -> view::ImportFinished {
    match report {
        Ok((report, made)) => view::import_finished(&report, made),
        Err(_) => view::import_failed(last, playlist.then_some(view::FolderPlaylist::Skipped)),
    }
}

#[cfg(test)]
mod tests {
    use spotless_import::Stop;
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
        assert_eq!(report.playlist, Some(view::FolderPlaylist::Skipped));
        assert_eq!(report.stopped, Some(view::StopCode::Failed));
        assert_eq!(report.progress, view::ImportProgress::from(last));
        let report = finished(Ok((ImportReport::default(), None)), last, false);
        assert_eq!((report.stopped, report.playlist), (None, None));
    }

    #[test]
    fn an_import_is_logged_in_numbers_only() {
        let report = ImportReport {
            progress: Progress {
                total: 9,
                done: 4,
                imported: 1,
                duplicates: 0,
                refused: 1,
                failed: 2,
                updated: 0,
            },
            failed: vec![
                (PathBuf::from("Maria/a.mp3"), Failure::Tool),
                (PathBuf::from("Maria/b.mp3"), Failure::Io),
            ],
            stopped: Some(Stop::NoSpace),
            ..ImportReport::default()
        };
        assert_eq!(
            summary(&report),
            "an import of 9 files stopped (NoSpace): 1 new, 0 known, 1 refused, 2 failed (tool 1, file 1, library 0)"
        );
        let summary = summary(&ImportReport::default());
        assert!(summary.starts_with("an import of 0 files ended: "));
    }

    #[test]
    fn a_report_tells_when_a_tool_did_not_run() {
        let failed = |failure| ImportReport {
            failed: vec![(PathBuf::from("a.mp3"), failure)],
            ..ImportReport::default()
        };
        assert!(a_tool_failed(&failed(Failure::Tool)));
        assert!(!a_tool_failed(&failed(Failure::Io)));
        assert!(!a_tool_failed(&ImportReport::default()));
    }

    #[test]
    fn only_the_latest_folder_choice_is_kept() {
        let imports = Imports::new();
        let first = imports.remember(PathBuf::from("one"));
        let second = imports.remember(PathBuf::from("two"));
        assert_ne!(first, second);
        assert!(matches!(
            imports.folder_path(first),
            Err(CommandError::InvalidInput)
        ));
        assert_eq!(imports.folder_path(second).unwrap(), PathBuf::from("two"));
    }

    fn tools_in(dir: &Path) -> Toolset {
        for kind in [ToolKind::Ffmpeg, ToolKind::Ffprobe] {
            std::fs::write(dir.join(kind.file_name()), b"tool").unwrap();
        }
        Toolset::unpinned(dir).unwrap()
    }

    #[test]
    fn import_needs_ffmpeg_until_it_is_found_and_again_once_it_failed() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();
        let imports = Imports::new();
        let missing = || Some(CommandError::ImportUnavailable);
        assert_eq!(imports.ingest(&library).err(), missing());
        assert!(!imports.has_tools());

        imports.equip(tools_in(dir.path()));
        assert!(imports.has_tools());
        let first = imports.ingest(&library).unwrap();
        assert!(Arc::ptr_eq(&first, &imports.ingest(&library).unwrap()));
        assert!(imports.has_tools());

        imports.drop_tools();
        assert!(!imports.has_tools());
        assert_eq!(imports.ingest(&library).err(), missing());
    }

    #[test]
    fn tools_found_again_leave_the_files_of_a_running_import_alone() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();
        let imports = Imports::new();
        imports.equip(tools_in(dir.path()));
        let _running = imports.ingest(&library).unwrap();
        // The name of a work directory, as the import makes them.
        let work = library
            .quarantine_dir()
            .unwrap()
            .join("019b5f00-0000-7000-8000-000000000001");
        std::fs::create_dir(&work).unwrap();

        // What a cover does whose ffmpeg did not start.
        imports.drop_tools();
        let again = tempfile::tempdir().unwrap();
        imports.equip(tools_in(again.path()));
        imports.ingest(&library).unwrap();
        assert!(work.exists());
    }

    #[test]
    fn what_a_killed_import_left_goes_without_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();
        let work = library
            .quarantine_dir()
            .unwrap()
            .join("019b5f00-0000-7000-8000-000000000001");
        std::fs::create_dir(&work).unwrap();
        Imports::new().empty_quarantine(&library);
        assert!(!work.exists());
    }

    #[test]
    fn a_library_without_a_place_to_check_files_is_not_blamed_on_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();
        let quarantine = library.quarantine_dir().unwrap();
        std::fs::remove_dir_all(&quarantine).unwrap();
        std::fs::write(&quarantine, b"").unwrap();
        let imports = Imports::new();
        imports.equip(tools_in(dir.path()));
        assert_eq!(
            imports.ingest(&library).err(),
            Some(CommandError::StorageFailed)
        );

        std::fs::remove_file(&quarantine).unwrap();
        assert!(imports.ingest(&library).is_ok());
    }

    #[test]
    fn one_scan_or_import_runs_at_a_time() {
        let imports = Imports::new();
        let _running = imports.begin().unwrap();
        assert!(matches!(imports.begin(), Err(CommandError::ImportRunning)));
    }

    #[test]
    fn the_exit_stops_an_import_and_the_making_of_a_cover() {
        let imports = Imports::new();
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
