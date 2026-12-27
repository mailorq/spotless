// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the library lives. The location is recorded in a settings file of this computer. The
//! webview sees a path only to show it and refers to a folder by an id, so it can never point
//! the library at a path of its own.
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use serde::{Deserialize, Serialize};
use spotless_storage::{FolderState, Library, StorageError};
use tauri::{AppHandle, State, WebviewWindow};

use crate::commands::AppState;
use crate::dialogs;
use crate::ipc::{self, CommandError};
use crate::journal;
use crate::slot::Slot;

const SETTINGS_FILE: &str = "settings.json";
const SETTINGS_VERSION: u32 = 1;
/// The folder a library goes into inside a picked folder that holds other things.
const SUBFOLDER: &str = "Spotless";
/// Below this much free space the offer points it out.
const LOW_SPACE: u64 = 2 << 30;

/// The files of this application on this computer.
#[derive(Clone, Debug)]
pub struct Paths {
    /// The local application data folder, which also holds the ffmpeg build.
    data: PathBuf,
    settings: PathBuf,
    /// Where the first start suggests the library, and where earlier versions kept it.
    suggested: PathBuf,
}

impl Paths {
    pub fn new(data: &Path) -> Self {
        Self {
            data: data.to_path_buf(),
            settings: data.join(SETTINGS_FILE),
            suggested: data.join("library"),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Settings {
    version: u32,
    library: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
enum Recorded {
    Library(PathBuf),
    Nothing,
    /// The file is there but its content is not a location.
    Damaged,
    /// The file could not be read; it may well hold a location.
    Unreadable,
}

fn read_settings(file: &Path) -> Recorded {
    // Read as bytes, so content that is not text counts as damaged, not as unreadable.
    let bytes = match fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Recorded::Nothing,
        Err(error) => {
            journal::failed("the settings could not be read", &error);
            return Recorded::Unreadable;
        }
    };
    match serde_json::from_slice::<Settings>(&bytes) {
        Ok(settings) if settings.library.is_absolute() => Recorded::Library(settings.library),
        _ => {
            journal::warn("the settings name no library");
            Recorded::Damaged
        }
    }
}

/// Replaces the settings file in one step, so a crash leaves either the old or the new one.
fn write_settings(file: &Path, library: &Path) -> io::Result<()> {
    let settings = Settings {
        version: SETTINGS_VERSION,
        library: library.to_path_buf(),
    };
    let text = serde_json::to_string_pretty(&settings)?;
    // Its own name per process, so two instances writing at once do not share one file.
    let temporary = file.with_extension(format!("json.{}.new", std::process::id()));
    replace_file(file, &temporary, text.as_bytes())
}

/// Replaces `file` in one step, through `temporary` beside it.
pub(crate) fn replace_file(file: &Path, temporary: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut out = File::create(temporary)?;
    out.write_all(bytes)?;
    out.sync_all()?;
    drop(out);
    fs::rename(temporary, file)
}

/// Writes `root` into the settings file unless it is there already.
fn record(paths: &Paths, root: &Path) -> io::Result<()> {
    if read_settings(&paths.settings) == Recorded::Library(root.to_path_buf()) {
        return Ok(());
    }
    write_settings(&paths.settings, root)
}

/// Where a library goes for a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub root: PathBuf,
    /// A library is there already; it is opened, not created.
    pub existing: bool,
}

fn inspect(folder: &Path) -> Result<FolderState, CommandError> {
    Library::inspect(folder).map_err(|error| {
        journal::failed("the folder could not be read", &error);
        CommandError::FolderUnavailable
    })
}

/// Decides where the library goes for `folder`: into the folder itself when it holds a library
/// or nothing, otherwise into its subfolder `Spotless`.
pub fn place(folder: &Path, paths: Option<&Paths>) -> Result<Place, CommandError> {
    // The library needs its path as text, as SQLite does.
    if folder.to_str().is_none() || !folder.is_absolute() {
        return Err(CommandError::FolderUnavailable);
    }
    if on_network(folder) {
        return Err(CommandError::NetworkFolder);
    }
    let place = match inspect(folder)? {
        FolderState::Library => Place {
            root: folder.to_path_buf(),
            existing: true,
        },
        FolderState::Free => Place {
            root: folder.to_path_buf(),
            existing: false,
        },
        FolderState::Taken => {
            let root = folder.join(SUBFOLDER);
            match inspect(&root)? {
                FolderState::Library => Place {
                    root,
                    existing: true,
                },
                FolderState::Free => Place {
                    root,
                    existing: false,
                },
                FolderState::Taken => return Err(CommandError::FolderTaken),
            }
        }
    };
    // The subfolder may be a link to a share.
    if on_network(&place.root) {
        return Err(CommandError::NetworkFolder);
    }
    ensure_allowed(&place.root, paths)?;
    Ok(place)
}

/// Refuses a root inside another library, and inside the folder of this application other
/// than the suggested one: the installation of ffmpeg replaces its own folder there as a whole.
fn ensure_allowed(root: &Path, paths: Option<&Paths>) -> Result<(), CommandError> {
    let root = resolved(root);
    let inside_library = root
        .ancestors()
        .skip(1)
        .any(|ancestor| matches!(Library::inspect(ancestor), Ok(FolderState::Library)));
    let inside_application = paths.is_some_and(|paths| {
        root.starts_with(resolved(&paths.data)) && root != resolved(&paths.suggested)
    });
    if inside_library || inside_application {
        return Err(CommandError::FolderReserved);
    }
    Ok(())
}

/// `path` with its closest existing part resolved, so that two spellings of one folder and a
/// link to it compare equal.
fn resolved(path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        if let Ok(real) = fs::canonicalize(ancestor) {
            return match path.strip_prefix(ancestor) {
                Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
                _ => real,
            };
        }
    }
    path.to_path_buf()
}

/// Whether the closest existing part of `folder` resolves to a share. SQLite cannot keep the
/// log of the database there.
#[cfg(windows)]
fn on_network(folder: &Path) -> bool {
    // Checked first, so a share is never contacted.
    if is_unc(folder) {
        return true;
    }
    let resolved = folder
        .ancestors()
        .find(|path| path.exists())
        .and_then(|path| fs::canonicalize(path).ok());
    is_unc(resolved.as_deref().unwrap_or(folder))
}

#[cfg(not(windows))]
fn on_network(_folder: &Path) -> bool {
    false
}

#[cfg(windows)]
fn is_unc(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
    )
}

