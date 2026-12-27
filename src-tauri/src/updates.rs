// SPDX-License-Identifier: GPL-3.0-or-later
//! New releases of the application: looked up on GitHub when the interface asks, downloaded and
//! installed at the user's request (docs/decisions/updates.md). The webview sends neither a link
//! nor a version.

use std::path::Path;

use tauri::{AppHandle, State};

use crate::commands::AppState;
use crate::ipc::{self, CommandError};
use crate::journal;

/// Where releases are published; the manifest, the setup and the page of a release are under it.
const RELEASES: &str = "https://github.com/mailorq/spotless/releases";

#[derive(Default)]
pub struct Updates {
    /// The release the last check found; an install takes it from here.
    found: platform::Found,
    #[cfg_attr(not(windows), allow(dead_code))]
    folder: platform::Folder,
}

impl Updates {
    /// Keeps the installer in the application data folder instead of the temporary folder of the
    /// system, and removes what an earlier update left there.
    pub fn new(data: Option<&Path>) -> Self {
        Self {
            folder: platform::prepare(data),
            ..Self::default()
        }
    }
}

/// The release newer than this application, if one is published.
#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    updates: State<'_, Updates>,
) -> Result<Option<ipc::UpdateInfo>, CommandError> {
    platform::check(&app, &updates).await
}

/// Downloads the release the last check found and runs its installer, which ends the
/// application and starts the new one. Progress arrives as `update://progress` events.
#[tauri::command]
pub async fn update_install(
    app: AppHandle,
    state: State<'_, AppState>,
    updates: State<'_, Updates>,
) -> Result<(), CommandError> {
    platform::install(&app, &state, &updates).await
}

#[tauri::command]
pub fn update_cancel(state: State<'_, AppState>) {
    state.updating.cancel();
}

/// Shows the page of the release the last check found, for copies that cannot install it.
#[tauri::command(async)]
pub fn update_open_page(updates: State<'_, Updates>) -> Result<(), CommandError> {
    let version = updates.found.version().ok_or(CommandError::InvalidInput)?;
    open::that_detached(format!("{RELEASES}/tag/v{version}")).map_err(|error| {
        journal::failed("the page of the release could not be opened", &error);
        CommandError::UpdateCheckFailed
    })
}

