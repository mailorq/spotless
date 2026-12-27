// SPDX-License-Identifier: GPL-3.0-or-later
//! The ffmpeg and ffprobe import needs: whether they are there and, at the user's request,
//! installing the pinned build, downloaded or picked from disk (docs/decisions/ffmpeg-on-request.md). The webview
//! sends neither a link nor a path.
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use spotless_net::{ClientConfig, HttpClient, NetError};
use spotless_sidecar::{
    Build, Cancel, InstallError, TARGET, Toolset, build_for, install, remove_leftovers,
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use crate::commands::AppState;
use crate::dialogs;
use crate::ipc::{self, CommandError};
use crate::journal;
use crate::slot::Slot;

/// A folder with ffmpeg and ffprobe for development builds, which use them without a hash
/// check. Release builds only run the pinned build installed in the tool folder.
const DEV_TOOLS_VAR: &str = "SPOTLESS_TOOLS_DIR";
/// The host of the pinned link and the one it redirects to.
const HOSTS: [&str; 2] = ["github.com", "release-assets.githubusercontent.com"];
const DOWNLOAD_TIME_LIMIT: Duration = Duration::from_secs(60 * 60);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
const CANCEL_POLL: Duration = Duration::from_millis(100);
const PARTIAL_ARCHIVE: &str = "ffmpeg.zip.part";
/// Beside the archive. Held by the process that installs or cleans up.
const LOCK: &str = "lock";

pub struct Tools {
    build: Option<&'static Build>,
    /// Unknown when the application data folder is.
    folders: Option<Folders>,
    /// Tools of a developer, used without a check in place of the installed ones.
    unpinned: Option<PathBuf>,
    /// Held while the tool folder is read or replaced as a whole.
    looking: Mutex<()>,
    cleaned: AtomicBool,
    /// One installation at a time: they share the folders.
    pub running: Slot,
}

/// Shared by every process of the application, whatever library it has open.
struct Folders {
    installed: PathBuf,
    download: PathBuf,
}

/// The right to change the folders. Ends when the file is closed, also by a crash.
struct Claim {
    _file: File,
}

impl Folders {
    /// Refused while another process has the right.
    fn claim(&self) -> Result<Claim, CommandError> {
        let failed = |error: &io::Error| {
            journal::failed("the folder for ffmpeg could not be locked", error);
            write_error(error)
        };
        fs::create_dir_all(&self.download).map_err(|error| failed(&error))?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.download.join(LOCK))
            .map_err(|error| failed(&error))?;
        match file.try_lock() {
            Ok(()) => Ok(Claim { _file: file }),
            Err(TryLockError::WouldBlock) => Err(CommandError::ToolsBusy),
            Err(TryLockError::Error(error)) => Err(failed(&error)),
        }
    }
}

impl Tools {
    pub fn new(data: Option<&Path>) -> Self {
        Self {
            build: build_for(TARGET),
            folders: data.map(|data| Folders {
                installed: data.join("tools"),
                download: data.join("download"),
            }),
            unpinned: std::env::var_os(DEV_TOOLS_VAR)
                .filter(|_| cfg!(debug_assertions))
                .map(PathBuf::from),
            looking: Mutex::default(),
            cleaned: AtomicBool::new(false),
            running: Slot::default(),
        }
    }

    fn find(&self) -> Option<Toolset> {
        let found = match &self.unpinned {
            Some(dir) => Toolset::unpinned(dir),
            None => Toolset::installed(&self.folders.as_ref()?.installed, self.build?),
        };
        found
            .inspect_err(|error| journal::failed("ffmpeg and ffprobe are not available", error))
            .ok()
    }

    /// Removes, once, what an installation that was killed left behind.
    fn clean_up(&self) {
        let Some(folders) = &self.folders else {
            return;
        };
        // Every installation makes the folder first.
        if self.cleaned.load(Ordering::Relaxed) || !folders.download.is_dir() {
            return;
        }
        // Another process may be installing right now.
        let Ok(_claim) = folders.claim() else {
            return;
        };
        self.cleaned.store(true, Ordering::Relaxed);
        if let Err(error) = fs::remove_file(folders.download.join(PARTIAL_ARCHIVE))
            && error.kind() != ErrorKind::NotFound
        {
            journal::failed("an unfinished download could not be removed", &error);
        }
        if let Err(error) = remove_leftovers(&folders.installed) {
            journal::failed("an unfinished installation could not be removed", &error);
        }
    }