/// Free space where `root` is or would be created.
fn available(root: &Path) -> Option<u64> {
    root.ancestors()
        .find(|path| path.exists())
        .and_then(|path| fs4::available_space(path).ok())
}

/// The code the webview shows for a library that could not be opened.
pub fn open_failure(error: &StorageError) -> CommandError {
    match error {
        StorageError::LibraryLocked => CommandError::LibraryLocked,
        StorageError::SchemaTooNew { .. } => CommandError::LibraryTooNew,
        StorageError::NotALibrary => CommandError::LibraryMissing,
        error if error.is_damage() => CommandError::LibraryDamaged,
        _ => CommandError::LibraryUnavailable,
    }
}

/// Opens the library at `root`, or creates it when the folder is free. Decided from what the
/// folder holds now, not when it was offered, so a library an earlier attempt created is opened.
fn open_or_create(root: &Path) -> Result<Library, CommandError> {
    match inspect(root)? {
        FolderState::Library => Library::open(root).map_err(|error| {
            journal::failed("the library could not be opened", &error);
            open_failure(&error)
        }),
        FolderState::Taken => Err(CommandError::FolderTaken),
        FolderState::Free => Library::create(root).map_err(|error| {
            journal::failed("the library could not be created", &error);
            match error {
                StorageError::DirectoryNotEmpty => CommandError::FolderTaken,
                error if error.is_disk_full() => CommandError::NoSpace,
                // A folder that cannot be written to, or a link that points nowhere.
                StorageError::Io { .. } | StorageError::UnsafeDirectory(_) => {
                    CommandError::FolderUnavailable
                }
                error => open_failure(&error),
            }
        }),
    }
}

