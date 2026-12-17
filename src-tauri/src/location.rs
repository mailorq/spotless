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
use crate::slot::Slot;

const SETTINGS_FILE: &str = "settings.json";
const SETTINGS_VERSION: u32 = 1;
/// The folder a library goes into inside a picked folder that holds other things.
const SUBFOLDER: &str = "Spotless";
/// Below this much free space the offer points it out.
const LOW_SPACE: u64 = 2 << 30;

#[derive(Debug, Serialize, Deserialize)]
struct Settings {
    version: u32,
    library: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
enum Recorded {
    Library(PathBuf),
    Nothing,
    /// The file is there but cannot be read or understood.
    Unreadable,
}

fn read_settings(file: &Path) -> Recorded {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Recorded::Nothing,
        Err(_) => return Recorded::Unreadable,
    };
    match serde_json::from_str::<Settings>(&text) {
        Ok(settings) if settings.library.is_absolute() => Recorded::Library(settings.library),
        _ => Recorded::Unreadable,
    }
}

/// Replaces the settings file in one step, so a crash leaves either the old or the new one.
fn write_settings(file: &Path, library: &Path) -> io::Result<()> {
    let settings = Settings {
        version: SETTINGS_VERSION,
        library: library.to_path_buf(),
    };
    let text = serde_json::to_string_pretty(&settings)?;
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let temporary = file.with_extension("json.new");
    let mut out = File::create(&temporary)?;
    out.write_all(text.as_bytes())?;
    out.sync_all()?;
    drop(out);
    fs::rename(&temporary, file)
}

/// Where a library goes for a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub root: PathBuf,
    /// A library is there already; it is opened, not created.
    pub existing: bool,
}

/// Decides where the library goes for `folder`: into the folder itself when it holds a library
/// or nothing, otherwise into its subfolder `Spotless`.
pub fn place(folder: &Path) -> Result<Place, CommandError> {
    // The library needs its path as text, as SQLite does.
    if folder.to_str().is_none() || !folder.is_absolute() {
        return Err(CommandError::FolderUnavailable);
    }
    if on_network(folder) {
        return Err(CommandError::NetworkFolder);
    }
    let state = |root: &Path| Library::inspect(root).map_err(|_| CommandError::FolderUnavailable);
    let at = |root: PathBuf, existing| Ok(Place { root, existing });
    match state(folder)? {
        FolderState::Library => at(folder.to_path_buf(), true),
        FolderState::Free => at(folder.to_path_buf(), false),
        FolderState::Taken => {
            let root = folder.join(SUBFOLDER);
            match state(&root)? {
                FolderState::Library => at(root, true),
                FolderState::Free => at(root, false),
                FolderState::Taken => Err(CommandError::FolderTaken),
            }
        }
    }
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

/// Whether two paths name one folder, also when they are spelled differently.
fn same_folder(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (fs::canonicalize(a), fs::canonicalize(b)),
            (Ok(a), Ok(b)) if a == b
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
        _ => CommandError::LibraryUnavailable,
    }
}

fn open_or_create(place: &Place) -> Result<Library, CommandError> {
    let opened = if place.existing {
        Library::open(&place.root)
    } else {
        Library::create(&place.root)
    };
    opened.map_err(|error| {
        eprintln!("the library could not be opened: {error}");
        match error {
            StorageError::DirectoryNotEmpty => CommandError::FolderTaken,
            error => open_failure(&error),
        }
    })
}

/// Why no library is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Missing {
    /// No location is recorded.
    #[default]
    NotChosen,
    /// The settings file cannot be read, so the location is unknown.
    Lost,
    /// The recorded library did not open.
    Failed {
        root: Option<PathBuf>,
        error: CommandError,
    },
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
        self.opened.get().ok_or_else(|| match self.missing() {
            Missing::NotChosen | Missing::Lost => CommandError::LibraryNotChosen,
            Missing::Failed { error, .. } => error,
        })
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

pub struct Location {
    /// Unknown when the local application data folder is.
    settings: Option<PathBuf>,
    suggested: Option<PathBuf>,
    /// The location tried at the start, for another attempt.
    recorded: Mutex<Option<PathBuf>>,
    /// The latest suggested or picked folder, with the id the webview knows it by.
    offered: Mutex<Option<(u64, Place)>>,
    next_id: AtomicU64,
    /// Opening, creating or switching; one at a time.
    changing: Slot,
}

impl Location {
    pub fn new(data_dir: Option<&Path>) -> Self {
        Self {
            settings: data_dir.map(|dir| dir.join(SETTINGS_FILE)),
            suggested: data_dir.map(|dir| dir.join("library")),
            recorded: Mutex::new(None),
            offered: Mutex::new(None),
            next_id: AtomicU64::new(1),
            changing: Slot::default(),
        }
    }

