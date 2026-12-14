// SPDX-License-Identifier: GPL-3.0-or-later
//! The ffmpeg and ffprobe import needs: whether they are there and, at the user's request,
//! installing the pinned build, downloaded or picked from disk (decision 0019). The webview
//! sends neither a link nor a path.
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use spotless_net::{ClientConfig, HttpClient, NetError};
use spotless_sidecar::{Build, Cancel, InstallError, TARGET, Toolset, build_for, install};
use tauri::{AppHandle, Emitter, State, WebviewWindow};

use crate::commands::AppState;
use crate::dialogs;
use crate::ipc::{self, CommandError};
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

pub struct Tools {
    build: Option<&'static Build>,
    /// Unknown when the application data folder is.
    folders: Option<Folders>,
    found: AtomicBool,
    /// One installation at a time: they share the folders.
    pub running: Slot,
}

struct Folders {
    installed: PathBuf,
    download: PathBuf,
}

impl Tools {
    pub fn new(data: Option<&Path>) -> Self {
        Self {
            build: build_for(TARGET),
            folders: data.map(|data| Folders {
                installed: data.join("tools"),
                download: data.join("download"),
            }),
            found: AtomicBool::new(false),
            running: Slot::default(),
        }
    }

    /// Opens the tools there are at the start of the application.
    pub fn find(&self) -> Option<Toolset> {
        let found = match std::env::var_os(DEV_TOOLS_VAR) {
            Some(dir) if cfg!(debug_assertions) => Toolset::unpinned(Path::new(&dir)),
            _ => Toolset::installed(&self.folders.as_ref()?.installed, self.build?),
        };
        let tools = found
            .inspect_err(|error| eprintln!("ffmpeg and ffprobe are not available: {error}"))
            .ok()?;
        self.found.store(true, Ordering::Relaxed);
        Some(tools)
    }

    fn found(&self) -> bool {
        self.found.load(Ordering::Relaxed)
    }

    fn status(&self) -> ipc::ToolsStatus {
        let offered = self.build.filter(|_| self.folders.is_some());
        let state = if self.found() {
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

    /// What an installation needs; without a build for the target there is nothing to install.
    fn target(&self) -> Result<(&'static Build, &Folders), CommandError> {
        self.build
            .zip(self.folders.as_ref())
            .ok_or(CommandError::InstallFailed)
    }
}

fn write_error(error: &io::Error) -> CommandError {
    if error.kind() == ErrorKind::StorageFull {
        CommandError::NoSpace
    } else {
        CommandError::InstallFailed
    }
}

fn net_error(error: NetError) -> CommandError {
    eprintln!("ffmpeg could not be downloaded: {error}");
    match error {
        NetError::Write(source) => write_error(&source),
        _ => CommandError::DownloadFailed,
    }
}

fn install_error(error: InstallError) -> CommandError {
    eprintln!("ffmpeg could not be installed: {error}");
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
        eprintln!("the installed ffmpeg cannot be used: {error}");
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
) -> Result<(), CommandError> {
    let (build, folders) = state.tools.target()?;
    let folder = folders.installed.clone();
    report(app, ipc::ToolsPhase::Installing, 0, build.archive_bytes);
    let tools = tauri::async_runtime::spawn_blocking(move || {
        install_archive(&archive, build, &folder, &cancel)
    })
    .await
    .map_err(|_| CommandError::InstallFailed)??;
    state.imports.enable(tools)?;
    state.tools.found.store(true, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
pub fn tools_status(state: State<'_, AppState>) -> ipc::ToolsStatus {
    state.tools.status()
}

/// Downloads the pinned build and installs it. Progress arrives as `tools://progress` events.
#[tauri::command]
pub async fn tools_download(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), CommandError> {
    let (build, folders) = state.tools.target()?;
    // Nothing is fetched for a library that cannot take music.
    state.library.as_ref().map_err(|error| *error)?;
    let running = state.tools.running.begin().ok_or(CommandError::ToolsBusy)?;
    // Tools in use cannot be replaced, and there is no need to.
    if state.tools.found() {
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
        Ok(()) => set_up(&app, &state, archive.clone(), cancel.clone()).await,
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
    state.tools.target()?;
    state.library.as_ref().map_err(|error| *error)?;
    let running = state.tools.running.begin().ok_or(CommandError::ToolsBusy)?;
    if state.tools.found() {
        return Ok(true);
    }
    let picked = dialogs::pick(&window, |dialog| {
        dialog.add_filter("zip", &["zip"]).pick_file()
    })
    .await
    .map_err(|_| CommandError::InstallFailed)?;
    let Some(archive) = picked else {
        return Ok(false);
    };
    set_up(&app, &state, archive, running.cancel.clone()).await?;
    Ok(true)
}

/// Stops the download or installation that runs, if any.
#[tauri::command]
pub fn tools_cancel(state: State<'_, AppState>) {
    state.tools.running.cancel();
}

#[cfg(test)]
mod tests {
    use spotless_core::check_url;
    use spotless_sidecar::BUILDS;

    use super::*;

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
        assert_eq!(tools.status().state, ipc::ToolsState::Unsupported);
        assert_eq!(tools.status().offer, None);
        assert!(matches!(tools.target(), Err(CommandError::InstallFailed)));
    }

    #[cfg(windows)]
    #[test]
    fn missing_tools_are_offered_with_their_size_and_license() {
        let dir = tempfile::tempdir().unwrap();
        let status = Tools::new(Some(dir.path())).status();
        assert_eq!(status.state, ipc::ToolsState::Missing);
        let offer = status.offer.unwrap();
        assert_eq!(offer.download_bytes, BUILDS[0].archive_bytes);
        assert!(offer.installed_bytes > offer.download_bytes);
        assert_eq!(offer.license, "LGPL-3.0-or-later");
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