/// Puts the library at `root` of an offer. The rule on reserved folders is checked again: a link
/// in the path may point somewhere else now than when the folder was offered.
fn use_place(root: &Path, paths: &Paths) -> Result<Library, CommandError> {
    ensure_allowed(root, Some(paths))?;
    open_or_create(root)
}

/// Why no library is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Missing {
    /// No location is recorded.
    #[default]
    NotChosen,
    /// The settings file holds no location, so it is unknown.
    Lost,
    /// The recorded library did not open, or the settings could not be read.
    Failed {
        root: Option<PathBuf>,
        error: CommandError,
    },
}

impl Missing {
    fn code(&self) -> CommandError {
        match self {
            Missing::NotChosen | Missing::Lost => CommandError::LibraryNotChosen,
            Missing::Failed { error, .. } => *error,
        }
    }
}

/// Opens the recorded library. Without a settings file, whatever is in the suggested folder is
/// taken as recorded: a library of earlier versions, or what is left of one, which is then
/// reported. Nothing is ever created here.
fn start(paths: Option<&Paths>) -> Result<Library, Missing> {
    let Some(paths) = paths else {
        return Err(Missing::Failed {
            root: None,
            error: CommandError::LibraryUnavailable,
        });
    };
    let root = match read_settings(&paths.settings) {
        Recorded::Library(root) => root,
        Recorded::Damaged => return Err(Missing::Lost),
        Recorded::Unreadable => {
            return Err(Missing::Failed {
                root: None,
                error: CommandError::LibraryUnavailable,
            });
        }
        Recorded::Nothing => match Library::inspect(&paths.suggested) {
            Ok(FolderState::Free) => return Err(Missing::NotChosen),
            _ => paths.suggested.clone(),
        },
    };
    match Library::open(&root) {
        Ok(library) => {
            // The library still opens; the next start asks again.
            if let Err(error) = record(paths, &root) {
                journal::failed("the settings could not be written", &error);
            }
            Ok(library)
        }
        Err(error) => {
            journal::failed("the library could not be opened", &error);
            Err(Missing::Failed {
                root: Some(root),
                error: open_failure(&error),
            })
        }
    }
}

/// The library of this process. It is opened at the start, or later when the user chooses a
/// folder while none is open; it is never replaced while the process runs.
#[derive(Default)]
pub struct SharedLibrary {
    opened: OnceLock<Arc<Library>>,
    /// Why none is open; meaningless once one is.
    missing: Mutex<Missing>,
}

impl SharedLibrary {
    pub fn get(&self) -> Result<&Arc<Library>, CommandError> {
        self.opened.get().ok_or_else(|| self.missing().code())
    }

    pub fn opened(&self) -> Option<&Arc<Library>> {
        self.opened.get()
    }

    pub(crate) fn set(&self, library: Arc<Library>) -> Result<(), CommandError> {
        self.opened
            .set(library)
            .map_err(|_| CommandError::InvalidInput)
    }

    pub(crate) fn miss(&self, missing: Missing) {
        *self.missing.lock().unwrap_or_else(PoisonError::into_inner) = missing;
    }

