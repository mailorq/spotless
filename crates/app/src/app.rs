// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use spotless_audio::{Command, Player};
use spotless_core::Cancel;
use spotless_storage::Library;

use crate::import::Imports;
use crate::journal;
use crate::listening::Listening;
use crate::location::{Location, SharedLibrary};
use crate::media::{MediaControls, Overlay};
use crate::player;
use crate::shell::Shell;
use crate::slot::{Running, Slot};
use crate::tools::Tools;
use crate::view::{CommandError, FolderOffer, LibraryLocation, Snapshot, UseOutcome};

/// How long the exit waits for the engine thread before it gives up on it.
const PLAYER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
/// How long the exit waits for the listening state to reach the disk.
const LISTENING_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);
/// How long the exit waits for a running import to stop its processes.
const IMPORT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

/// The application of this process: one library, one player.
pub struct App {
    pub(crate) shell: Arc<dyn Shell>,
    pub(crate) player: Mutex<Option<Player>>,
    /// Counts the requests to play something else, see `play`.
    pub(crate) plays: AtomicU64,
    pub(crate) snapshot: Arc<Mutex<Snapshot>>,
    pub(crate) library: Arc<SharedLibrary>,
    location: Location,
    pub(crate) imports: Imports,
    pub(crate) tools: Tools,
    /// The download of an update; one at a time.
    updating: Slot,
    listening: Listening,
}

/// The update that runs. An import and an installation of ffmpeg are kept out until it is
/// dropped, since the installer would cut either of them off.
pub struct Update {
    updating: Running,
    _import: Running,
    _tools: Running,
}

impl Update {
    pub fn cancel(&self) -> &Cancel {
        &self.updating.cancel
    }
}

impl App {
    /// Starts the player and, on a thread of its own, opens the recorded library: a large one
    /// takes seconds to check. Operations that need the library wait for it. `data` is the folder
    /// of the files of this application on this computer. Without any of them the application
    /// runs on and says what is missing when it is asked for.
    pub fn start(
        data: Option<&Path>,
        shell: Arc<dyn Shell>,
        controls: Option<Box<dyn MediaControls>>,
    ) -> Arc<Self> {
        let location = Location::new(data);
        let library = Arc::new(SharedLibrary::opening());
        let listening = Listening::start(data);
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let player = Player::start(
            player::resolver(Arc::clone(&library)),
            player::forwarder(
                Arc::clone(&shell),
                Arc::clone(&snapshot),
                controls.map(Overlay::new),
                Arc::clone(&library),
                listening.clone(),
            ),
        )
        .inspect_err(|error| journal::failed("the player could not be started", error))
        .ok();
        let app = Arc::new(Self {
            shell,
            player: Mutex::new(player),
            plays: AtomicU64::new(0),
            snapshot,
            library,
            location,
            imports: Imports::new(),
            tools: Tools::new(data),
            updating: Slot::default(),
            listening,
        });
        let opening = Arc::clone(&app);
        thread::spawn(move || {
            opening.open_recorded();
            opening.clean_up();
        });
        app
    }

    fn open_recorded(&self) {
        let _opening = self.library.begin();
        match self.location.start() {
            Ok(opened) => {
                // Nothing else can have opened one: that waits for this to end.
                let _ = self.bind(opened);
            }
            Err(missing) => self.library.miss(missing),
        }
    }

    pub(crate) fn library(&self) -> Result<&Library, CommandError> {
        self.library.get().map(Arc::as_ref)
    }

    /// Makes `library` the library of this process and lets import use it.
    pub(crate) fn bind(&self, library: Library) -> Result<(), CommandError> {
        let library = Arc::new(library);
        self.library.set(Arc::clone(&library))?;
        self.resume_listening(&library);
        Ok(())
    }

    /// Removes what an import or an installation of ffmpeg that was killed left behind.
    fn clean_up(&self) {
        self.clean_up_tools();
        if let Some(library) = self.library.opened() {
            self.imports.empty_quarantine(library);
        }
    }

    /// Puts back the queue of the last run of this library, paused where it was left.
    fn resume_listening(&self, library: &Library) {
        if let Some(kept) = self.listening.attach(library.root()) {
            // Without a player there is nothing to resume, and the interface says so.
            let _ = self.send(Command::Restore {
                contents: kept.contents,
                cursor: kept.cursor,
                repeat: kept.repeat.into(),
                position: kept.position,
                duration: kept.duration,
            });
        }
    }

    pub fn library_location(&self) -> LibraryLocation {
        self.location.status(&self.library)
    }

    /// Offers the suggested folder, for a start without a library.
    pub fn suggest_library(&self) -> Result<FolderOffer, CommandError> {
        self.location.suggest(&self.library)
    }

    /// Offers the place for a library in `folder`, which the user picked.
    pub fn offer_library(&self, folder: &Path) -> Result<FolderOffer, CommandError> {
        self.location.offer_picked(folder)
    }

    /// Puts the library into the offered folder. With one open already the application has to
    /// start again, which the answer says; the running import, if any, stops on the way.
    pub fn use_library(&self, folder: u64) -> Result<UseOutcome, CommandError> {
        let outcome = self
            .location
            .use_offer(folder, &self.library, |library| self.bind(library))?;
        self.clean_up();
        Ok(outcome)
    }

