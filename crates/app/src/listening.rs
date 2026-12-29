// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the user was listening, kept across starts in two small files beside the settings: the
//! queue, written when it changes, and the place in it, written every few seconds while music
//! plays (docs/decisions/listening-state.md). The library database is not involved.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use spotless_audio::{EntryId, MAX_QUEUE_LEN, QueueContents};

use crate::journal;
use crate::location::replace_file;
use crate::view::{self, Repeat};

const QUEUE_FILE: &str = "listening-queue.json";
const PLACE_FILE: &str = "listening-place.json";
/// Every running copy shares the files, whatever library it has open: the one that holds this
/// lock keeps them until it ends.
const LOCK: &str = "listening.lock";
const VERSION: u32 = 1;
/// A full queue takes under 8 MiB.
const MAX_FILE: u64 = 16 * 1024 * 1024;
/// How much of the position an end of the process without a warning can lose.
const WRITE_EVERY: Duration = Duration::from_secs(5);

#[derive(Serialize, Deserialize)]
struct QueueFile {
    version: u32,
    /// The ids mean something only in the library they come from.
    library: PathBuf,
    /// Ties the place file to the queue it was written for.
    stamp: u64,
    tracks: Vec<String>,
    order: Vec<usize>,
    shuffle: bool,
}

#[derive(Serialize, Deserialize)]
struct PlaceFile {
    version: u32,
    stamp: u64,
    cursor: Option<usize>,
    position_ms: u64,
    duration_ms: Option<u64>,
    repeat: Repeat,
}

/// What the last run left behind.
#[derive(Debug, PartialEq)]
pub struct Kept {
    pub contents: QueueContents,
    pub cursor: Option<usize>,
    pub repeat: Repeat,
    pub position: Duration,
    pub duration: Option<Duration>,
}

#[derive(Debug)]
pub enum Change {
    Contents(QueueContents),
    /// The current entry, and its place in the play order.
    Current {
        cursor: Option<usize>,
        entry: Option<EntryId>,
    },
    Position {
        position_ms: u64,
        duration_ms: Option<u64>,
    },
    State {
        repeat: Repeat,
        playing: bool,
    },
}

/// Collects the changes and writes them. Nothing is written before a library is attached.
struct Keeper {
    folder: PathBuf,
    library: Option<PathBuf>,
    lock: Option<File>,
    contents: QueueContents,
    cursor: Option<usize>,
    /// `None` also right after a start, until the engine names the entry it took back.
    entry: Option<EntryId>,
    /// The queue the kept position belongs to, until the engine names one that holds tracks.
    restoring: Option<QueueContents>,
    repeat: Repeat,
    playing: bool,
    position_ms: u64,
    duration_ms: Option<u64>,
    stamp: u64,
    /// A place is written only beside a queue file of this run: any other stamp would orphan it.
    queue_written: bool,
    queue_dirty: bool,
    place_dirty: bool,
    /// Something changed that should not wait for the next turn.
    urgent: bool,
    /// The last write failed. A timer alone does not repeat it, so it is not logged over and over.
    stalled: bool,
}