    fn status(&self, found: bool) -> ipc::ToolsStatus {
        let offered = self.build.filter(|_| self.folders.is_some());
        let state = if found {
            ipc::ToolsState::Ready
        } else if offered.is_some() {
            ipc::ToolsState::Missing
        } else {
            ipc::ToolsState::Unsupported
        };
        ipc::ToolsStatus {
            state,
            offer: offered.map(ipc::tools_offer),
        }
    }

    fn hold(&self) -> MutexGuard<'_, ()> {
        self.looking.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What an installation needs; without a build for the target there is nothing to install.
    fn target(&self) -> Result<(&'static Build, &Folders), CommandError> {
        self.build
            .zip(self.folders.as_ref())
            .ok_or(CommandError::InstallFailed)
    }
}

impl AppState {
    /// Finds the tools unless import has them. They are hashed as a whole, which takes seconds
    /// when the disk has not read them lately, so this never runs on the thread of the window.
    fn look_for_tools(&self) {
        let _looking = self.tools.hold();
        self.tools.clean_up();
        if !self.imports.has_tools()
            && let Some(tools) = self.tools.find()
        {
            self.imports.equip(tools);
        }
        if let Some(library) = self.library.opened() {
            // Empties the quarantine ahead of the first import; what fails here fails there again.
            let _ = self.imports.ingest(library);
        }
    }
}

/// Looks for the tools and waits for the answer. A second call waits for the first one.
pub async fn look(app: &AppHandle) {
    let app = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        app.state::<AppState>().look_for_tools();
    })
    .await;
}

fn write_error(error: &io::Error) -> CommandError {
    if error.kind() == ErrorKind::StorageFull {
        CommandError::NoSpace
    } else {
        CommandError::InstallFailed
    }
}

fn net_error(error: NetError) -> CommandError {
    journal::failed("ffmpeg could not be downloaded", &error);
    match error {
        NetError::Write(source) => write_error(&source),
        _ => CommandError::DownloadFailed,
    }
}

fn install_error(error: InstallError) -> CommandError {
    journal::failed("ffmpeg could not be installed", &error);
    match error {
        InstallError::WrongArchive => CommandError::WrongArchive,
        InstallError::Cancelled => CommandError::ToolsCancelled,
        InstallError::Io { source, .. } => write_error(&source),
    }
}

async fn cancelled(cancel: &Cancel) {
    while !cancel.is_cancelled() {
        tokio::time::sleep(CANCEL_POLL).await;
    }
}

/// Writes what `link` answers, at most `max_bytes`, to `target`.
async fn download(
    link: &str,
    max_bytes: u64,
    target: &Path,
    cancel: &Cancel,
    progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
) -> Result<(), CommandError> {
    let client = HttpClient::new(ClientConfig::new(&HOSTS)).map_err(net_error)?;
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder).map_err(|error| write_error(&error))?;
    }
    let mut file = File::create(target).map_err(|error| write_error(&error))?;
    tokio::select! {
        // Looked at first, so that a cancelled download sends nothing.
        biased;
        () = cancelled(cancel) => Err(CommandError::ToolsCancelled),
        result = client.download(link, &mut file, max_bytes, DOWNLOAD_TIME_LIMIT, progress) => {
            result.map(drop).map_err(net_error)
        }
    }
}

fn install_archive(
    archive: &Path,
    build: &Build,
    folder: &Path,
    cancel: &Cancel,
) -> Result<Toolset, CommandError> {
    install(archive, build, folder, cancel).map_err(install_error)?;
    Toolset::installed(folder, build).map_err(|error| {
        journal::failed("the installed ffmpeg cannot be used", &error);
        CommandError::InstallFailed
    })
}

/// Which progress reports reach the interface: a few a second and the last one.
#[derive(Default)]
struct Throttle(Option<Instant>);

impl Throttle {
    fn due(&mut self, now: Instant, last: bool) -> bool {
        let due = last
            || self
                .0
                .is_none_or(|sent| now.duration_since(sent) >= PROGRESS_INTERVAL);
        if due {
            self.0 = Some(now);
        }
        due
    }
}

fn report(app: &AppHandle, phase: ipc::ToolsPhase, received: u64, total: u64) {
    let progress = ipc::ToolsProgress {
        phase,
        received,
        total,
    };
    let _ = app.emit("tools://progress", progress);
}

/// Checks and unpacks `archive` off the async runtime and lets import use the tools.
async fn set_up(
    app: &AppHandle,
    state: &AppState,
    archive: PathBuf,
    cancel: Cancel,
    _claim: &Claim,
) -> Result<(), CommandError> {
    let (build, _) = state.tools.target()?;
    report(app, ipc::ToolsPhase::Installing, 0, build.archive_bytes);
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (build, folders) = state.tools.target()?;
        let _looking = state.tools.hold();
        let tools = install_archive(&archive, build, &folders.installed, &cancel)?;
        state.imports.equip(tools);
        Ok(())
    })
    .await
    .map_err(|_| CommandError::InstallFailed)?
}