    /// Opens the recorded library after the start could not.
    pub fn retry_library(&self) -> Result<(), CommandError> {
        self.location
            .retry(&self.library, |library| self.bind(library))?;
        self.clean_up();
        Ok(())
    }

    pub fn begin_update(&self) -> Result<Update, CommandError> {
        Ok(Update {
            updating: self.updating.begin().ok_or(CommandError::UpdateBusy)?,
            _import: self.imports.begin()?,
            _tools: self.tools.running.begin().ok_or(CommandError::ToolsBusy)?,
        })
    }

    /// Stops the download of an update, if any.
    pub fn cancel_update(&self) {
        self.updating.cancel();
    }

    /// The updater ends the process without the events of an exit, so the listening state is
    /// written first. Nothing is stopped: the installer may still fail to start.
    pub fn before_update(&self) {
        if !self.listening.flush(LISTENING_SHUTDOWN_TIMEOUT) {
            journal::warn("the listening state was not written in time");
        }
    }

    /// Stops playback and writes the library's write-ahead log into its database file. A shell
    /// that ends the process without running destructors has to call it before.
    pub fn shutdown(&self) {
        // A download that goes on would end in an installer that starts the application again.
        // It holds the two slots waited for below, so it is cancelled first.
        self.updating.cancel();
        // Waited for, so that it removes its partial files.
        if !self.tools.running.stop(IMPORT_SHUTDOWN_TIMEOUT) {
            journal::warn("the installation of ffmpeg did not stop in time");
        }
        if !self.imports.stop(IMPORT_SHUTDOWN_TIMEOUT) {
            journal::warn("the import did not stop in time");
        }
        let player = self
            .player
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(mut player) = player
            && !player.shutdown(PLAYER_SHUTDOWN_TIMEOUT)
        {
            journal::warn("the player did not stop in time");
        }
        // After the player, so that its last events are in.
        if !self.listening.stop(LISTENING_SHUTDOWN_TIMEOUT) {
            journal::warn("the listening state was not written in time");
        }
        if let Some(library) = self.library.opened()
            && let Err(error) = library.checkpoint()
        {
            journal::failed("the library could not be checkpointed", &error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::Event;

    struct Nobody;

    impl Shell for Nobody {
        fn tell(&self, _event: Event) {}
    }

    impl App {
        /// An application without files, for tests of what needs no sound.
        pub(crate) fn without_player() -> Self {
            Self::with_player(None, Tools::new(None))
        }

        pub(crate) fn with_player(player: Option<Player>, tools: Tools) -> Self {
            Self {
                shell: Arc::new(Nobody),
                player: Mutex::new(player),
                plays: AtomicU64::new(0),
                snapshot: Arc::default(),
                library: Arc::default(),
                location: Location::new(None),
                imports: Imports::new(),
                tools,
                updating: Slot::default(),
                listening: Listening::start(None),
            }
        }
    }

    #[test]
    fn shutdown_writes_the_log_into_the_database_and_stops_the_player() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        let library = Library::create(&root).unwrap();
        library.create_playlist("Mix", &[]).unwrap();
        let wal =
            || std::fs::metadata(root.join("library.db-wal")).map_or(0, |metadata| metadata.len());
        assert!(wal() > 0, "the commit is still in the log");

        let player = Player::start(Box::new(|_| None), Box::new(|_| {})).unwrap();
        let app = App::with_player(Some(player), Tools::new(None));
        app.bind(library).unwrap();
        assert_eq!(app.pause(), Ok(()));
        app.shutdown();
        assert_eq!(wal(), 0);
        assert_eq!(app.pause(), Err(CommandError::PlayerUnavailable));
        app.shutdown();
    }

    #[test]
    fn what_is_asked_right_after_the_start_waits_for_the_recorded_library() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        drop(Library::create(&root).unwrap());
        let app = App::start(Some(dir.path()), Arc::new(Nobody), None);
        assert!(app.tracks(10, 0).unwrap().is_empty());
        assert!(matches!(
            app.library_location(),
            LibraryLocation::Open { .. }
        ));
        app.shutdown();

        let empty = tempfile::tempdir().unwrap();
        let app = App::start(Some(empty.path()), Arc::new(Nobody), None);
        assert_eq!(app.tracks(10, 0), Err(CommandError::LibraryNotChosen));
        app.shutdown();
    }

    #[test]
    fn an_update_keeps_import_and_ffmpeg_out_and_ends_with_the_application() {
        let app = App::without_player();
        let update = app.begin_update().unwrap();
        assert_eq!(app.begin_update().err(), Some(CommandError::UpdateBusy));
        assert!(app.imports.begin().is_err());
        assert!(app.tools.running.begin().is_none());
        assert!(!update.cancel().is_cancelled());
        let waiting = std::thread::scope(|scope| {
            let cancel = update.cancel().clone();
            let holder = scope.spawn(move || {
                while !update.cancel().is_cancelled() {
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            app.shutdown();
            holder.join().unwrap();
            cancel
        });
        assert!(waiting.is_cancelled());
        assert!(app.begin_update().is_ok());
    }
}