impl Keeper {
    fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            library: None,
            lock: None,
            contents: QueueContents::default(),
            cursor: None,
            entry: None,
            restoring: None,
            repeat: Repeat::Off,
            playing: false,
            position_ms: 0,
            duration_ms: None,
            stamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos() as u64),
            queue_written: false,
            queue_dirty: false,
            place_dirty: false,
            urgent: false,
            stalled: false,
        }
    }

    /// Returns what was kept for `library`, and writes for it from now on.
    fn attach(&mut self, library: &Path) -> Option<Kept> {
        let kept = load(&self.folder, library);
        self.library = Some(library.to_path_buf());
        self.claim();
        // What was noted without a library is not listening in it, and must not replace its files.
        (self.queue_dirty, self.place_dirty, self.urgent) = (false, false, false);
        // The engine reports the restored queue before its position: without this the place
        // file would be rewritten from zero at once.
        if let Some(kept) = &kept {
            self.restoring = Some(kept.contents.clone());
            (self.cursor, self.entry, self.repeat) = (kept.cursor, None, kept.repeat);
            self.position_ms = view::millis(kept.position);
            self.duration_ms = kept.duration.map(view::millis);
        }
        kept
    }

    fn apply(&mut self, change: Change) {
        match change {
            Change::Contents(contents) => {
                // Another queue as the first to hold tracks means that the engine did not take
                // the kept one back, so its position goes.
                if !contents.tracks.is_empty()
                    && self.restoring.take().is_some_and(|kept| kept != contents)
                {
                    self.position_ms = 0;
                    self.duration_ms = None;
                }
                self.contents = contents;
                self.stamp = self.stamp.wrapping_add(1);
                self.queue_dirty = true;
                self.changed(true);
            }
            Change::Current { cursor, entry } if (cursor, entry) != (self.cursor, self.entry) => {
                // A position belongs to the entry it was reported for. A shuffle moves that entry
                // to another place in the order, and another queue may have its own at this one.
                if self.entry.is_some() && entry != self.entry {
                    self.position_ms = 0;
                    self.duration_ms = None;
                }
                (self.cursor, self.entry) = (cursor, entry);
                self.changed(true);
            }
            Change::Position {
                position_ms,
                duration_ms,
            } if (position_ms, duration_ms) != (self.position_ms, self.duration_ms) => {
                self.position_ms = position_ms;
                self.duration_ms = duration_ms;
                self.changed(false);
            }
            Change::State { repeat, playing }
                if (repeat, playing) != (self.repeat, self.playing) =>
            {
                self.repeat = repeat;
                self.playing = playing;
                self.changed(true);
            }
            Change::Current { .. } | Change::Position { .. } | Change::State { .. } => {}
        }
    }

    fn changed(&mut self, urgent: bool) {
        self.place_dirty = true;
        self.urgent |= urgent;
        self.stalled = false;
    }

    fn dirty(&self) -> bool {
        !self.stalled
            && self.library.is_some()
            && (self.queue_dirty || (self.place_dirty && self.queue_written))
    }

    /// Whether this copy is the one that writes.
    fn claim(&mut self) -> bool {
        if self.lock.is_none() {
            self.lock = fs::create_dir_all(&self.folder)
                .and_then(|()| {
                    File::options()
                        .create(true)
                        .truncate(false)
                        .write(true)
                        .open(self.folder.join(LOCK))
                })
                .inspect_err(|error| journal::failed("the listening state is not kept", error))
                .ok()
                .filter(|file| file.try_lock().is_ok());
        }
        self.lock.is_some()
    }

    /// A failed write is logged and tried again with the next change.
    fn flush(&mut self) {
        self.urgent = false;
        let Some(library) = self.library.clone() else {
            return;
        };
        if !self.claim() {
            self.stalled = true;
            return;
        }
        if self.queue_dirty {
            let queue = QueueFile {
                version: VERSION,
                library,
                stamp: self.stamp,
                tracks: self
                    .contents
                    .tracks
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                order: self.contents.order.clone(),
                shuffle: self.contents.shuffle,
            };
            match write(&self.folder.join(QUEUE_FILE), &queue) {
                Ok(()) => (self.queue_dirty, self.queue_written) = (false, true),
                Err(error) => {
                    self.stalled = true;
                    journal::failed("the queue could not be kept", &error);
                }
            }
        }
        if self.place_dirty && self.queue_written && !self.queue_dirty {
            let place = PlaceFile {
                version: VERSION,
                stamp: self.stamp,
                cursor: self.cursor,
                position_ms: self.position_ms,
                duration_ms: self.duration_ms,
                repeat: self.repeat,
            };
            match write(&self.folder.join(PLACE_FILE), &place) {
                Ok(()) => self.place_dirty = false,
                Err(error) => {
                    self.stalled = true;
                    journal::failed("the place in the queue could not be kept", &error);
                }
            }
        }
    }
}

fn write<T: Serialize>(file: &Path, value: &T) -> io::Result<()> {
    let text = serde_json::to_string(value)?;
    // One copy writes at a time, so one temporary name does and nothing piles up.
    replace_file(file, &file.with_extension("json.new"), text.as_bytes())
}

fn read<T: DeserializeOwned>(file: &Path) -> Option<T> {
    let mut text = Vec::new();
    match File::open(file).and_then(|open| open.take(MAX_FILE + 1).read_to_end(&mut text)) {
        Ok(_) if text.len() as u64 <= MAX_FILE => {}
        Ok(_) => return None,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => {
            journal::failed("a kept listening state could not be read", &error);
            return None;
        }
    }
    serde_json::from_slice(&text)
        .inspect_err(|_| journal::warn("a kept listening state is not readable"))
        .ok()
}