    /// Opens the recorded library. Without a settings file, a library that earlier versions
    /// kept in the suggested folder is taken as recorded. Nothing is ever created here.
    pub fn start(&self) -> Result<Library, Missing> {
        let Some(settings) = &self.settings else {
            return Err(Missing::Failed {
                root: None,
                error: CommandError::LibraryUnavailable,
            });
        };
        let root = match read_settings(settings) {
            Recorded::Library(root) => root,
            Recorded::Unreadable => return Err(Missing::Lost),
            Recorded::Nothing => match &self.suggested {
                Some(root) if matches!(Library::inspect(root), Ok(FolderState::Library)) => {
                    root.clone()
                }
                _ => return Err(Missing::NotChosen),
            },
        };
        *self.recorded.lock().unwrap_or_else(PoisonError::into_inner) = Some(root.clone());
        self.open_recorded(&root)
    }

    fn open_recorded(&self, root: &Path) -> Result<Library, Missing> {
        match Library::open(root) {
            Ok(library) => {
                self.record(root);
                Ok(library)
            }
            Err(error) => {
                eprintln!("the library could not be opened: {error}");
                Err(Missing::Failed {
                    root: Some(root.to_path_buf()),
                    error: open_failure(&error),
                })
            }
        }
    }

    /// Writes `root` into the settings file unless it is there already. A failure is logged:
    /// the library still opens, and the next start asks again.
    fn record(&self, root: &Path) -> bool {
        let Some(settings) = &self.settings else {
            return false;
        };
        if read_settings(settings) == Recorded::Library(root.to_path_buf()) {
            return true;
        }
        write_settings(settings, root)
            .inspect_err(|error| eprintln!("the settings could not be written: {error}"))
            .is_ok()
    }

    fn offer(&self, place: Place) -> ipc::FolderOffer {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let available = available(&place.root);
        let offer = ipc::FolderOffer {
            id,
            path: place.root.to_string_lossy().into_owned(),
            existing: place.existing,
            available_bytes: available,
            low_space: available.is_some_and(|bytes| bytes < LOW_SPACE),
        };
        *self.offered.lock().unwrap_or_else(PoisonError::into_inner) = Some((id, place));
        offer
    }