#[cfg(windows)]
mod platform {
    use std::fs::{self, File};
    use std::io;
    use std::os::windows::fs::MetadataExt;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Mutex, MutexGuard, PoisonError};
    use std::thread;
    use std::time::{Duration, Instant};

    use spotless_core::Cancel;
    use tauri::utils::{config::BundleType, platform::bundle_type};
    use tauri::{AppHandle, Emitter, Manager, Url};
    use tauri_plugin_updater::{Error, UpdaterExt};
    use tokio::sync::Notify;

    use super::{RELEASES, Updates};
    use crate::commands::AppState;
    use crate::ipc::{self, CommandError};
    use crate::journal;
    use crate::slot::cancelled;
    use crate::tools::{GITHUB_HOSTS, Throttle};

    const CHECK_TIME_LIMIT: Duration = Duration::from_secs(20);
    const DOWNLOAD_TIME_LIMIT: Duration = Duration::from_secs(30 * 60);
    /// The setup takes a few megabytes. The plugin holds the whole download in memory.
    const MAX_SETUP_BYTES: u64 = 200 * 1024 * 1024;
    const MAX_REDIRECTS: usize = 5;
    const MAX_NOTES: usize = 4000;
    const RUNNING: &str = "running.lock";
    /// How long a copy waits for another one that holds the lock alone to let go.
    const SHARE_TRIES: u32 = 100;
    const SHARE_PAUSE: Duration = Duration::from_millis(5);
    /// When to try again to remove an installer that still runs.
    const RETRY_AFTER: [Duration; 3] = [
        Duration::ZERO,
        Duration::from_secs(10),
        Duration::from_secs(60),
    ];

    type Release = tauri_plugin_updater::Update;
    pub type Found = Latest<Release>;
    pub type Folder = Option<Place>;

    /// Where the installers are kept, and the copies of the application that share it.
    pub struct Place {
        installers: PathBuf,
        copies: Copies,
    }

    /// Every running copy holds `running.lock` shared, so that one of them can tell whether it is
    /// alone.
    struct Copies(File);

    impl Copies {
        fn join(data: &Path) -> io::Result<Self> {
            fs::create_dir_all(data)?;
            let file = File::options()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(data.join(RUNNING))?;
            share(&file);
            Ok(Self(file))
        }

        /// Holds the lock alone until the returned value is dropped; `None` beside another copy.
        fn alone(&self) -> Option<Alone<'_>> {
            let _ = self.0.unlock();
            if self.0.try_lock().is_ok() {
                return Some(Alone(&self.0));
            }
            share(&self.0);
            None
        }
    }

    /// Another copy holds the lock alone for the moment it takes to list the installers, so a
    /// refusal is waited out. It lasts only while that copy installs, which ends this one too.
    fn share(file: &File) {
        for _ in 0..SHARE_TRIES {
            if file.try_lock_shared().is_ok() {
                return;
            }
            thread::sleep(SHARE_PAUSE);
        }
    }

    struct Alone<'a>(&'a File);

    impl Drop for Alone<'_> {
        fn drop(&mut self) {
            let _ = self.0.unlock();
            share(self.0);
        }
    }

    /// What the last question found. An answer to an earlier one is dropped, as the window drops
    /// it, so both name the same release.
    pub struct Latest<T> {
        asked: AtomicU64,
        found: Mutex<Option<T>>,
    }

    impl<T> Default for Latest<T> {
        fn default() -> Self {
            Self {
                asked: AtomicU64::new(0),
                found: Mutex::new(None),
            }
        }
    }

    impl<T> Latest<T> {
        fn ask(&self) -> u64 {
            self.asked.fetch_add(1, Ordering::SeqCst) + 1
        }

        fn answer(&self, question: u64, found: Option<T>) {
            let mut latest = self.found();
            if self.asked.load(Ordering::SeqCst) == question {
                *latest = found;
            }
        }

        fn found(&self) -> MutexGuard<'_, Option<T>> {
            self.found.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }

    impl Latest<Release> {
        pub fn version(&self) -> Option<String> {
            self.found().as_ref().map(|release| release.version.clone())
        }
    }

    pub fn prepare(data: Option<&Path>) -> Folder {
        let data = data?;
        let installers = data.join("update");
        // The plugin writes the installer to the default temporary folder and leaves it there.
        // Nothing else in the application uses that default.
        let _ = tempfile::env::override_temp_dir(&installers);
        let copies = Copies::join(data)
            .inspect_err(|error| journal::failed("updates cannot be installed", error))
            .ok()?;
        let stale = leftovers(&copies, &installers);
        if !stale.is_empty() {
            let folder = installers.clone();
            let _ = thread::Builder::new()
                .name("update-cleanup".into())
                .spawn(move || remove(stale, &folder));
        }
        Some(Place { installers, copies })
    }

    /// The installers of earlier updates, unless a copy that runs may be writing one.
    fn leftovers(copies: &Copies, folder: &Path) -> Vec<PathBuf> {
        copies
            .alone()
            .map(|_alone| stale(folder))
            .unwrap_or_default()
    }

    fn is_link(metadata: &fs::Metadata) -> bool {
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }

    /// The folders of earlier updates, one for each installer the plugin saved.
    fn stale(folder: &Path) -> Vec<PathBuf> {
        // A link in place of the folder could lead anywhere.
        if !fs::symlink_metadata(folder).is_ok_and(|found| found.is_dir() && !is_link(&found)) {
            return Vec::new();
        }
        fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| {
                entry.file_type().is_ok_and(|kind| kind.is_dir())
                    && entry.file_name().to_string_lossy().contains("-updater-")
            })
            .map(|entry| entry.path())
            .collect()
    }

    /// Removes the folders listed before this run could write a new one.
    fn remove(mut stale: Vec<PathBuf>, folder: &Path) {
        for wait in RETRY_AFTER {
            thread::sleep(wait);
            stale.retain(|left| fs::remove_dir_all(left).is_err() && left.exists());
            if stale.is_empty() {
                // Goes only when nothing else is in it.
                let _ = fs::remove_dir(folder);
                return;
            }
        }
        journal::warn("an installer of an earlier update could not be removed");
    }

    fn setting<'a>(app: &'a AppHandle, name: &str) -> Option<&'a serde_json::Value> {
        app.config().plugins.0.get("updater")?.get(name)
    }

    /// Set only by the configuration of a test build, to check an update against a local server.
    fn local_test(app: &AppHandle) -> bool {
        setting(app, "dangerousInsecureTransportProtocol").and_then(serde_json::Value::as_bool)
            == Some(true)
    }

    /// Installing needs the key that releases are signed with, and a copy that the setup of a
    /// release installed: its update replaces exactly that one.
    fn can_install(app: &AppHandle) -> bool {
        bundle_type() == Some(BundleType::Nsis)
            && setting(app, "pubkey")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|key| !key.is_empty())
    }

    /// Where a request may go, also after a redirect.
    fn allowed_address(url: &Url, local_test: bool) -> bool {
        match url.host_str() {
            Some("127.0.0.1") if local_test => true,
            Some(host) => url.scheme() == "https" && GITHUB_HOSTS.contains(&host),
            None => false,
        }
    }

    /// Where the manifest may send for the setup: the downloads of this project.
    fn own_download(url: &Url, local_test: bool) -> bool {
        url.as_str().starts_with(&format!("{RELEASES}/download/"))
            || local_test && url.host_str() == Some("127.0.0.1")
    }

    pub async fn check(
        app: &AppHandle,
        updates: &Updates,
    ) -> Result<Option<ipc::UpdateInfo>, CommandError> {
        let failed = |error: Error| {
            journal::failed("new releases could not be checked", &error);
            CommandError::UpdateCheckFailed
        };
        let local = local_test(app);
        let exiting = app.clone();
        let updater = app
            .updater_builder()
            .target(format!("windows-{}-nsis", std::env::consts::ARCH))
            .timeout(CHECK_TIME_LIMIT)
            .no_proxy()
            .configure_client(move |client| {
                client.redirect(reqwest::redirect::Policy::custom(move |attempt| {
                    if attempt.previous().len() <= MAX_REDIRECTS
                        && allowed_address(attempt.url(), local)
                    {
                        attempt.follow()
                    } else {
                        attempt.error("redirected away from the releases")
                    }
                }))
            })
            .on_before_exit(move || exiting.state::<AppState>().before_update())
            .build()
            .map_err(failed)?;
        let question = updates.found.ask();
        let mut found = updater.check().await.map_err(failed)?;
        if let Some(release) = &mut found {
            if !own_download(&release.download_url, local) {
                journal::warn("the newest release names a download from elsewhere");
                return Err(CommandError::UpdateCheckFailed);
            }
            release.timeout = Some(DOWNLOAD_TIME_LIMIT);
        }
        let info = found.as_ref().map(|release| ipc::UpdateInfo {
            version: release.version.clone(),
            notes: release
                .body
                .as_ref()
                .map(|notes| notes.chars().take(MAX_NOTES).collect()),
            // Without a place for the installer only the page of the release is left.
            can_install: updates.folder.is_some() && can_install(app),
        });
        updates.found.answer(question, found);
        Ok(info)
    }

    fn report(app: &AppHandle, phase: ipc::UpdatePhase, received: u64, total: Option<u64>) {
        let progress = ipc::UpdateProgress {
            phase,
            received,
            total,
        };
        let _ = app.emit("update://progress", progress);
    }

    fn download_error(error: Error) -> CommandError {
        journal::failed("the release could not be downloaded", &error);
        match error {
            Error::Minisign(_)
            | Error::Base64(_)
            | Error::SignatureUtf8(_)
            | Error::SignedVersionMismatch { .. }
            | Error::MissingSignedVersion => CommandError::UpdateRefused,
            _ => CommandError::UpdateDownloadFailed,
        }
    }

    /// Runs a download until it ends, is cancelled or raises `too_large` and wakes the wait.
    async fn unless_stopped<T>(
        cancel: &Cancel,
        too_large: &Cancel,
        wake: &Notify,
        download: impl Future<Output = Result<T, CommandError>>,
    ) -> Result<T, CommandError> {
        let result = tokio::select! {
            // Looked at first, so that a cancelled download sends nothing.
            biased;
            () = cancelled(cancel) => Err(CommandError::UpdateCancelled),
            () = wake.notified() => Err(CommandError::UpdateRefused),
            result = download => result,
        };
        // The last bytes can arrive before either wait has noticed, and nothing may install then.
        if cancel.is_cancelled() {
            Err(CommandError::UpdateCancelled)
        } else if too_large.is_cancelled() {
            Err(CommandError::UpdateRefused)
        } else {
            result
        }
    }

    /// The bytes of the setup, once their signature and signed version hold.
    async fn download(
        app: &AppHandle,
        release: &Release,
        cancel: &Cancel,
    ) -> Result<Vec<u8>, CommandError> {
        let too_large = Cancel::new();
        let wake = Notify::new();
        let window = app.clone();
        let mut received = 0u64;
        let mut throttle = Throttle::default();
        let on_chunk = |chunk: usize, total: Option<u64>| {
            received += chunk as u64;
            if received.max(total.unwrap_or(0)) > MAX_SETUP_BYTES {
                too_large.cancel();
                wake.notify_one();
            }
            if throttle.due(Instant::now(), Some(received) == total) {
                report(&window, ipc::UpdatePhase::Downloading, received, total);
            }
        };
        let download = async {
            let ended = release.download(on_chunk, || {}).await;
            ended.map_err(download_error)
        };
        unless_stopped(cancel, &too_large, &wake, download).await
    }

    pub async fn install(
        app: &AppHandle,
        state: &AppState,
        updates: &Updates,
    ) -> Result<(), CommandError> {
        let release = updates.found.found().clone();
        let release = release.ok_or(CommandError::InvalidInput)?;
        let place = updates.folder.as_ref().filter(|_| can_install(app));
        let place = place.ok_or(CommandError::InvalidInput)?;
        let running = state.updating.begin().ok_or(CommandError::UpdateBusy)?;
        // Held until the process ends: the installer would cut either of them off.
        let _import = state.imports.begin()?;
        let _tools = state.tools.running.begin().ok_or(CommandError::ToolsBusy)?;
        let bytes = download(app, &release, &running.cancel).await?;
        // The installer closes every copy that runs, whatever it does. Held until the end.
        let _alone = place
            .copies
            .alone()
            .ok_or(CommandError::UpdateOtherWindow)?;
        report(app, ipc::UpdatePhase::Installing, 0, None);
        let not_started = |error: &(dyn std::error::Error + 'static)| {
            journal::failed("the installer could not be started", error);
            CommandError::UpdateNotStarted
        };
        fs::create_dir_all(&place.installers).map_err(|error| not_started(&error))?;
        // Ends the process when the installer starts.
        tauri::async_runtime::spawn_blocking(move || release.install(bytes))
            .await
            .map_err(|error| not_started(&error))?
            .map_err(|error| not_started(&error))
    }

    #[cfg(test)]
    mod tests {
        use std::process::Command;

        use super::*;

        fn url(text: &str) -> Url {
            Url::parse(text).unwrap()
        }

        /// What `unless_stopped` makes of a download that does `meanwhile` and then succeeds.
        fn ends(meanwhile: impl FnOnce(&Cancel, &Cancel, &Notify)) -> Result<u8, CommandError> {
            let (cancel, too_large, wake) = (Cancel::new(), Cancel::new(), Notify::new());
            tauri::async_runtime::block_on(unless_stopped(&cancel, &too_large, &wake, async {
                meanwhile(&cancel, &too_large, &wake);
                Ok(7)
            }))
        }

        #[test]
        fn a_download_that_was_left_alone_gives_its_setup() {
            assert_eq!(ends(|_, _, _| {}), Ok(7));
        }

        #[test]
        fn a_cancel_that_came_with_the_last_bytes_still_holds() {
            let ended = ends(|cancel, _, _| cancel.cancel());
            assert_eq!(ended, Err(CommandError::UpdateCancelled));
        }

        #[test]
        fn a_setup_over_the_limit_is_refused_although_it_ended() {
            let ended = ends(|_, too_large, wake| {
                too_large.cancel();
                wake.notify_one();
            });
            assert_eq!(ended, Err(CommandError::UpdateRefused));
        }

        #[test]
        fn requests_stay_on_the_release_hosts_over_https() {
            for allowed in [
                "https://github.com/mailorq/spotless/releases/latest/download/latest.json",
                "https://release-assets.githubusercontent.com/github-production/1?sp=r",
            ] {
                assert!(allowed_address(&url(allowed), false), "{allowed}");
            }
            for refused in [
                "http://github.com/mailorq/spotless",
                "https://github.com.example.org/a",
                "https://example.org/a",
                "http://127.0.0.1:8000/latest.json",
                "file:///c:/setup.exe",
            ] {
                assert!(!allowed_address(&url(refused), false), "{refused}");
            }
            assert!(allowed_address(&url("http://127.0.0.1:8000/a"), true));
            assert!(!allowed_address(&url("http://192.168.0.2/a"), true));
        }

        #[test]
        fn a_setup_comes_only_from_the_releases_of_this_project() {
            let own = "https://github.com/mailorq/spotless/releases/download/v1.0.0/a-setup.exe";
            assert!(own_download(&url(own), false));
            for refused in [
                "https://github.com/someone/spotless/releases/download/v1.0.0/a-setup.exe",
                "https://github.com/mailorq/spotless/releases/download/../../../x/y.exe",
                "https://user@github.com/mailorq/spotless/releases/download/v1/a.exe",
                "http://github.com/mailorq/spotless/releases/download/v1/a.exe",
                "http://127.0.0.1:8000/a-setup.exe",
            ] {
                assert!(!own_download(&url(refused), false), "{refused}");
            }
        }

        #[test]
        fn a_late_answer_to_an_earlier_question_is_dropped() {
            let latest = Latest::default();
            let first = latest.ask();
            let second = latest.ask();
            latest.answer(second, Some("newer"));
            latest.answer(first, Some("older"));
            assert_eq!(*latest.found(), Some("newer"));

            latest.answer(latest.ask(), None);
            assert_eq!(*latest.found(), None);
        }

        #[test]
        fn an_update_needs_to_be_the_only_copy_that_runs() {
            let dir = tempfile::tempdir().unwrap();
            let first = Copies::join(dir.path()).unwrap();
            let second = Copies::join(dir.path()).unwrap();
            assert!(first.alone().is_none());
            drop(second);
            drop(first.alone().unwrap());

            // The claim is given back, so another copy sees this one again.
            let third = Copies::join(dir.path()).unwrap();
            assert!(third.alone().is_none());
        }

        #[test]
        fn a_copy_that_starts_while_another_is_alone_still_counts() {
            let dir = tempfile::tempdir().unwrap();
            let first = Copies::join(dir.path()).unwrap();
            let alone = first.alone().unwrap();
            let data = dir.path().to_path_buf();
            let starting = thread::spawn(move || Copies::join(&data).unwrap());
            thread::sleep(Duration::from_millis(50));
            drop(alone);
            let _second = starting.join().unwrap();
            assert!(first.alone().is_none());
        }

        #[test]
        fn a_copy_beside_another_leaves_the_installers() {
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().join("update");
            fs::create_dir_all(folder.join("Spotless-0.2.0-updater-abc")).unwrap();
            let first = Copies::join(dir.path()).unwrap();
            let second = Copies::join(dir.path()).unwrap();
            assert_eq!(leftovers(&second, &folder), Vec::<PathBuf>::new());
            drop(first);
            assert_eq!(leftovers(&second, &folder).len(), 1);
        }

        #[test]
        fn only_the_folders_of_updates_are_removed() {
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().join("update");
            let old = folder.join("Spotless-0.2.0-updater-abc");
            let other = folder.join("kept");
            fs::create_dir_all(&old).unwrap();
            fs::create_dir_all(&other).unwrap();
            fs::write(old.join("installer.exe"), b"setup").unwrap();
            assert_eq!(stale(&folder), std::slice::from_ref(&old));

            remove(stale(&folder), &folder);
            assert!(!old.exists());
            assert!(other.exists());
        }

        #[test]
        fn a_link_in_place_of_the_folder_is_not_followed() {
            let dir = tempfile::tempdir().unwrap();
            let target = dir.path().join("music");
            let theirs = target.join("live-updater-set");
            fs::create_dir_all(&theirs).unwrap();
            let folder = dir.path().join("update");
            let linked = Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&folder)
                .arg(&target)
                .output()
                .unwrap();
            assert!(linked.status.success());

            assert_eq!(stale(&folder), Vec::<PathBuf>::new());
            assert!(theirs.exists());
        }
    }
}

#[cfg(not(windows))]
mod platform {
    //! Releases are not looked up: there is no package here that could update itself.
    use std::path::Path;

    use tauri::AppHandle;

    use super::Updates;
    use crate::commands::AppState;
    use crate::ipc::{self, CommandError};

    #[derive(Default)]
    pub struct Found;
    pub type Folder = ();

    impl Found {
        pub fn version(&self) -> Option<String> {
            None
        }
    }

    pub fn prepare(_data: Option<&Path>) -> Folder {}

    pub async fn check(
        _app: &AppHandle,
        _updates: &Updates,
    ) -> Result<Option<ipc::UpdateInfo>, CommandError> {
        // Not `Ok(None)`, which says that nothing newer is out.
        Err(CommandError::UpdateCheckFailed)
    }

    pub async fn install(
        _app: &AppHandle,
        _state: &AppState,
        _updates: &Updates,
    ) -> Result<(), CommandError> {
        Err(CommandError::InvalidInput)
    }
}
