// SPDX-License-Identifier: GPL-3.0-or-later
//! The ffmpeg and ffprobe import needs: whether they are there and, at the user's request,
//! installing the pinned build, downloaded or picked from disk
//! (docs/decisions/ffmpeg-on-request.md). The interface sends neither a link nor a path.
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

use crate::app::App;
use crate::journal;
use crate::shell::Event;
use crate::slot::{Running, Slot, cancelled};
use crate::view::{self, CommandError};

/// A folder with ffmpeg and ffprobe for development builds, which use them without a hash
/// check. Release builds only run the pinned build installed in the tool folder.
const DEV_TOOLS_VAR: &str = "SPOTLESS_TOOLS_DIR";
/// The host of the pinned link and the one it redirects to.
pub const GITHUB_HOSTS: [&str; 2] = ["github.com", "release-assets.githubusercontent.com"];
const DOWNLOAD_TIME_LIMIT: Duration = Duration::from_secs(60 * 60);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
const PARTIAL_ARCHIVE: &str = "ffmpeg.zip.part";
/// Beside the archive. Held by the process that installs or cleans up.
const LOCK: &str = "lock";

pub(crate) struct Tools {
    build: Option<&'static Build>,
    /// Unknown when the application data folder is.
    folders: Option<Folders>,
    /// Tools of a developer, used without a check in place of the installed ones.
    unpinned: Option<PathBuf>,
    /// Held while the tool folder is read or replaced as a whole.
    looking: Mutex<()>,
    cleaned: AtomicBool,
    /// The last check of the content found no usable tools, so a look at the folder is no answer.
    refused: AtomicBool,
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
            refused: AtomicBool::new(false),
            running: Slot::default(),
        }
    }

    fn find(&self) -> Option<Toolset> {
        let found = match &self.unpinned {
            Some(dir) => Toolset::unpinned(dir),
            None => Toolset::installed(&self.folders.as_ref()?.installed, self.build?),
        };
        self.refused.store(found.is_err(), Ordering::Relaxed);
        found
            .inspect_err(|error| journal::failed("ffmpeg and ffprobe are not available", error))
            .ok()
    }

    /// Whether the installed tools seem to be there, without reading them.
    fn seem_installed(&self) -> bool {
        self.unpinned.is_none()
            && !self.refused.load(Ordering::Relaxed)
            && self
                .target()
                .is_ok_and(|(build, folders)| Toolset::looks_installed(&folders.installed, build))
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

    fn status(&self, found: bool) -> view::ToolsStatus {
        let offered = self.build.filter(|_| self.folders.is_some());
        let state = if found {
            view::ToolsState::Ready
        } else if offered.is_some() {
            view::ToolsState::Missing
        } else {
            view::ToolsState::Unsupported
        };
        view::ToolsStatus {
            state,
            offer: offered.map(view::tools_offer),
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

/// The right to install the tools, for as long as it lives.
pub struct Installation(Running);

impl App {
    /// Finds and checks the tools unless import has them. A second call waits for the first one.
    /// They are hashed as a whole, which takes seconds when the disk has not read them lately, so
    /// this is left to the first use.
    pub(crate) fn look_for_tools(&self) {
        let _looking = self.tools.hold();
        self.tools.clean_up();
        if !self.imports.has_tools()
            && let Some(tools) = self.tools.find()
        {
            self.imports.equip(tools);
        }
    }

    /// Removes what an installation that was killed left behind.
    pub(crate) fn clean_up_tools(&self) {
        let _looking = self.tools.hold();
        self.tools.clean_up();
    }

    pub fn tools_status(&self) -> view::ToolsStatus {
        let found = self.imports.has_tools() || self.tools.seem_installed() || {
            self.look_for_tools();
            self.imports.has_tools()
        };
        self.tools.status(found)
    }

    /// Starts an installation; `None` when the tools are there. Tools in use cannot be replaced,
    /// and there is no need to.
    pub fn begin_installation(&self) -> Result<Option<Installation>, CommandError> {
        self.tools.target()?;
        // Nothing is fetched for a library that cannot take music.
        self.library.get()?;
        let running = self.tools.running.begin().ok_or(CommandError::ToolsBusy)?;
        self.look_for_tools();
        Ok((!self.imports.has_tools()).then_some(Installation(running)))
    }

    /// Downloads the pinned build and installs it. The shell hears of the progress.
    pub fn download_tools(&self) -> Result<(), CommandError> {
        let Some(installation) = self.begin_installation()? else {
            return Ok(());
        };
        self.with_claim(|build, folders| {
            let archive = folders.download.join(PARTIAL_ARCHIVE);
            let cancel = &installation.0.cancel;
            let result = self
                .fetch(build, &archive, cancel)
                .and_then(|()| self.set_up(build, folders, &archive, cancel));
            let _ = fs::remove_file(&archive);
            result
        })
    }

    /// Installs the pinned build from an archive the user picked.
    pub fn install_tools(
        &self,
        installation: Installation,
        archive: &Path,
    ) -> Result<(), CommandError> {
        self.with_claim(|build, folders| {
            self.set_up(build, folders, archive, &installation.0.cancel)
        })
    }

    /// Runs `install` with the folders kept from other processes, unless one of them has
    /// installed the tools meanwhile.
    fn with_claim(
        &self,
        install: impl FnOnce(&Build, &Folders) -> Result<(), CommandError>,
    ) -> Result<(), CommandError> {
        let (build, folders) = self.tools.target()?;
        let _claim = folders.claim()?;
        self.look_for_tools();
        if self.imports.has_tools() {
            return Ok(());
        }
        install(build, folders)
    }

    fn fetch(&self, build: &Build, archive: &Path, cancel: &Cancel) -> Result<(), CommandError> {
        let throttle = Mutex::new(Throttle::default());
        let total = build.archive_bytes;
        let progress = |received, _| {
            let due = throttle
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .due(Instant::now(), received >= total);
            if due {
                self.report(view::ToolsPhase::Downloading, received, total);
            }
        };
        download(build.url, total, archive, cancel, &progress)
    }

    /// Stops the download or installation that runs, if any.
    pub fn cancel_tools(&self) {
        self.tools.running.cancel();
    }

    /// Checks and unpacks `archive` and lets import use the tools.
    fn set_up(
        &self,
        build: &Build,
        folders: &Folders,
        archive: &Path,
        cancel: &Cancel,
    ) -> Result<(), CommandError> {
        self.report(view::ToolsPhase::Installing, 0, build.archive_bytes);
        let _looking = self.tools.hold();
        let tools = install_archive(archive, build, &folders.installed, cancel)?;
        self.imports.equip(tools);
        Ok(())
    }

    fn report(&self, phase: view::ToolsPhase, received: u64, total: u64) {
        let progress = view::ToolsProgress {
            phase,
            received,
            total,
        };
        self.shell.tell(Event::ToolsProgress(progress));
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

/// Writes what `link` answers, at most `max_bytes`, to `target`.
fn download(
    link: &str,
    max_bytes: u64,
    target: &Path,
    cancel: &Cancel,
    progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
) -> Result<(), CommandError> {
    // The client belongs to the runtime it is made in.
    on_own_runtime(async {
        let client = HttpClient::new(ClientConfig::new(&GITHUB_HOSTS)).map_err(net_error)?;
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
    })
    .map_err(|error| {
        journal::failed("ffmpeg could not be downloaded", &error);
        CommandError::DownloadFailed
    })?
}

/// Runs `work` to its end. A blocking call it gave up, such as the lookup of a name that the
/// system does not answer, is left behind: it cannot be stopped, and a cancelled download and
/// the exit would wait for it.
fn on_own_runtime<T>(work: impl Future<Output = T>) -> io::Result<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(work);
    runtime.shutdown_background();
    Ok(result)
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
pub struct Throttle(Option<Instant>);

impl Throttle {
    pub fn due(&mut self, now: Instant, last: bool) -> bool {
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

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};

    use spotless_core::check_url;
    use spotless_sidecar::{BUILDS, ToolKind};
    use spotless_storage::Library;

    use super::*;

    #[test]
    fn every_pinned_link_is_one_the_client_may_open() {
        for build in BUILDS {
            assert!(check_url(build.url, &GITHUB_HOSTS).is_ok(), "{}", build.url);
        }
    }

    #[test]
    fn a_link_to_another_host_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("download").join(PARTIAL_ARCHIVE);
        let result = download(
            "https://example.org/ffmpeg.zip",
            1,
            &target,
            &Cancel::new(),
            &|_, _| {},
        );
        assert_eq!(result, Err(CommandError::DownloadFailed));
    }

    #[test]
    fn a_cancelled_download_ends_without_a_request() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = Cancel::new();
        cancel.cancel();
        let result = download(
            "https://github.com/ffmpeg.zip",
            1,
            &dir.path().join(PARTIAL_ARCHIVE),
            &cancel,
            &|_, _| panic!("nothing was asked for"),
        );
        assert_eq!(result, Err(CommandError::ToolsCancelled));
    }

    #[test]
    fn a_download_may_run_on_a_blocking_thread_of_another_runtime() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(PARTIAL_ARCHIVE);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let result = runtime.block_on(runtime.spawn_blocking(move || {
            let cancel = Cancel::new();
            cancel.cancel();
            download(
                "https://github.com/ffmpeg.zip",
                1,
                &target,
                &cancel,
                &|_, _| {},
            )
        }));
        assert_eq!(result.unwrap(), Err(CommandError::ToolsCancelled));
    }

    #[test]
    fn a_blocking_call_that_hangs_is_not_waited_for() {
        let (started, start) = mpsc::channel();
        let (release, released) = mpsc::channel::<()>();
        let began = Instant::now();
        on_own_runtime(async move {
            tokio::task::spawn_blocking(move || {
                started.send(()).unwrap();
                let _ = released.recv_timeout(Duration::from_secs(10));
            });
            start.recv().unwrap();
        })
        .unwrap();
        assert!(began.elapsed() < Duration::from_secs(5));
        drop(release);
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
        assert_eq!(tools.status(false).state, view::ToolsState::Unsupported);
        assert_eq!(tools.status(false).offer, None);
        assert!(matches!(tools.target(), Err(CommandError::InstallFailed)));
    }

    #[cfg(windows)]
    #[test]
    fn missing_tools_are_offered_with_their_size_and_license() {
        let dir = tempfile::tempdir().unwrap();
        let status = Tools::new(Some(dir.path())).status(false);
        assert_eq!(status.state, view::ToolsState::Missing);
        let offer = status.offer.unwrap();
        assert_eq!(offer.download_bytes, BUILDS[0].archive_bytes);
        assert!(offer.installed_bytes > offer.download_bytes);
        assert_eq!(offer.license, "LGPL-3.0-or-later");
    }

    fn app_with(data: &Path, tools: &Path) -> App {
        let tools = Tools {
            unpinned: Some(tools.to_path_buf()),
            ..Tools::new(Some(data))
        };
        App::with_player(None, tools)
    }

    #[test]
    fn tools_that_come_or_go_while_the_application_runs_are_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("mine");
        let app = app_with(dir.path(), &folder);
        app.look_for_tools();
        assert!(!app.imports.has_tools());

        fs::create_dir(&folder).unwrap();
        for kind in [ToolKind::Ffmpeg, ToolKind::Ffprobe] {
            fs::write(folder.join(kind.file_name()), b"tool").unwrap();
        }
        app.look_for_tools();
        assert!(app.imports.has_tools());
        // Found before there is a library, used once one opens.
        let library = Library::create(dir.path().join("library")).unwrap();
        app.bind(library).unwrap();
        let library = Arc::clone(app.library.opened().unwrap());
        assert!(app.imports.ingest(&library).is_ok());

        app.imports.drop_tools();
        fs::remove_file(folder.join(ToolKind::Ffprobe.file_name())).unwrap();
        app.look_for_tools();
        assert!(!app.imports.has_tools());
    }

    #[cfg(windows)]
    #[test]
    fn installed_tools_are_read_at_the_first_use_and_offered_again_when_they_are_damaged() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::with_player(None, Tools::new(Some(dir.path())));
        assert_eq!(app.tools_status().state, view::ToolsState::Missing);

        // Files of the right names and sizes, which hold nothing.
        let folder = dir.path().join("tools");
        fs::create_dir(&folder).unwrap();
        for file in BUILDS[0].files {
            let made = File::create(folder.join(file.name)).unwrap();
            made.set_len(file.bytes).unwrap();
        }
        // The look before found nothing, so this one reads the files.
        assert_eq!(app.tools_status().state, view::ToolsState::Missing);

        let app = App::with_player(None, Tools::new(Some(dir.path())));
        let library = Library::create(dir.path().join("library")).unwrap();
        app.bind(library).unwrap();
        assert_eq!(app.tools_status().state, view::ToolsState::Ready);
        assert!(!app.imports.has_tools());
        assert_eq!(app.can_import(), Err(CommandError::ImportUnavailable));
        assert_eq!(app.tools_status().state, view::ToolsState::Missing);
    }

    #[test]
    fn a_cover_looks_for_the_tools_an_import_gave_up() {
        let dir = tempfile::tempdir().unwrap();
        for kind in [ToolKind::Ffmpeg, ToolKind::Ffprobe] {
            fs::write(dir.path().join(kind.file_name()), b"tool").unwrap();
        }
        let app = app_with(dir.path(), dir.path());
        app.bind(Library::create(dir.path().join("library")).unwrap())
            .unwrap();
        let playlist = app.create_playlist("Mix", &[]).unwrap().id;
        assert_eq!(app.can_choose_cover(&playlist), Ok(()));
        // While the user looks for the picture.
        app.imports.drop_tools();
        let picture = dir.path().join("picture.png");
        fs::write(&picture, b"no picture").unwrap();
        // Refused for what it is, which takes the tools.
        assert_eq!(
            app.choose_cover(&playlist, &picture),
            Err(CommandError::PictureRefused)
        );
    }

    #[test]
    fn what_a_killed_installation_left_goes_unless_another_process_installs() {
        let dir = tempfile::tempdir().unwrap();
        let app = app_with(dir.path(), &dir.path().join("mine"));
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
        let folders = app.tools.folders.as_ref().unwrap();
        let other = folders.claim().unwrap();
        assert!(matches!(folders.claim(), Err(CommandError::ToolsBusy)));
        app.clean_up_tools();
        assert!(left.iter().all(|file| file.exists()));

        drop(other);
        app.clean_up_tools();
        assert!(
            left[1..]
                .iter()
                .all(|file| !file.parent().unwrap().exists())
        );
        assert!(!left[0].exists());
        assert!(kept.iter().all(|file| file.exists()));

        // Later on the file is that of a download of this process.
        fs::write(&left[0], b"part").unwrap();
        app.look_for_tools();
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