    fn offered(&self, id: u64) -> Result<Place, CommandError> {
        match &*self.offered.lock().unwrap_or_else(PoisonError::into_inner) {
            Some((offered, place)) if *offered == id => Ok(place.clone()),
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

#[tauri::command]
pub fn library_location(state: State<'_, AppState>) -> ipc::LibraryLocation {
    state.location.status(&state.library)
}

/// Offers the suggested folder.
#[tauri::command(async)]
pub fn library_suggest(state: State<'_, AppState>) -> Result<ipc::FolderOffer, CommandError> {
    let location = &state.location;
    let suggested = location
        .suggested
        .as_deref()
        .ok_or(CommandError::LibraryUnavailable)?;
    Ok(location.offer(place(suggested)?))
}

/// Lets the user pick a folder; `None` when the dialog was closed.
#[tauri::command]
pub async fn library_choose_folder(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Result<Option<ipc::FolderOffer>, CommandError> {
    let picked = dialogs::pick(&window, |dialog| dialog.pick_folder())
        .await
        .map_err(|_| CommandError::FolderUnavailable)?;
    let Some(folder) = picked else {
        return Ok(None);
    };
    let place = tauri::async_runtime::spawn_blocking(move || place(&folder))
        .await
        .map_err(|_| CommandError::FolderUnavailable)??;
    Ok(Some(state.location.offer(place)))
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
    let place = location.offered(folder)?;
    let settings = location
        .settings
        .clone()
        .ok_or(CommandError::LibraryUnavailable)?;
    let _changing = location
        .changing
        .begin()
        .ok_or(CommandError::InvalidInput)?;
    let open = state
        .library
        .opened()
        .map(|library| library.root().to_path_buf());
    if open
        .as_deref()
        .is_some_and(|open| same_folder(open, &place.root))
    {
        return Ok(ipc::UseOutcome::Current);
    }
    let chosen = place.clone();
    let library = tauri::async_runtime::spawn_blocking(move || open_or_create(&chosen))
        .await
        .map_err(|_| CommandError::LibraryUnavailable)??;
    if open.is_some() {
        // Released before the restart, which opens it again.
        drop(library);
        write_settings(&settings, &place.root).map_err(|error| {
            eprintln!("the settings could not be written: {error}");
            CommandError::StorageFailed
        })?;
        app.request_restart();
        return Ok(ipc::UseOutcome::Restarting);
    }
    if !location.record(&place.root) {
        return Err(CommandError::StorageFailed);
    }
    state.bind(library)?;
    Ok(ipc::UseOutcome::Opened)
}

/// Tries the recorded library again.
#[tauri::command]
pub async fn library_retry(state: State<'_, AppState>) -> Result<(), CommandError> {
    let location = &state.location;
    let _changing = location
        .changing
        .begin()
        .ok_or(CommandError::InvalidInput)?;
    if state.library.opened().is_some() {
        return Ok(());
    }
    let root = location
        .recorded
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .ok_or(CommandError::LibraryNotChosen)?;
    let opened =
        tauri::async_runtime::spawn_blocking(move || Library::open(&root).map(|l| (l, root)))
            .await
            .map_err(|_| CommandError::LibraryUnavailable)?;
    match opened {
        Ok((library, root)) => {
            location.record(&root);
            state.bind(library)
        }
        Err(error) => {
            eprintln!("the library could not be opened: {error}");
            let code = open_failure(&error);
            if let Missing::Failed { root, .. } = state.library.missing() {
                state.library.miss(Missing::Failed { root, error: code });
            }
            Err(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_a_damaged_file_is_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("app").join(SETTINGS_FILE);
        assert_eq!(read_settings(&file), Recorded::Nothing);

        let root = dir.path().join("music");
        write_settings(&file, &root).unwrap();
        assert_eq!(read_settings(&file), Recorded::Library(root.clone()));
        assert!(!file.with_extension("json.new").exists());

        let other = dir.path().join("other");
        write_settings(&file, &other).unwrap();
        assert_eq!(read_settings(&file), Recorded::Library(other));

        for damaged in [
            "",
            "{",
            "{\"version\":1}",
            "{\"version\":1,\"library\":\"relative\"}",
        ] {
            fs::write(&file, damaged).unwrap();
            assert_eq!(read_settings(&file), Recorded::Unreadable, "{damaged}");
        }
    }

    #[test]
    fn a_folder_with_other_things_gets_a_subfolder() {
        let dir = tempfile::tempdir().unwrap();
        let empty = dir.path().join("empty");
        fs::create_dir(&empty).unwrap();
        assert_eq!(
            place(&empty),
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
            place(&music),
            Ok(Place {
                root: inside.clone(),
                existing: false
            })
        );

        drop(Library::create(&inside).unwrap());
        assert_eq!(
            place(&music),
            Ok(Place {
                root: inside.clone(),
                existing: true
            })
        );
        assert_eq!(
            place(&inside),
            Ok(Place {
                root: inside.clone(),
                existing: true
            })
        );

        fs::remove_dir_all(&inside).unwrap();
        fs::create_dir(&inside).unwrap();
        fs::write(inside.join("notes.txt"), b"x").unwrap();
        assert_eq!(place(&music), Err(CommandError::FolderTaken));
        assert_eq!(
            place(Path::new("relative")),
            Err(CommandError::FolderUnavailable)
        );
    }

    #[cfg(windows)]
    #[test]
    fn shares_are_refused() {
        assert!(is_unc(Path::new(r"\\server\share\music")));
        assert!(is_unc(Path::new(r"\\?\UNC\server\share\music")));
        assert!(!is_unc(Path::new(r"C:\music")));
        assert!(!is_unc(Path::new(r"\\?\C:\music")));
        assert_eq!(
            place(Path::new(r"\\server.invalid\share\music")),
            Err(CommandError::NetworkFolder)
        );
    }

    #[test]
    fn the_start_opens_only_what_is_recorded_and_never_creates() {
        let dir = tempfile::tempdir().unwrap();
        let location = Location::new(Some(dir.path()));
        assert_eq!(location.start().err(), Some(Missing::NotChosen));
        assert!(!dir.path().join("library").exists());

        let root = dir.path().join("elsewhere");
        write_settings(&dir.path().join(SETTINGS_FILE), &root).unwrap();
        assert_eq!(
            location.start().err(),
            Some(Missing::Failed {
                root: Some(root.clone()),
                error: CommandError::LibraryMissing
            })
        );
        assert!(!root.exists(), "a missing library is not replaced");

        drop(Library::create(&root).unwrap());
        let held = location.start().unwrap();
        assert_eq!(
            location.start().err(),
            Some(Missing::Failed {
                root: Some(root.clone()),
                error: CommandError::LibraryLocked
            })
        );
        drop(held);

        fs::write(dir.path().join(SETTINGS_FILE), "{").unwrap();
        assert_eq!(location.start().err(), Some(Missing::Lost));
    }

    #[test]
    fn a_library_of_earlier_versions_is_opened_and_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let earlier = dir.path().join("library");
        drop(Library::create(&earlier).unwrap());
        let location = Location::new(Some(dir.path()));
        let library = location.start().unwrap();
        assert_eq!(library.root(), earlier);
        assert_eq!(
            read_settings(&dir.path().join(SETTINGS_FILE)),
            Recorded::Library(earlier)
        );
    }

    #[test]
    fn an_offer_is_used_only_by_its_own_id() {
        let dir = tempfile::tempdir().unwrap();
        let location = Location::new(Some(dir.path()));
        let first = location.offer(place(&dir.path().join("a")).unwrap());
        let second = location.offer(place(&dir.path().join("b")).unwrap());
        assert_eq!(location.offered(first.id), Err(CommandError::InvalidInput));
        assert_eq!(
            location.offered(second.id).map(|place| place.root),
            Ok(dir.path().join("b"))
        );
        assert!(!second.existing);
        assert!(second.available_bytes.is_some());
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
            open_failure(&StorageError::DatabaseCorrupt),
            CommandError::LibraryUnavailable
        );
    }
}