    fn missing(&self) -> Missing {
        self.missing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// A folder offered to the webview.
#[derive(Clone, Debug)]
struct Offer {
    id: u64,
    place: Place,
    /// Picked by the user in the system dialog, not suggested.
    picked: bool,
}

pub struct Location {
    /// Unknown when the local application data folder is.
    paths: Option<Paths>,
    /// The latest suggested or picked folder.
    offered: Mutex<Option<Offer>>,
    next_id: AtomicU64,
    /// Opening, creating or switching; one at a time.
    changing: Slot,
}

impl Location {
    pub fn new(data_dir: Option<&Path>) -> Self {
        Self {
            paths: data_dir.map(Paths::new),
            offered: Mutex::new(None),
            next_id: AtomicU64::new(1),
            changing: Slot::default(),
        }
    }

    pub fn start(&self) -> Result<Library, Missing> {
        start(self.paths.as_ref())
    }

    fn offer(&self, place: Place, picked: bool) -> ipc::FolderOffer {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let available = available(&place.root);
        let offer = ipc::FolderOffer {
            id,
            path: place.root.to_string_lossy().into_owned(),
            existing: place.existing,
            available_bytes: available,
            low_space: available.is_some_and(|bytes| bytes < LOW_SPACE),
        };
        *self.offered.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(Offer { id, place, picked });
        offer
    }

    /// The place of offer `id`. Leaving an open library takes a folder the user picked, so the
    /// webview alone cannot switch it.
    fn offered(&self, id: u64, library_open: bool) -> Result<Place, CommandError> {
        match &*self.offered.lock().unwrap_or_else(PoisonError::into_inner) {
            Some(offer) if offer.id == id && (offer.picked || !library_open) => {
                Ok(offer.place.clone())
            }
            _ => Err(CommandError::InvalidInput),
        }
    }

    pub fn status(&self, library: &SharedLibrary) -> ipc::LibraryLocation {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        if let Some(opened) = library.opened() {
            return ipc::LibraryLocation::Open {
                path: text(opened.root()),
                available_bytes: available(opened.root()),
            };
        }
        match library.missing() {
            Missing::NotChosen => ipc::LibraryLocation::NotChosen {
                settings_lost: false,
            },
            Missing::Lost => ipc::LibraryLocation::NotChosen {
                settings_lost: true,
            },
            Missing::Failed { root, error } => ipc::LibraryLocation::Failed {
                path: root.as_deref().map(text),
                error,
            },
        }
    }
}

/// Runs on the async runtime: free space is asked from a disk that may have to spin up.
#[tauri::command(async)]
pub fn library_location(state: State<'_, AppState>) -> ipc::LibraryLocation {
    state.location.status(&state.library)
}

/// Offers the suggested folder, for a start without a library.
#[tauri::command(async)]
pub fn library_suggest(state: State<'_, AppState>) -> Result<ipc::FolderOffer, CommandError> {
    if state.library.opened().is_some() {
        return Err(CommandError::InvalidInput);
    }
    let location = &state.location;
    let paths = location
        .paths
        .as_ref()
        .ok_or(CommandError::LibraryUnavailable)?;
    Ok(location.offer(place(&paths.suggested, Some(paths))?, false))
}

/// Lets the user pick a folder; `None` when the dialog was closed.
#[tauri::command]
pub async fn library_choose_folder(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<Option<ipc::FolderOffer>, CommandError> {
    let picked = dialogs::pick(&window, |dialog| dialog.pick_folder()).await?;
    let Some(folder) = picked else {
        return Ok(None);
    };
    let paths = state.location.paths.clone();
    let place = tauri::async_runtime::spawn_blocking(move || place(&folder, paths.as_ref()))
        .await
        .map_err(|_| CommandError::FolderUnavailable)??;
    Ok(Some(state.location.offer(place, true)))
}

/// Puts the library into the offered folder. When no library is open it opens at once.
/// Otherwise the new location is recorded and the application restarts into it; the running
/// import, if any, stops on the way.
#[tauri::command]
pub async fn library_use(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: u64,
) -> Result<ipc::UseOutcome, CommandError> {
    let location = &state.location;
    let paths = location
        .paths
        .clone()
        .ok_or(CommandError::LibraryUnavailable)?;
    let _changing = location.changing.begin().ok_or(CommandError::LibraryBusy)?;
    let open = state
        .library
        .opened()
        .map(|library| library.root().to_path_buf());
    let place = location.offered(folder, open.is_some())?;
    if open
        .as_deref()
        .is_some_and(|open| resolved(open) == resolved(&place.root))
    {
        return Ok(ipc::UseOutcome::Current);
    }
    let (root, allowed) = (place.root.clone(), paths.clone());
    let library = tauri::async_runtime::spawn_blocking(move || use_place(&root, &allowed))
        .await
        .map_err(|_| CommandError::LibraryUnavailable)??;
    let recorded = record(&paths, &place.root).map_err(|error| {
        journal::failed("the settings could not be written", &error);
        CommandError::StorageFailed
    });
    if open.is_some() {
        // Released before the restart, which opens it again.
        drop(library);
        recorded?;
        app.request_restart();
        return Ok(ipc::UseOutcome::Restarting);
    }
    recorded?;
    state.bind(library)?;
    Ok(ipc::UseOutcome::Opened)
}

/// Starts over as at the start of the application: reads the settings again and opens the
/// library they name.
#[tauri::command]
pub async fn library_retry(state: State<'_, AppState>) -> Result<(), CommandError> {
    let location = &state.location;
    let _changing = location.changing.begin().ok_or(CommandError::LibraryBusy)?;
    if state.library.opened().is_some() {
        return Ok(());
    }
    let paths = location.paths.clone();
    let started = tauri::async_runtime::spawn_blocking(move || start(paths.as_ref()))
        .await
        .map_err(|_| CommandError::LibraryUnavailable)?;
    match started {
        Ok(library) => state.bind(library),
        Err(missing) => {
            let code = missing.code();
            state.library.miss(missing);
            Err(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::recorder::written;

    fn paths(dir: &Path) -> Paths {
        Paths::new(dir)
    }

    #[test]
    fn settings_round_trip_and_damage_is_told_from_a_read_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("app").join(SETTINGS_FILE);
        assert_eq!(read_settings(&file), Recorded::Nothing);

        let root = dir.path().join("music");
        write_settings(&file, &root).unwrap();
        assert_eq!(read_settings(&file), Recorded::Library(root.clone()));
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);

        let other = dir.path().join("other");
        write_settings(&file, &other).unwrap();
        assert_eq!(read_settings(&file), Recorded::Library(other));

        for damaged in [
            &b""[..],
            b"{",
            b"{\"version\":1}",
            b"{\"version\":1,\"library\":\"relative\"}",
            b"\xff\xfe{\"version\":1}",
        ] {
            fs::write(&file, damaged).unwrap();
            assert_eq!(read_settings(&file), Recorded::Damaged, "{damaged:?}");
        }

        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert_eq!(read_settings(&file), Recorded::Unreadable);
    }

    #[test]
    fn a_folder_with_other_things_gets_a_subfolder() {
        let dir = tempfile::tempdir().unwrap();
        let empty = dir.path().join("empty");
        fs::create_dir(&empty).unwrap();
        assert_eq!(
            place(&empty, None),
            Ok(Place {
                root: empty.clone(),
                existing: false
            })
        );

        let music = dir.path().join("music");
        fs::create_dir(&music).unwrap();
        fs::write(music.join("song.mp3"), b"x").unwrap();
        let inside = music.join(SUBFOLDER);
        assert_eq!(
            place(&music, None),
            Ok(Place {
                root: inside.clone(),
                existing: false
            })
        );

        drop(Library::create(&inside).unwrap());
        for folder in [&music, &inside] {
            assert_eq!(
                place(folder, None),
                Ok(Place {
                    root: inside.clone(),
                    existing: true
                })
            );
        }

        fs::remove_dir_all(&inside).unwrap();
        fs::create_dir(&inside).unwrap();
        fs::write(inside.join("notes.txt"), b"x").unwrap();
        assert_eq!(place(&music, None), Err(CommandError::FolderTaken));
        assert_eq!(
            place(Path::new("relative"), None),
            Err(CommandError::FolderUnavailable)
        );
    }

    #[test]
    fn a_picked_folder_that_cannot_be_read_is_written_to_the_log_without_its_name() {
        let dir = tempfile::tempdir().unwrap();
        written();
        assert_eq!(
            place(&dir.path().join("Maria\0"), None),
            Err(CommandError::FolderUnavailable)
        );
        let records = written();
        assert_eq!(records.len(), 1, "{records:?}");
        assert!(records[0].starts_with("the folder could not be read: "));
        assert!(!records[0].contains("Maria"), "{records:?}");
    }

    #[test]
    fn folders_of_the_application_and_of_other_libraries_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("app");
        let paths = paths(&data);
        let tools = data.join("tools");
        fs::create_dir_all(&tools).unwrap();
        fs::write(tools.join("ffmpeg.exe"), b"x").unwrap();
        for folder in [&tools, &data, &data.join("tools.old")] {
            assert_eq!(
                place(folder, Some(&paths)),
                Err(CommandError::FolderReserved),
                "{}",
                folder.display()
            );
        }
        assert_eq!(
            place(&paths.suggested, Some(&paths)).map(|place| place.root),
            Ok(paths.suggested.clone())
        );

        let library = dir.path().join("library");
        drop(Library::create(&library).unwrap());
        for folder in [library.join("backups"), library.join("tracks")] {
            assert_eq!(
                place(&folder, Some(&paths)),
                Err(CommandError::FolderReserved),
                "{}",
                folder.display()
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn shares_are_refused() {
        assert!(is_unc(Path::new(r"\\server\share\music")));
        assert!(is_unc(Path::new(r"\\?\UNC\server\share\music")));
        assert!(!is_unc(Path::new(r"C:\music")));
        assert!(!is_unc(Path::new(r"\\?\C:\music")));
        assert_eq!(
            place(Path::new(r"\\server.invalid\share\music"), None),
            Err(CommandError::NetworkFolder)
        );
    }

    #[test]
    fn the_start_opens_only_what_is_recorded_and_never_creates() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        assert_eq!(start(Some(&paths)).err(), Some(Missing::NotChosen));
        assert!(!paths.suggested.exists());

        let root = dir.path().join("elsewhere");
        write_settings(&paths.settings, &root).unwrap();
        assert_eq!(
            start(Some(&paths)).err(),
            Some(Missing::Failed {
                root: Some(root.clone()),
                error: CommandError::LibraryMissing
            })
        );
        assert!(!root.exists(), "a missing library is not replaced");

        drop(Library::create(&root).unwrap());
        let held = start(Some(&paths)).unwrap();
        assert_eq!(
            start(Some(&paths)).err(),
            Some(Missing::Failed {
                root: Some(root.clone()),
                error: CommandError::LibraryLocked
            })
        );
        drop(held);

        fs::write(&paths.settings, "{").unwrap();
        assert_eq!(start(Some(&paths)).err(), Some(Missing::Lost));
        fs::remove_file(&paths.settings).unwrap();
        fs::create_dir(&paths.settings).unwrap();
        assert_eq!(
            start(Some(&paths)).err(),
            Some(Missing::Failed {
                root: None,
                error: CommandError::LibraryUnavailable
            })
        );
    }

    #[test]
    fn the_library_of_earlier_versions_is_opened_or_reported() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        drop(Library::create(&paths.suggested).unwrap());
        let library = start(Some(&paths)).unwrap();
        assert_eq!(library.root(), paths.suggested);
        assert_eq!(
            read_settings(&paths.settings),
            Recorded::Library(paths.suggested.clone())
        );
        drop(library);

        // The database is gone and the pool is left: reported, not hidden behind a first start.
        fs::remove_file(&paths.settings).unwrap();
        fs::remove_file(paths.suggested.join("library.db")).unwrap();
        fs::write(paths.suggested.join("tracks").join("a.flac"), b"x").unwrap();
        assert_eq!(
            start(Some(&paths)).err(),
            Some(Missing::Failed {
                root: Some(paths.suggested.clone()),
                error: CommandError::LibraryDamaged
            })
        );
    }

    #[test]
    fn a_library_created_by_an_earlier_attempt_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        drop(open_or_create(&root).unwrap());
        drop(open_or_create(&root).unwrap());
        fs::write(dir.path().join("notes.txt"), b"x").unwrap();
        assert_eq!(
            open_or_create(dir.path()).err(),
            Some(CommandError::FolderTaken)
        );
    }

    #[test]
    fn the_rule_on_reserved_folders_holds_when_the_offer_is_used() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir.path().join("app"));
        let root = dir.path().join("outer").join("inner");
        assert!(place(&root, Some(&paths)).is_ok());
        // A library appeared around the offered folder before it was used.
        drop(Library::create(dir.path().join("outer")).unwrap());
        assert_eq!(
            use_place(&root, &paths).err(),
            Some(CommandError::FolderReserved)
        );
        assert!(!root.exists());
    }

    #[test]
    fn an_offer_is_used_only_by_its_own_id_and_a_switch_needs_a_picked_folder() {
        let dir = tempfile::tempdir().unwrap();
        let location = Location::new(Some(dir.path()));
        let first = location.offer(place(&dir.path().join("a"), None).unwrap(), true);
        let second = location.offer(place(&dir.path().join("b"), None).unwrap(), true);
        assert_eq!(
            location.offered(first.id, false),
            Err(CommandError::InvalidInput)
        );
        assert_eq!(
            location.offered(second.id, true).map(|place| place.root),
            Ok(dir.path().join("b"))
        );
        assert!(!second.existing);
        assert!(second.available_bytes.is_some());

        let suggested = location.offer(place(&dir.path().join("c"), None).unwrap(), false);
        assert!(location.offered(suggested.id, false).is_ok());
        assert_eq!(
            location.offered(suggested.id, true),
            Err(CommandError::InvalidInput)
        );
    }

    #[test]
    fn two_spellings_of_one_folder_resolve_alike() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("music");
        fs::create_dir(&folder).unwrap();
        let spelled = dir.path().join(".").join("music");
        assert_eq!(resolved(&spelled), resolved(&folder));
        assert_eq!(resolved(&folder.join("new")), resolved(&folder).join("new"));
    }