#[tauri::command]
pub async fn tools_status(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ipc::ToolsStatus, CommandError> {
    look(&app).await;
    Ok(state.tools.status(state.imports.has_tools()))
}

/// Downloads the pinned build and installs it. Progress arrives as `tools://progress` events.
#[tauri::command]
pub async fn tools_download(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), CommandError> {
    let (build, folders) = state.tools.target()?;
    // Nothing is fetched for a library that cannot take music.
    state.library.get()?;
    let running = state.tools.running.begin().ok_or(CommandError::ToolsBusy)?;
    let claim = folders.claim()?;
    // Tools in use cannot be replaced, and there is no need to.
    look(&app).await;
    if state.imports.has_tools() {
        return Ok(());
    }
    let archive = folders.download.join(PARTIAL_ARCHIVE);
    let throttle = Mutex::new(Throttle::default());
    let progress = {
        let app = app.clone();
        move |received, _| {
            let last = received >= build.archive_bytes;
            let due = throttle
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .due(Instant::now(), last);
            if due {
                report(
                    &app,
                    ipc::ToolsPhase::Downloading,
                    received,
                    build.archive_bytes,
                );
            }
        }
    };
    let cancel = &running.cancel;
    let result = match download(build.url, build.archive_bytes, &archive, cancel, &progress).await {
        Ok(()) => set_up(&app, &state, archive.clone(), cancel.clone(), &claim).await,
        Err(error) => Err(error),
    };
    let _ = fs::remove_file(&archive);
    result
}

/// Installs the pinned build from an archive the user picks. False when the dialog was closed.
#[tauri::command]
pub async fn tools_pick_archive(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<bool, CommandError> {
    let (_, folders) = state.tools.target()?;
    state.library.get()?;
    let running = state.tools.running.begin().ok_or(CommandError::ToolsBusy)?;
    look(&app).await;
    if state.imports.has_tools() {
        return Ok(true);
    }
    let picked = dialogs::pick(&window, |dialog| {
        dialog.add_filter("zip", &["zip"]).pick_file()
    })
    .await?;
    let Some(archive) = picked else {
        return Ok(false);
    };
    let claim = folders.claim()?;
    // Another window may have installed them while the dialog was open.
    look(&app).await;
    if state.imports.has_tools() {
        return Ok(true);
    }
    set_up(&app, &state, archive, running.cancel.clone(), &claim).await?;
    Ok(true)
}

/// Stops the download or installation that runs, if any.
#[tauri::command]
pub fn tools_cancel(state: State<'_, AppState>) {
    state.tools.running.cancel();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use spotless_core::check_url;
    use spotless_sidecar::{BUILDS, ToolKind};
    use spotless_storage::Library;

    use super::*;
    use crate::import::Imports;
    use crate::listening::Listening;
    use crate::location::Location;

    fn run<T>(future: impl Future<Output = T>) -> T {
        tauri::async_runtime::block_on(future)
    }

    #[test]
    fn every_pinned_link_is_one_the_client_may_open() {
        for build in BUILDS {
            assert!(check_url(build.url, &HOSTS).is_ok(), "{}", build.url);
        }
    }

    #[test]
    fn a_link_to_another_host_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("download").join(PARTIAL_ARCHIVE);
        let result = run(download(
            "https://example.org/ffmpeg.zip",
            1,
            &target,
            &Cancel::new(),
            &|_, _| {},
        ));
        assert_eq!(result, Err(CommandError::DownloadFailed));
    }

    #[test]
    fn a_cancelled_download_ends_without_a_request() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = Cancel::new();
        cancel.cancel();
        let result = run(download(
            "https://github.com/ffmpeg.zip",
            1,
            &dir.path().join(PARTIAL_ARCHIVE),
            &cancel,
            &|_, _| panic!("nothing was asked for"),
        ));
        assert_eq!(result, Err(CommandError::ToolsCancelled));
    }

    #[test]
    fn a_full_disk_has_its_own_code() {
        let full = || io::Error::from(ErrorKind::StorageFull);
        assert_eq!(net_error(NetError::Write(full())), CommandError::NoSpace);
        assert_eq!(
            install_error(InstallError::Io {
                path: PathBuf::new(),
                source: full()
            }),
            CommandError::NoSpace
        );
        assert_eq!(
            net_error(NetError::Unreachable),
            CommandError::DownloadFailed
        );
        assert_eq!(
            install_error(InstallError::WrongArchive),
            CommandError::WrongArchive
        );
    }

    #[test]
    fn an_archive_that_is_not_the_pinned_one_is_named_as_such() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("other.zip");
        fs::write(&archive, b"not the build").unwrap();
        let folder = dir.path().join("tools");
        let build = &BUILDS[0];
        let result = install_archive(&archive, build, &folder, &Cancel::new());
        assert!(matches!(result, Err(CommandError::WrongArchive)));
        assert!(!folder.exists());
    }

    #[test]
    fn without_a_data_folder_nothing_is_offered() {
        let tools = Tools::new(None);
        assert_eq!(tools.status(false).state, ipc::ToolsState::Unsupported);
        assert_eq!(tools.status(false).offer, None);
        assert!(matches!(tools.target(), Err(CommandError::InstallFailed)));
    }

    #[cfg(windows)]
    #[test]
    fn missing_tools_are_offered_with_their_size_and_license() {
        let dir = tempfile::tempdir().unwrap();
        let status = Tools::new(Some(dir.path())).status(false);
        assert_eq!(status.state, ipc::ToolsState::Missing);
        let offer = status.offer.unwrap();
        assert_eq!(offer.download_bytes, BUILDS[0].archive_bytes);
        assert!(offer.installed_bytes > offer.download_bytes);
        assert_eq!(offer.license, "LGPL-3.0-or-later");
    }

    fn state_with(data: &Path, tools: &Path) -> AppState {
        AppState::new(
            None,
            Arc::default(),
            Location::new(None),
            Arc::default(),
            Imports::new(),
            Tools {
                unpinned: Some(tools.to_path_buf()),
                ..Tools::new(Some(data))
            },
            Listening::start(None),
        )
    }

    #[test]
    fn tools_that_come_or_go_while_the_application_runs_are_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("mine");
        let state = state_with(dir.path(), &folder);
        state.look_for_tools();
        assert!(!state.imports.has_tools());

        fs::create_dir(&folder).unwrap();
        for kind in [ToolKind::Ffmpeg, ToolKind::Ffprobe] {
            fs::write(folder.join(kind.file_name()), b"tool").unwrap();
        }
        state.look_for_tools();
        assert!(state.imports.has_tools());
        // Found before there is a library, used once one opens.
        let library = Library::create(dir.path().join("library")).unwrap();
        state.bind(library).unwrap();
        let library = Arc::clone(state.library.opened().unwrap());
        assert!(state.imports.ingest(&library).is_ok());

        state.imports.drop_tools();
        fs::remove_file(folder.join(ToolKind::Ffprobe.file_name())).unwrap();
        state.look_for_tools();
        assert!(!state.imports.has_tools());
    }

    #[test]
    fn what_a_killed_installation_left_goes_unless_another_process_installs() {
        let dir = tempfile::tempdir().unwrap();
        let state = state_with(dir.path(), &dir.path().join("mine"));
        let left = [
            dir.path().join("download").join(PARTIAL_ARCHIVE),
            dir.path().join("tools.new").join("ffmpeg.exe"),
            dir.path().join("tools.old").join("ffmpeg.exe"),
        ];
        let kept = [
            dir.path().join("download").join("other.zip"),
            dir.path().join("tools").join("ffmpeg.exe"),
        ];
        for file in left.iter().chain(&kept) {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, b"part").unwrap();
        }
        // A lock taken through another handle stands for the other process.
        let folders = state.tools.folders.as_ref().unwrap();
        let other = folders.claim().unwrap();
        assert!(matches!(folders.claim(), Err(CommandError::ToolsBusy)));
        state.look_for_tools();
        assert!(left.iter().all(|file| file.exists()));

        drop(other);
        state.look_for_tools();
        assert!(
            left[1..]
                .iter()
                .all(|file| !file.parent().unwrap().exists())
        );
        assert!(!left[0].exists());
        assert!(kept.iter().all(|file| file.exists()));

        // Later on the file is that of a download of this process.
        fs::write(&left[0], b"part").unwrap();
        state.look_for_tools();
        assert!(left[0].exists());
    }

    #[test]
    fn progress_is_reported_a_few_times_a_second_and_at_the_end() {
        let start = Instant::now();
        let mut throttle = Throttle::default();
        assert!(throttle.due(start, false));
        assert!(!throttle.due(start + PROGRESS_INTERVAL / 2, false));
        assert!(throttle.due(start + PROGRESS_INTERVAL, false));
        assert!(throttle.due(start + PROGRESS_INTERVAL, true));
    }
}