/// What was kept for `library`, if it holds up. The order is checked by the queue itself.
fn load(folder: &Path, library: &Path) -> Option<Kept> {
    let queue: QueueFile = read(&folder.join(QUEUE_FILE))?;
    if queue.version != VERSION
        || queue.library != library
        || queue.tracks.is_empty()
        || queue.tracks.len() > MAX_QUEUE_LEN
    {
        return None;
    }
    let tracks = queue
        .tracks
        .iter()
        .map(|id| id.parse())
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let place = read::<PlaceFile>(&folder.join(PLACE_FILE))
        .filter(|place| place.version == VERSION && place.stamp == queue.stamp);
    let (cursor, repeat, position, duration) = match place {
        Some(place) => (
            place.cursor,
            place.repeat,
            Duration::from_millis(place.position_ms),
            place.duration_ms.map(Duration::from_millis),
        ),
        // The process ended between the two writes: the queue from its start.
        None => (Some(0), Repeat::Off, Duration::ZERO, None),
    };
    Some(Kept {
        contents: QueueContents {
            tracks,
            order: queue.order,
            shuffle: queue.shuffle,
        },
        cursor,
        repeat,
        position,
        duration,
    })
}

enum Message {
    Attach(PathBuf, Sender<Option<Kept>>),
    Change(Change),
    #[cfg_attr(not(windows), allow(dead_code))]
    Flush(Sender<()>),
    Stop(Sender<()>),
}