    #[test]
    fn the_reason_a_library_did_not_open_has_its_own_code() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        let _held = Library::create(&root).unwrap();
        let locked = Library::open(&root).err().unwrap();
        assert_eq!(open_failure(&locked), CommandError::LibraryLocked);
        let too_new = StorageError::SchemaTooNew {
            found: 99,
            supported: 1,
        };
        assert_eq!(open_failure(&too_new), CommandError::LibraryTooNew);
        assert_eq!(
            open_failure(&StorageError::NotALibrary),
            CommandError::LibraryMissing
        );
        assert_eq!(
            open_failure(&StorageError::ReadOnlyDatabase),
            CommandError::LibraryUnavailable
        );
    }

    #[test]
    fn a_damaged_or_missing_database_has_its_own_code() {
        let dir = tempfile::tempdir().unwrap();
        let open = |name: &str, damage: &dyn Fn(&Path)| {
            let root = dir.path().join(name);
            drop(Library::create(&root).unwrap());
            fs::write(
                root.join("tracks").join(format!("{}.mp3", "0".repeat(64))),
                b"kept",
            )
            .unwrap();
            damage(&root.join("library.db"));
            open_failure(&Library::open(&root).err().unwrap())
        };
        let overwrite = |database: &Path, at: usize| {
            let mut bytes = fs::read(database).unwrap();
            bytes[at..at + 4096].fill(0x5a);
            fs::write(database, bytes).unwrap();
        };
        for (name, damage) in [
            ("header", &(|db: &Path| overwrite(db, 0)) as &dyn Fn(&Path)),
            ("page", &|db| overwrite(db, 8192)),
            ("half", &|db| {
                let bytes = fs::read(db).unwrap();
                fs::write(db, &bytes[..bytes.len() / 2]).unwrap();
            }),
            ("gone", &|db| fs::remove_file(db).unwrap()),
        ] {
            assert_eq!(open(name, damage), CommandError::LibraryDamaged, "{name}");
        }
    }
}