fn run(mut keeper: Keeper, messages: &Receiver<Message>) {
    let mut written = Instant::now();
    loop {
        let received = if keeper.dirty() {
            messages.recv_timeout(WRITE_EVERY.saturating_sub(written.elapsed()))
        } else {
            messages.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        let mut next = match received {
            Ok(message) => Some(message),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        // A burst of changes, such as a row of skips, is written once.
        while let Some(message) = next {
            match message {
                Message::Attach(library, answer) => {
                    let _ = answer.send(keeper.attach(&library));
                }
                Message::Change(change) => keeper.apply(change),
                Message::Flush(done) => {
                    keeper.flush();
                    let _ = done.send(());
                }
                Message::Stop(done) => {
                    keeper.flush();
                    // Released before the answer: the caller may start another keeper at once.
                    drop(keeper.lock.take());
                    let _ = done.send(());
                    return;
                }
            }
            next = messages.try_recv().ok();
        }
        if keeper.dirty() && (keeper.urgent || written.elapsed() >= WRITE_EVERY) {
            keeper.flush();
            written = Instant::now();
        }
    }
    keeper.flush();
}

/// The handle to the thread that keeps the listening state. Without a data folder, or when the
/// thread cannot be started, nothing is kept.
#[derive(Clone)]
pub struct Listening {
    sender: Option<Sender<Message>>,
}

impl Listening {
    pub fn start(data_dir: Option<&Path>) -> Self {
        let sender = data_dir.and_then(|folder| {
            let (sender, messages) = mpsc::channel();
            let keeper = Keeper::new(folder.to_path_buf());
            thread::Builder::new()
                .name("listening".into())
                .spawn(move || run(keeper, &messages))
                .inspect_err(|error| journal::failed("the listening state is not kept", error))
                .ok()?;
            Some(sender)
        });
        Self { sender }
    }

    fn send(&self, message: Message) -> bool {
        self.sender
            .as_ref()
            .is_some_and(|sender| sender.send(message).is_ok())
    }

    /// Returns what was kept for `library` and keeps what happens from now on.
    pub fn attach(&self, library: &Path) -> Option<Kept> {
        let (answer, kept) = mpsc::channel();
        if !self.send(Message::Attach(library.to_path_buf(), answer)) {
            return None;
        }
        kept.recv().ok().flatten()
    }

    /// Never blocks: it is called for every event of the engine.
    pub fn note(&self, change: Change) {
        self.send(Message::Change(change));
    }

    /// Writes what is still unwritten and goes on; false when that did not end in time.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn flush(&self, timeout: Duration) -> bool {
        let (done, ended) = mpsc::channel();
        !self.send(Message::Flush(done)) || ended.recv_timeout(timeout).is_ok()
    }

    /// Writes what is still unwritten; false when that did not end in time.
    pub fn stop(&self, timeout: Duration) -> bool {
        let (done, ended) = mpsc::channel();
        !self.send(Message::Stop(done)) || ended.recv_timeout(timeout).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use spotless_core::TrackId;

    use super::*;

    fn queue(count: usize) -> QueueContents {
        QueueContents {
            tracks: (0..count).map(|_| TrackId::generate()).collect(),
            order: (0..count).rev().collect(),
            shuffle: true,
        }
    }

    fn current(cursor: usize, entry: u64) -> Change {
        Change::Current {
            cursor: Some(cursor),
            entry: Some(EntryId::from_raw(entry)),
        }
    }

    fn listen(folder: &Path, library: &Path, contents: &QueueContents) {
        let listening = Listening::start(Some(folder));
        assert_eq!(listening.attach(library), load(folder, library));
        listening.note(Change::Contents(contents.clone()));
        listening.note(current(1, 1));
        listening.note(Change::State {
            repeat: Repeat::All,
            playing: true,
        });
        listening.note(Change::Position {
            position_ms: 42_000,
            duration_ms: Some(180_000),
        });
        assert!(listening.stop(Duration::from_secs(5)));
    }

    #[test]
    fn a_stopped_run_is_found_again_by_the_same_library_only() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        let contents = queue(3);
        listen(dir.path(), &library, &contents);

        let kept = Listening::start(Some(dir.path())).attach(&library).unwrap();
        assert_eq!(
            kept,
            Kept {
                contents,
                cursor: Some(1),
                repeat: Repeat::All,
                position: Duration::from_secs(42),
                duration: Some(Duration::from_secs(180)),
            }
        );
        assert_eq!(load(dir.path(), &dir.path().join("another")), None);
    }

    #[test]
    fn nothing_is_written_before_a_library_is_attached() {
        let dir = tempfile::tempdir().unwrap();
        let listening = Listening::start(Some(dir.path()));
        listening.note(Change::Contents(queue(2)));
        assert!(listening.stop(Duration::from_secs(5)));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn the_initial_state_of_the_engine_does_not_replace_what_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        let contents = queue(3);
        listen(dir.path(), &library, &contents);

        let listening = Listening::start(Some(dir.path()));
        listening.note(Change::Current {
            cursor: None,
            entry: None,
        });
        listening.note(Change::State {
            repeat: Repeat::Off,
            playing: false,
        });
        assert!(listening.attach(&library).is_some());
        assert!(listening.stop(Duration::from_secs(5)));
        assert_eq!(load(dir.path(), &library).unwrap().cursor, Some(1));
    }

    #[test]
    fn what_happened_without_a_library_does_not_replace_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        listen(dir.path(), &library, &queue(3));
        let before = load(dir.path(), &library);

        let listening = Listening::start(Some(dir.path()));
        listening.note(Change::Contents(QueueContents::default()));
        listening.note(Change::State {
            repeat: Repeat::One,
            playing: false,
        });
        assert_eq!(listening.attach(&library), before);
        assert!(listening.stop(Duration::from_secs(5)));
        assert_eq!(load(dir.path(), &library), before);
    }

    #[test]
    fn a_change_without_a_queue_leaves_the_place_of_another_library() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        listen(dir.path(), &library, &queue(3));
        let before = load(dir.path(), &library);

        let listening = Listening::start(Some(dir.path()));
        assert_eq!(listening.attach(&dir.path().join("another")), None);
        listening.note(Change::State {
            repeat: Repeat::One,
            playing: false,
        });
        assert!(listening.stop(Duration::from_secs(5)));
        assert_eq!(load(dir.path(), &library), before);
    }

    #[test]
    fn a_run_that_ends_right_after_a_start_keeps_the_position() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        listen(dir.path(), &library, &queue(3));

        let listening = Listening::start(Some(dir.path()));
        let kept = listening.attach(&library).unwrap();
        // What the engine says on taking the queue back, before it reports the position. A
        // shuffle switched just before shows the queue that was still empty.
        listening.note(Change::Contents(QueueContents::default()));
        listening.note(Change::Contents(kept.contents));
        listening.note(current(kept.cursor.unwrap(), 7));
        assert!(listening.flush(Duration::from_secs(5)));
        let found = load(dir.path(), &library).unwrap();
        assert_eq!(found.position, Duration::from_secs(42));
    }

    #[test]
    fn another_queue_at_the_same_place_starts_at_zero() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        let listening = Listening::start(Some(dir.path()));
        listening.attach(&library);
        listening.note(Change::Contents(queue(3)));
        listening.note(current(1, 1));
        listening.note(Change::Position {
            position_ms: 90_000,
            duration_ms: None,
        });
        listening.note(Change::Contents(queue(2)));
        listening.note(current(1, 4));
        assert!(listening.flush(Duration::from_secs(5)));
        let found = load(dir.path(), &library).unwrap();
        assert_eq!(found.position, Duration::ZERO);
    }

    #[test]
    fn a_kept_queue_that_did_not_come_back_takes_no_position_along() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        listen(dir.path(), &library, &queue(3));

        let listening = Listening::start(Some(dir.path()));
        listening.attach(&library);
        // The engine refused the kept queue, and the first one it names is another.
        listening.note(Change::Contents(queue(2)));
        listening.note(current(0, 1));
        assert!(listening.flush(Duration::from_secs(5)));
        let found = load(dir.path(), &library).unwrap();
        assert_eq!(found.position, Duration::ZERO);
    }

    #[test]
    fn a_shuffle_keeps_the_position_of_the_entry_that_plays() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        let listening = Listening::start(Some(dir.path()));
        listening.attach(&library);
        listening.note(Change::Contents(queue(3)));
        listening.note(current(2, 1));
        listening.note(Change::Position {
            position_ms: 90_000,
            duration_ms: None,
        });
        listening.note(Change::Contents(queue(3)));
        listening.note(current(0, 1));
        assert!(listening.flush(Duration::from_secs(5)));
        let found = load(dir.path(), &library).unwrap();
        assert_eq!(found.position, Duration::from_secs(90));
    }

    #[test]
    fn a_write_that_failed_waits_for_the_next_change() {
        let dir = tempfile::tempdir().unwrap();
        // A folder stands where the new file goes.
        fs::create_dir(dir.path().join("listening-queue.json.new")).unwrap();
        let mut keeper = Keeper::new(dir.path().to_path_buf());
        keeper.attach(&dir.path().join("library"));
        keeper.apply(Change::Contents(queue(2)));
        keeper.flush();
        assert!(
            !keeper.dirty(),
            "nothing wakes the thread to write it again"
        );
        keeper.apply(Change::Position {
            position_ms: 100,
            duration_ms: None,
        });
        assert!(keeper.dirty());
    }

    #[test]
    fn a_second_copy_leaves_the_files_of_the_first_alone() {
        let dir = tempfile::tempdir().unwrap();
        let (first_library, second_library) = (dir.path().join("a"), dir.path().join("b"));
        let first = Listening::start(Some(dir.path()));
        first.attach(&first_library);
        first.note(Change::Contents(queue(2)));
        assert!(first.flush(Duration::from_secs(5)));

        let second = Listening::start(Some(dir.path()));
        second.attach(&second_library);
        second.note(Change::Contents(queue(3)));
        assert!(second.flush(Duration::from_secs(5)));
        assert!(load(dir.path(), &first_library).is_some());

        // Once the first copy is gone, the second keeps what it plays.
        assert!(first.stop(Duration::from_secs(5)));
        second.note(current(0, 1));
        assert!(second.stop(Duration::from_secs(5)));
        assert!(load(dir.path(), &second_library).is_some());
    }

    #[test]
    fn a_flush_writes_the_position_and_keeps_keeping() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        let listening = Listening::start(Some(dir.path()));
        listening.attach(&library);
        listening.note(Change::Contents(queue(2)));
        listening.note(current(0, 1));
        listening.note(Change::Position {
            position_ms: 1500,
            duration_ms: None,
        });
        assert!(listening.flush(Duration::from_secs(5)));
        let found = load(dir.path(), &library).unwrap();
        assert_eq!(found.position, Duration::from_millis(1500));

        listening.note(current(1, 2));
        assert!(listening.stop(Duration::from_secs(5)));
        assert_eq!(load(dir.path(), &library).unwrap().cursor, Some(1));
    }

    #[test]
    fn the_place_of_another_queue_is_not_used() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        listen(dir.path(), &library, &queue(3));
        let file = dir.path().join(QUEUE_FILE);
        let mut kept: QueueFile = read(&file).unwrap();
        kept.stamp = kept.stamp.wrapping_add(1);
        write(&file, &kept).unwrap();

        let found = load(dir.path(), &library).unwrap();
        assert_eq!((found.cursor, found.position), (Some(0), Duration::ZERO));
    }

    #[test]
    fn damaged_or_foreign_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("library");
        for text in ["", "{", "[]", r#"{"version":99}"#] {
            let _ = fs::remove_file(dir.path().join(QUEUE_FILE));
            fs::write(dir.path().join(QUEUE_FILE), text).unwrap();
            assert_eq!(load(dir.path(), &library), None, "{text:?}");
        }
        listen(dir.path(), &library, &queue(2));
        let file = dir.path().join(QUEUE_FILE);
        let mut kept: QueueFile = read(&file).unwrap();
        kept.tracks[0] = "../../x".into();
        write(&file, &kept).unwrap();
        assert_eq!(load(dir.path(), &library), None);
        fs::write(&file, vec![b' '; MAX_FILE as usize + 1]).unwrap();
        assert_eq!(load(dir.path(), &library), None);
    }
}
