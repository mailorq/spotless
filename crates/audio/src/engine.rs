// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::VecDeque;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use spotless_core::{AudioContainer, PlaybackStatus, RepeatMode, TrackId, Volume};

use crate::control::{Controller, Effect, PlaybackError, Snapshot};
use crate::output::{DeviceFault, DeviceOutput, Output};
use crate::queue::{EntryId, QueueContents, QueueEntry};
use crate::session::{Session, SessionStatus};

/// How often the engine looks after the track, which bounds the gap before the next one.
const TICK: Duration = Duration::from_millis(100);
/// While a track plays, its position is reported after it moved this far: every second tick, as
/// each report makes the interface draw a frame. A jump further than this shows at once.
const POSITION_STEP: Duration = Duration::from_millis(150);
/// At most this many upcoming entries are sent with a queue update.
pub const QUEUE_VIEW_LIMIT: usize = 1_000;
/// A device lost again sooner than this after reopening is given up on.
const REOPEN_INTERVAL: Duration = Duration::from_secs(1);
/// A pause longer than this releases the output device, since an open output stream can keep
/// the system awake; resuming reopens it at the same position.
#[cfg(not(test))]
const IDLE_RELEASE: Duration = Duration::from_secs(60);
#[cfg(test)]
const IDLE_RELEASE: Duration = Duration::from_millis(300);

/// A position and the duration of its track.
type Place = (Duration, Option<Duration>);

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    PlayTracks {
        tracks: Vec<TrackId>,
        start: Option<usize>,
    },
    Pause,
    Resume,
    Toggle,
    Stop,
    Next,
    Previous,
    Seek(Duration),
    SetVolume(Volume),
    SetRepeat(RepeatMode),
    SetShuffle(bool),
    Enqueue(Vec<TrackId>),
    PlayNext(Vec<TrackId>),
    Remove(EntryId),
    Move {
        entry: EntryId,
        to: usize,
    },
    Clear,
    /// The queue and place of an earlier run, paused. Ignored once something is queued.
    Restore {
        contents: QueueContents,
        cursor: Option<usize>,
        repeat: RepeatMode,
        position: Duration,
        duration: Option<Duration>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerState {
    pub status: PlaybackStatus,
    pub current: Option<QueueEntry>,
    pub duration: Option<Duration>,
    pub volume: Volume,
    pub repeat: RepeatMode,
    pub shuffle: bool,
    pub error: Option<PlaybackError>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueueView {
    pub current: Option<QueueEntry>,
    /// The next entries in play order, at most `QUEUE_VIEW_LIMIT`.
    pub upcoming: Vec<QueueEntry>,
    pub upcoming_total: usize,
    /// Place of the current entry in the play order.
    pub cursor: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    State(PlayerState),
    Queue(QueueView),
    /// Sent before the `Queue` event when the entries or their order changed.
    Contents(QueueContents),
    Position {
        position: Duration,
        duration: Option<Duration>,
    },
}

/// Finds the pool file of a track.
pub type ResolveTrack = Box<dyn Fn(TrackId) -> Option<(PathBuf, AudioContainer)> + Send>;
/// Receives events on the engine thread; it must return quickly.
pub type OnEvent = Box<dyn FnMut(Event) + Send>;
/// Opens an output whose faults are reported with the given output number.
pub(crate) type OpenOutput =
    Box<dyn FnMut(Sender<Message>, u64) -> Result<Box<dyn Output>, PlaybackError> + Send>;

pub(crate) enum Message {
    Command(Command),
    /// `output` numbers the output that reported it; a replaced output may still report late.
    DeviceFault {
        fault: DeviceFault,
        output: u64,
    },
    Shutdown,
}

/// Handle to the playback engine thread. Dropping it stops playback and joins the thread.
pub struct Player {
    sender: Sender<Message>,
    thread: Option<JoinHandle<()>>,
    /// Signals that the engine thread has finished.
    finished: Receiver<()>,
}

impl Player {
    /// Starts the engine on the system default output device. The device is opened when the
    /// first track starts and reopened after it disappears.
    pub fn start(resolve: ResolveTrack, on_event: OnEvent) -> io::Result<Self> {
        Self::with_output(resolve, on_event, Box::new(open_default_device))
    }

    pub(crate) fn with_output(
        resolve: ResolveTrack,
        on_event: OnEvent,
        open_output: OpenOutput,
    ) -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let engine_sender = sender.clone();
        let (done, finished) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("spotless-player".into())
            .spawn(move || {
                Engine::new(resolve, on_event, open_output, engine_sender).run(&receiver);
                let _ = done.send(());
            })?;
        Ok(Self {
            sender,
            thread: Some(thread),
            finished,
        })
    }

    /// Stops playback with a short fade and waits for the engine thread for at most `timeout`.
    /// Returns `false` when it did not finish in time; the thread is then left to the process
    /// exit instead of blocking it.
    pub fn shutdown(&mut self, timeout: Duration) -> bool {
        let Some(thread) = self.thread.take() else {
            return true;
        };
        let _ = self.sender.send(Message::Shutdown);
        match self.finished.recv_timeout(timeout) {
            Err(RecvTimeoutError::Timeout) => false,
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {
                let _ = thread.join();
                true
            }
        }
    }

    /// Queues a command. Returns `false` when the engine is no longer running.
    pub fn send(&self, command: Command) -> bool {
        self.sender.send(Message::Command(command)).is_ok()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.sender.send(Message::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn open_default_device(
    sender: Sender<Message>,
    output: u64,
) -> Result<Box<dyn Output>, PlaybackError> {
    let output = DeviceOutput::open_default(move |fault| {
        let _ = sender.send(Message::DeviceFault { fault, output });
    })?;
    Ok(Box::new(output))
}

struct Engine {
    controller: Controller,
    session: Option<Session>,
    output: Option<Box<dyn Output>>,
    open_output: OpenOutput,
    resolve: ResolveTrack,
    on_event: OnEvent,
    sender: Sender<Message>,
    random: SplitMix64,
    last_state: Option<PlayerState>,
    /// The position last sent, with the duration.
    last_position: Option<Place>,
    /// Revision of the queue contents last sent.
    sent_revision: u64,
    /// When the output was last reopened after a device loss.
    reopened_at: Option<Instant>,
    paused_since: Option<Instant>,
    /// A paused track whose session and output were released after a long pause.
    released: Option<Released>,
    /// Number of the current output; faults from earlier outputs are ignored.
    outputs_opened: u64,
}

#[derive(Clone, Copy, Debug)]
struct Released {
    position: Duration,
    duration: Option<Duration>,
}

impl Engine {
    fn new(
        resolve: ResolveTrack,
        on_event: OnEvent,
        open_output: OpenOutput,
        sender: Sender<Message>,
    ) -> Self {
        Self {
            controller: Controller::default(),
            session: None,
            output: None,
            open_output,
            resolve,
            on_event,
            sender,
            random: SplitMix64::from_os(),
            last_state: None,
            last_position: None,
            sent_revision: 0,
            reopened_at: None,
            paused_since: None,
            released: None,
            outputs_opened: 0,
        }
    }

    fn run(mut self, receiver: &Receiver<Message>) {
        self.emit_state();
        self.emit_queue();
        // Position updates follow a clock, not the stream of commands, so a burst of commands
        // (dragging the volume slider) does not multiply them.
        let mut next_tick = Instant::now() + TICK;
        loop {
            let wait = next_tick.saturating_duration_since(Instant::now());
            match receiver.recv_timeout(wait) {
                Ok(Message::Command(command)) => self.handle(command),
                Ok(Message::DeviceFault { fault, output }) => {
                    if output == self.outputs_opened {
                        self.device_fault(fault);
                    }
                }
                Ok(Message::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.poll_session();
            self.emit_state();
            if Instant::now() >= next_tick {
                self.release_if_idle();
                self.emit_position();
                next_tick = Instant::now() + TICK;
            }
        }
        // A dropped session fades out over `RAMP`; the output closes only after the fade has played.
        if self.session.take().is_some() {
            thread::sleep(crate::source::RAMP * 2);
        }
    }

    fn handle(&mut self, command: Command) {
        let current_before = self.controller.queue().current().map(|entry| entry.id);
        let mut queue_changed = false;
        let effects = match command {
            Command::PlayTracks { tracks, start } => {
                queue_changed = true;
                let random = &mut self.random;
                self.controller
                    .play_tracks(&tracks, start, &mut |below| random.below(below))
                    .unwrap_or_default()
            }
            Command::Pause => self.controller.pause(),
            Command::Resume => self.controller.resume(),
            Command::Toggle => self.controller.toggle(),
            Command::Stop => self.controller.stop(),
            Command::Next => {
                queue_changed = true;
                self.controller.skip_next()
            }
            Command::Previous => {
                queue_changed = true;
                let position = self.position().unwrap_or_default();
                self.controller.skip_previous(position)
            }
            Command::Seek(position) => self.controller.seek(position),
            Command::SetVolume(volume) => self.controller.set_volume(volume),
            Command::SetRepeat(repeat) => {
                self.controller.set_repeat(repeat);
                Vec::new()
            }
            Command::SetShuffle(on) => {
                queue_changed = true;
                let random = &mut self.random;
                self.controller
                    .set_shuffle(on, &mut |below| random.below(below));
                Vec::new()
            }
            Command::Restore {
                contents,
                cursor,
                repeat,
                position,
                duration,
            } => {
                // A choice made before this arrives wins.
                if self.controller.queue().is_empty()
                    && self.controller.restore(&contents, cursor, repeat).is_ok()
                {
                    queue_changed = true;
                    if self.controller.snapshot().status == PlaybackStatus::Paused {
                        self.released = Some(Released { position, duration });
                    }
                }
                Vec::new()
            }
            Command::Enqueue(tracks) => {
                queue_changed = self.controller.enqueue(&tracks).is_ok();
                Vec::new()
            }
            Command::PlayNext(tracks) => {
                queue_changed = self.controller.play_next(&tracks).is_ok();
                Vec::new()
            }
            Command::Remove(entry) => {
                queue_changed = true;
                self.controller.remove(entry)
            }
            Command::Move { entry, to } => {
                queue_changed = self.controller.move_entry(entry, to).is_ok();
                Vec::new()
            }
            Command::Clear => {
                queue_changed = true;
                self.controller.clear()
            }
        };
        let skipped = self.apply(effects);
        // Any change of the current entry moves it between "now playing" and "next up".
        let current_after = self.controller.queue().current().map(|entry| entry.id);
        if skipped || queue_changed || current_after != current_before {
            self.emit_queue();
        }
    }

    /// Applies effects in order; a track that cannot be opened is reported to the controller,
    /// whose answer is applied in turn. A work list instead of recursion keeps a long run of
    /// broken tracks from growing the stack. Returns `true` when the current entry changed.
    fn apply(&mut self, effects: Vec<Effect>) -> bool {
        let mut skipped = false;
        let mut pending: VecDeque<Effect> = effects.into();
        while let Some(effect) = pending.pop_front() {
            let follow_up = match effect {
                Effect::Load {
                    track,
                    start,
                    paused,
                } => self.load(track, start, paused).err(),
                Effect::Seek(position) => self.seek(position).err(),
                Effect::Pause => {
                    self.with_session(|session| session.set_paused(true));
                    self.paused_since = Some(Instant::now());
                    None
                }
                Effect::Resume => {
                    self.paused_since = None;
                    match self.released.take() {
                        Some(released) => self.resume_released(released.position).err(),
                        None => {
                            self.with_session(|session| session.set_paused(false));
                            None
                        }
                    }
                }
                Effect::SetVolume(volume) => {
                    self.with_session(|session| session.set_gain(volume.gain()));
                    None
                }
                Effect::Unload => {
                    self.session = None;
                    self.released = None;
                    self.release_output();
                    None
                }
            };
            if let Some(error) = follow_up {
                self.session = None;
                pending.extend(self.controller.track_failed(error));
                skipped = true;
            }
        }
        skipped
    }

    fn load(&mut self, track: TrackId, start: Duration, paused: bool) -> Result<(), PlaybackError> {
        self.session = None;
        self.released = None;
        self.paused_since = paused.then(Instant::now);
        let (path, container) = (self.resolve)(track).ok_or(PlaybackError::FileMissing)?;
        if self.output.is_none() {
            self.outputs_opened += 1;
            self.output = Some((self.open_output)(
                self.sender.clone(),
                self.outputs_opened,
            )?);
        }
        let output = self
            .output
            .as_ref()
            .ok_or(PlaybackError::DeviceUnavailable)?;
        let gain = self.controller.snapshot().volume.gain();
        let (session, source) = Session::start(
            &path,
            container,
            start,
            output.sample_rate(),
            output.channels(),
            gain,
            paused,
        )?;
        output.play(source);
        self.session = Some(session);
        Ok(())
    }

    fn seek(&mut self, position: Duration) -> Result<(), PlaybackError> {
        let Some(current) = self.controller.snapshot().current else {
            return Ok(());
        };
        let paused = self.controller.snapshot().status == PlaybackStatus::Paused;
        self.load(current.track, position, paused)?;
        self.last_position = None;
        Ok(())
    }

    fn device_fault(&mut self, fault: DeviceFault) {
        if fault != DeviceFault::Unavailable {
            return;
        }
        self.output = None;
        if self.session.is_none() {
            // Nothing is playing (stopped, or released after a long pause): the output is
            // opened again when playback continues.
            return;
        }
        let snapshot = self.controller.snapshot();
        let (Some(current), Some(position)) = (snapshot.current, self.position()) else {
            return;
        };
        if snapshot.status == PlaybackStatus::Stopped {
            return;
        }
        let paused = snapshot.status == PlaybackStatus::Paused;
        // A device that fails again right after reopening would otherwise be reopened in a
        // tight loop; playback stops instead and the user can start it again.
        let failed_again = self
            .reopened_at
            .is_some_and(|at| at.elapsed() < REOPEN_INTERVAL);
        self.reopened_at = Some(Instant::now());
        let reopened = if failed_again {
            Err(PlaybackError::DeviceUnavailable)
        } else {
            self.load(current.track, position, paused)
        };
        if let Err(error) = reopened {
            self.session = None;
            let effects = self.controller.track_failed(error);
            self.apply(effects);
            self.emit_queue();
        }
    }

    fn resume_released(&mut self, position: Duration) -> Result<(), PlaybackError> {
        match self.controller.snapshot().current {
            Some(current) => self.load(current.track, position, false),
            None => Ok(()),
        }
    }

    fn release_output(&mut self) {
        self.output = None;
        self.paused_since = None;
    }

    /// Releases the session and the output after a long pause.
    fn release_if_idle(&mut self) {
        let idle = self
            .paused_since
            .is_some_and(|since| since.elapsed() >= IDLE_RELEASE);
        if !idle || self.controller.snapshot().status != PlaybackStatus::Paused {
            return;
        }
        if let Some(session) = self.session.take() {
            self.released = Some(Released {
                position: session.position(),
                duration: session.duration(),
            });
            self.release_output();
        }
    }

    fn poll_session(&mut self) {
        let Some(status) = self.session.as_ref().map(Session::status) else {
            return;
        };
        let effects = match status {
            SessionStatus::Running => return,
            SessionStatus::Ended => {
                self.session = None;
                self.controller.track_ended()
            }
            SessionStatus::Failed(error) => {
                self.session = None;
                self.controller.track_failed(error)
            }
        };
        self.apply(effects);
        self.emit_queue();
    }

    fn with_session(&self, action: impl FnOnce(&Session)) {
        if let Some(session) = &self.session {
            action(session);
        }
    }

    /// The playing position, or where a released track continues.
    fn position(&self) -> Option<Duration> {
        self.session
            .as_ref()
            .map(Session::position)
            .or(self.released.map(|released| released.position))
    }

    fn duration(&self) -> Option<Duration> {
        match &self.session {
            Some(session) => session.duration(),
            None => self.released.and_then(|released| released.duration),
        }
    }

    fn emit_state(&mut self) {
        let Snapshot {
            status,
            current,
            volume,
            repeat,
            shuffle,
            error,
        } = self.controller.snapshot();
        let state = PlayerState {
            status,
            current,
            duration: self.duration(),
            volume,
            repeat,
            shuffle,
            error,
        };
        if self.last_state.as_ref() != Some(&state) {
            self.last_state = Some(state.clone());
            (self.on_event)(Event::State(state));
        }
    }

    fn emit_queue(&mut self) {
        let queue = self.controller.queue();
        if queue.revision() != self.sent_revision {
            self.sent_revision = queue.revision();
            (self.on_event)(Event::Contents(queue.contents()));
        }
        let view = QueueView {
            cursor: queue.cursor(),
            current: queue.current(),
            upcoming: queue.upcoming().take(QUEUE_VIEW_LIMIT).collect(),
            upcoming_total: queue.upcoming_len(),
        };
        (self.on_event)(Event::Queue(view));
    }

    fn emit_position(&mut self) {
        let position = self.position().map(|position| (position, self.duration()));
        let playing = self.controller.snapshot().status == PlaybackStatus::Playing;
        if !worth_reporting(playing, self.last_position, position) {
            return;
        }
        let had_position = self.last_position.is_some();
        self.last_position = position;
        match position {
            Some((position, duration)) => {
                (self.on_event)(Event::Position { position, duration });
            }
            // Consumers keep the last position until told otherwise: when the track is
            // unloaded they get a zero position without a duration.
            None if had_position => (self.on_event)(Event::Position {
                position: Duration::ZERO,
                duration: None,
            }),
            None => {}
        }
    }
}

/// Whether `place` is to be reported after `last`: any change, but only a visible one while
/// the track moves on by itself.
fn worth_reporting(playing: bool, last: Option<Place>, place: Option<Place>) -> bool {
    match (last, place) {
        (Some((last, length)), Some((position, duration))) if playing && length == duration => {
            last.abs_diff(position) >= POSITION_STEP
        }
        _ => last != place,
    }
}

/// Small generator for shuffling, seeded from the randomly keyed standard hasher.
struct SplitMix64(u64);

impl SplitMix64 {
    fn from_os() -> Self {
        Self(RandomState::new().hash_one(0u8))
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    /// A value below `bound`; the modulo bias is negligible for queue lengths.
    fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        (self.next_u64() % bound as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::num::NonZero;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use super::*;
    use crate::control::RESTART_THRESHOLD;
    use crate::fixtures::write_wav;
    use crate::source::PlaybackSource;

    const TIMEOUT: Duration = Duration::from_secs(20);

    /// Pulls samples on its own thread, about five times faster than real time.
    struct FakeOutput;

    impl Output for FakeOutput {
        fn sample_rate(&self) -> NonZero<u32> {
            NonZero::new(48_000).unwrap()
        }

        fn channels(&self) -> NonZero<u16> {
            NonZero::new(2).unwrap()
        }

        fn play(&self, mut source: PlaybackSource) {
            thread::spawn(move || {
                loop {
                    for _ in 0..480 {
                        if source.next().is_none() {
                            return;
                        }
                    }
                    thread::sleep(Duration::from_millis(1));
                }
            });
        }
    }

    /// The engine's channel and the number of the most recently opened output.
    type FaultChannel = (Sender<Message>, u64);

    struct Harness {
        player: Player,
        events: Receiver<Event>,
        opened: Arc<AtomicUsize>,
        engine_sender: Arc<Mutex<Option<FaultChannel>>>,
        _dir: tempfile::TempDir,
    }

    impl Harness {
        /// `tracks` maps each track to the length of its tone in milliseconds; `None` means the
        /// file is missing.
        fn new(tracks: &[(TrackId, Option<u64>)], output_works: bool) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut files = HashMap::new();
            for (index, (track, millis)) in tracks.iter().enumerate() {
                let path = dir.path().join(format!("{index}.wav"));
                if let Some(millis) = millis {
                    write_wav(&path, 44_100, 2, 44_100 * millis / 1_000, 440.0);
                }
                files.insert(*track, path);
            }
            let resolve: ResolveTrack = Box::new(move |track| {
                files
                    .get(&track)
                    .map(|path| (path.clone(), AudioContainer::Wav))
            });
            let (event_sender, events) = mpsc::channel();
            let on_event: OnEvent = Box::new(move |event| {
                let _ = event_sender.send(event);
            });
            let opened = Arc::new(AtomicUsize::new(0));
            let engine_sender = Arc::new(Mutex::new(None));
            let (counter, slot) = (Arc::clone(&opened), Arc::clone(&engine_sender));
            let open_output: OpenOutput = Box::new(move |sender, output| {
                counter.fetch_add(1, Ordering::SeqCst);
                *slot.lock().unwrap() = Some((sender, output));
                if output_works {
                    Ok(Box::new(FakeOutput))
                } else {
                    Err(PlaybackError::DeviceUnavailable)
                }
            });
            let player = Player::with_output(resolve, on_event, open_output).unwrap();
            Self {
                player,
                events,
                opened,
                engine_sender,
                _dir: dir,
            }
        }

        fn play(&self, tracks: &[TrackId], start: usize) {
            assert!(self.player.send(Command::PlayTracks {
                tracks: tracks.to_vec(),
                start: Some(start),
            }));
        }

        /// Waits for a state matching `predicate`, returning every state seen up to it.
        fn wait_for_state(&self, predicate: impl Fn(&PlayerState) -> bool) -> Vec<PlayerState> {
            let deadline = Instant::now() + TIMEOUT;
            let mut seen = Vec::new();
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                match self.events.recv_timeout(left) {
                    Ok(Event::State(state)) => {
                        let matched = predicate(&state);
                        seen.push(state);
                        if matched {
                            return seen;
                        }
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            panic!("no matching state; seen: {seen:#?}");
        }

        /// Waits for an event matching `predicate`.
        fn wait_for(&self, what: &str, predicate: impl Fn(&Event) -> bool) -> Event {
            let deadline = Instant::now() + TIMEOUT;
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                match self.events.recv_timeout(left) {
                    Ok(event) if predicate(&event) => return event,
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            panic!("timed out waiting for {what}");
        }

        /// Reports a fault from the most recently opened output.
        fn fault(&self, fault: DeviceFault) {
            let (_, output) = self.engine_sender.lock().unwrap().clone().unwrap();
            self.fault_from(output, fault);
        }

        fn fault_from(&self, output: u64, fault: DeviceFault) {
            let (sender, _) = self.engine_sender.lock().unwrap().clone().unwrap();
            sender.send(Message::DeviceFault { fault, output }).unwrap();
        }
    }

    fn playing(track: TrackId) -> impl Fn(&PlayerState) -> bool {
        move |state| {
            state.status == PlaybackStatus::Playing
                && state.current.map(|entry| entry.track) == Some(track)
        }
    }

    #[test]
    fn queued_tracks_play_in_order_and_playback_stops_at_the_end() {
        let ids = [TrackId::generate(), TrackId::generate()];
        let harness = Harness::new(&[(ids[0], Some(300)), (ids[1], Some(300))], true);
        harness.play(&ids, 0);
        harness.wait_for_state(playing(ids[0]));
        harness.wait_for_state(playing(ids[1]));
        let states = harness.wait_for_state(|state| state.status == PlaybackStatus::Stopped);
        assert!(
            states.iter().all(|state| state.error.is_none()),
            "{states:#?}"
        );
    }

    #[test]
    fn a_missing_file_is_skipped_and_reported() {
        let ids = [TrackId::generate(), TrackId::generate()];
        let harness = Harness::new(&[(ids[0], None), (ids[1], Some(300))], true);
        harness.play(&ids, 0);
        let states = harness.wait_for_state(playing(ids[1]));
        assert_eq!(
            states.last().unwrap().error,
            Some(PlaybackError::FileMissing)
        );
    }

    #[test]
    fn an_output_that_cannot_be_opened_stops_playback_with_an_error() {
        let ids = [TrackId::generate(), TrackId::generate()];
        let harness = Harness::new(&[(ids[0], Some(300)), (ids[1], Some(300))], false);
        harness.play(&ids, 0);
        let states = harness.wait_for_state(|state| state.error.is_some());
        let last = states.last().unwrap();
        assert_eq!(last.error, Some(PlaybackError::DeviceUnavailable));
        assert_eq!(last.status, PlaybackStatus::Stopped);
        assert_eq!(last.current.map(|entry| entry.track), Some(ids[0]));
    }

    #[test]
    fn pausing_and_resuming_change_the_state() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(5_000))], true);
        harness.play(&[id], 0);
        harness.wait_for_state(playing(id));
        harness.player.send(Command::Pause);
        harness.wait_for_state(|state| state.status == PlaybackStatus::Paused);
        harness.player.send(Command::Toggle);
        harness.wait_for_state(playing(id));
    }

    #[test]
    fn a_lost_device_is_reopened_and_the_track_continues() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(5_000))], true);
        harness.play(&[id], 0);
        harness.wait_for_state(playing(id));
        harness.fault(DeviceFault::Other);
        harness.fault(DeviceFault::Unavailable);
        let deadline = Instant::now() + TIMEOUT;
        while harness.opened.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < deadline, "the output was not reopened");
            thread::sleep(Duration::from_millis(10));
        }
        let mut positions = Vec::new();
        while positions.len() < 3 {
            if let Event::Position { position, .. } = harness.wait_for("a position", |event| {
                matches!(event, Event::Position { .. })
            }) {
                positions.push(position);
            }
        }
        assert!(
            positions.windows(2).all(|pair| pair[1] >= pair[0]),
            "{positions:?}"
        );
        assert_eq!(harness.opened.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_device_that_fails_again_at_once_is_not_reopened_in_a_loop() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(5_000))], true);
        harness.play(&[id], 0);
        harness.wait_for_state(playing(id));
        harness.fault_from(1, DeviceFault::Unavailable);
        let deadline = Instant::now() + TIMEOUT;
        while harness.opened.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < deadline, "the output was not reopened");
            thread::sleep(Duration::from_millis(10));
        }
        // The reopened output fails at once, repeatedly.
        for _ in 0..50 {
            harness.fault_from(2, DeviceFault::Unavailable);
        }
        let states = harness.wait_for_state(|state| state.status == PlaybackStatus::Stopped);
        assert_eq!(
            states.last().unwrap().error,
            Some(PlaybackError::DeviceUnavailable)
        );
        thread::sleep(Duration::from_millis(200));
        assert_eq!(harness.opened.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn stopping_releases_the_output_until_the_next_track() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(5_000))], true);
        harness.play(&[id], 0);
        harness.wait_for_state(playing(id));
        harness.player.send(Command::Stop);
        harness.wait_for_state(|state| state.status == PlaybackStatus::Stopped);
        harness.play(&[id], 0);
        harness.wait_for_state(playing(id));
        assert_eq!(harness.opened.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_released_track_keeps_its_position_and_duration() {
        let ids = [TrackId::generate(), TrackId::generate()];
        let harness = Harness::new(&[(ids[0], Some(5_000)), (ids[1], Some(10_000))], true);
        harness.play(&ids, 1);
        harness.wait_for_state(playing(ids[1]));
        let past_threshold = RESTART_THRESHOLD + Duration::from_millis(200);
        harness.wait_for(
            "a position past the restart threshold",
            |event| matches!(event, Event::Position { position, .. } if *position > past_threshold),
        );
        harness.player.send(Command::Pause);
        harness.wait_for_state(|state| state.status == PlaybackStatus::Paused);
        thread::sleep(IDLE_RELEASE * 3);
        for event in harness.events.try_iter() {
            if let Event::State(state) = event {
                assert_eq!(state.duration, Some(Duration::from_secs(10)), "{state:?}");
            }
        }
        harness.player.send(Command::Previous);
        harness.wait_for("the paused track restarted", |event| {
            matches!(event, Event::Position { position, .. } if *position < Duration::from_secs(1))
        });
        thread::sleep(TICK * 2);
        for event in harness.events.try_iter() {
            let current = match event {
                Event::State(state) => state.current,
                Event::Queue(view) => view.current,
                Event::Position { .. } | Event::Contents(_) => continue,
            };
            assert_eq!(
                current.map(|entry| entry.track),
                Some(ids[1]),
                "went back a track"
            );
        }
    }

    fn is_position_reset(event: &Event) -> bool {
        matches!(event, Event::Position { position, duration: None } if position.is_zero())
    }

    #[test]
    fn stopping_resets_the_reported_position() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(5_000))], true);
        harness.play(&[id], 0);
        harness.wait_for("a position while playing", |event| {
            matches!(
                event,
                Event::Position {
                    duration: Some(_),
                    ..
                }
            )
        });
        harness.player.send(Command::Stop);
        harness.wait_for("the reset position after stop", is_position_reset);
    }

    #[test]
    fn the_end_of_the_queue_resets_the_reported_position() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(1_500))], true);
        harness.play(&[id], 0);
        harness.wait_for("a position while playing", |event| {
            matches!(
                event,
                Event::Position {
                    duration: Some(_),
                    ..
                }
            )
        });
        harness.wait_for(
            "the reset position at the end of the queue",
            is_position_reset,
        );
    }

    #[test]
    fn stopping_after_a_long_pause_leaves_no_duration_behind() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(5_000))], true);
        harness.play(&[id], 0);
        harness.wait_for_state(playing(id));
        harness.player.send(Command::Pause);
        harness.wait_for_state(|state| state.status == PlaybackStatus::Paused);
        thread::sleep(IDLE_RELEASE * 3);
        harness.player.send(Command::Stop);
        let states = harness.wait_for_state(|state| state.status == PlaybackStatus::Stopped);
        assert_eq!(states.last().unwrap().duration, None);
        harness.player.send(Command::Clear);
        let states = harness.wait_for_state(|state| state.current.is_none());
        assert_eq!(states.last().unwrap().duration, None);
    }

    #[test]
    fn a_kept_queue_comes_back_paused_and_opens_the_output_only_to_play() {
        let ids = [TrackId::generate(), TrackId::generate()];
        let harness = Harness::new(&[(ids[0], Some(10_000)), (ids[1], Some(10_000))], true);
        let kept = QueueContents {
            tracks: ids.to_vec(),
            order: vec![1, 0],
            shuffle: true,
        };
        let restore = Command::Restore {
            contents: kept.clone(),
            cursor: Some(1),
            repeat: RepeatMode::All,
            position: Duration::from_secs(4),
            duration: Some(Duration::from_secs(10)),
        };
        harness.player.send(restore.clone());
        harness.wait_for(
            "the kept queue",
            |event| matches!(event, Event::Contents(contents) if *contents == kept),
        );
        harness.wait_for("the kept position", |event| {
            matches!(event, Event::Position { position, duration: Some(_) }
                if *position == Duration::from_secs(4))
        });
        assert_eq!(harness.opened.load(Ordering::SeqCst), 0);

        // A second one does not replace what is queued.
        harness.player.send(Command::Remove(EntryId::from_raw(2)));
        harness.player.send(restore);
        harness.player.send(Command::Resume);
        let states = harness.wait_for_state(|state| state.status == PlaybackStatus::Playing);
        let state = states.last().unwrap();
        assert_eq!(state.current.map(|entry| entry.track), Some(ids[0]));
        assert_eq!(state.repeat, RepeatMode::All);
        assert!(state.shuffle);
        harness.wait_for("playback from the kept position", |event| {
            matches!(event, Event::Position { position, .. } if *position > Duration::from_secs(4))
        });
        assert_eq!(harness.opened.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_long_pause_releases_the_output_and_resumes_at_the_same_position() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(5_000))], true);
        harness.play(&[id], 0);
        harness.wait_for_state(playing(id));
        harness.wait_for("some progress", |event| {
            matches!(event, Event::Position { position, .. } if *position >= Duration::from_millis(500))
        });
        harness.player.send(Command::Pause);
        harness.wait_for_state(|state| state.status == PlaybackStatus::Paused);
        thread::sleep(IDLE_RELEASE * 3);
        while harness.events.try_recv().is_ok() {}
        harness.player.send(Command::Resume);
        harness.wait_for_state(playing(id));
        assert_eq!(harness.opened.load(Ordering::SeqCst), 2);
        let event = harness.wait_for("a position after resuming", |event| {
            matches!(event, Event::Position { .. })
        });
        let Event::Position { position, .. } = event else {
            unreachable!()
        };
        assert!(position >= Duration::from_millis(500), "{position:?}");
    }

    #[test]
    fn a_late_fault_from_a_replaced_output_is_ignored() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(5_000))], true);
        harness.play(&[id], 0);
        harness.wait_for_state(playing(id));
        harness.fault_from(1, DeviceFault::Unavailable);
        let deadline = Instant::now() + TIMEOUT;
        while harness.opened.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < deadline, "the output was not reopened");
            thread::sleep(Duration::from_millis(10));
        }
        harness.fault_from(1, DeviceFault::Unavailable);
        thread::sleep(TICK * 3);
        for event in harness.events.try_iter() {
            if let Event::State(state) = event {
                assert_eq!(state.status, PlaybackStatus::Playing, "{state:?}");
            }
        }
        assert_eq!(harness.opened.load(Ordering::SeqCst), 2);
    }

    /// Reports when the source it plays has ended, which happens after the fade-out.
    struct WatchedOutput {
        ended: Arc<std::sync::atomic::AtomicBool>,
    }

    impl Output for WatchedOutput {
        fn sample_rate(&self) -> NonZero<u32> {
            NonZero::new(48_000).unwrap()
        }

        fn channels(&self) -> NonZero<u16> {
            NonZero::new(2).unwrap()
        }

        fn play(&self, mut source: PlaybackSource) {
            let ended = Arc::clone(&self.ended);
            thread::spawn(move || {
                loop {
                    for _ in 0..480 {
                        if source.next().is_none() {
                            ended.store(true, Ordering::SeqCst);
                            return;
                        }
                    }
                    thread::sleep(Duration::from_millis(1));
                }
            });
        }
    }

    #[test]
    fn shutdown_lets_the_fade_out_play_before_the_output_closes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, 44_100, 2, 44_100 * 5, 440.0);
        let id = TrackId::generate();
        let resolve: ResolveTrack = Box::new(move |_| Some((path.clone(), AudioContainer::Wav)));
        let (event_sender, events) = mpsc::channel();
        let on_event: OnEvent = Box::new(move |event| {
            let _ = event_sender.send(event);
        });
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let watched = Arc::clone(&ended);
        let open_output: OpenOutput = Box::new(move |_, _| {
            Ok(Box::new(WatchedOutput {
                ended: Arc::clone(&watched),
            }))
        });
        let mut player = Player::with_output(resolve, on_event, open_output).unwrap();
        player.send(Command::PlayTracks {
            tracks: vec![id],
            start: Some(0),
        });
        let deadline = Instant::now() + TIMEOUT;
        loop {
            assert!(Instant::now() < deadline, "playback did not start");
            if matches!(events.recv_timeout(TIMEOUT), Ok(Event::State(state)) if state.status == PlaybackStatus::Playing)
            {
                break;
            }
        }
        thread::sleep(Duration::from_millis(100));
        assert!(!ended.load(Ordering::SeqCst), "the track is still playing");

        assert!(player.shutdown(TIMEOUT));
        assert!(
            ended.load(Ordering::SeqCst),
            "the output was closed before the fade-out reached it"
        );
        assert!(
            player.shutdown(Duration::ZERO),
            "a second shutdown has nothing to wait for"
        );
        assert!(
            !player.send(Command::Pause),
            "the engine no longer accepts commands"
        );
    }

    #[test]
    fn seeking_moves_the_position() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(5_000))], true);
        harness.play(&[id], 0);
        harness.wait_for_state(playing(id));
        harness.player.send(Command::Seek(Duration::from_secs(4)));
        let event = harness.wait_for("a position after the seek", |event| {
            matches!(event, Event::Position { position, .. } if *position >= Duration::from_secs(4))
        });
        let Event::Position { duration, .. } = event else {
            unreachable!()
        };
        assert_eq!(duration, Some(Duration::from_secs(5)));
    }

    #[test]
    fn a_playing_track_reports_every_second_tick_and_every_jump() {
        let of = |length, millis| {
            Some((
                Duration::from_millis(millis),
                Some(Duration::from_millis(length)),
            ))
        };
        let at = |millis| of(60_000, millis);
        // The output takes sound in blocks, so a tick moves the position by a little more or less.
        assert!(!worth_reporting(true, at(1_000), at(1_110)));
        assert!(worth_reporting(true, at(1_000), at(1_190)));
        assert!(worth_reporting(true, at(1_000), at(0)));
        // The next track, skipped to right after the start of this one.
        assert!(worth_reporting(true, at(100), of(30_000, 20)));
        assert!(worth_reporting(true, None, at(0)));
        assert!(worth_reporting(true, at(1_000), None));
        assert!(worth_reporting(false, at(1_000), at(1_001)));
        assert!(!worth_reporting(false, at(1_000), at(1_000)));
        assert!(!worth_reporting(false, None, None));
    }

    #[test]
    fn position_updates_keep_their_pace_during_a_burst_of_commands() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(5_000))], true);
        harness.play(&[id], 0);
        harness.wait_for_state(playing(id));
        while harness.events.try_recv().is_ok() {}
        let started = Instant::now();
        let mut level = 0.0f32;
        while started.elapsed() < Duration::from_secs(1) {
            level = if level > 0.5 { 0.2 } else { 0.6 };
            harness
                .player
                .send(Command::SetVolume(Volume::new(level).unwrap()));
            thread::sleep(Duration::from_millis(4));
        }
        let positions = harness
            .events
            .try_iter()
            .filter(|event| matches!(event, Event::Position { .. }))
            .count();
        assert!(
            positions <= 12,
            "{positions} position updates in one second"
        );
    }

    #[test]
    fn resuming_after_the_queue_ended_updates_the_queue() {
        let id = TrackId::generate();
        let harness = Harness::new(&[(id, Some(300))], true);
        harness.play(&[id], 0);
        harness.wait_for_state(playing(id));
        harness.wait_for_state(|state| {
            state.status == PlaybackStatus::Stopped && state.current.is_none()
        });
        // The queue update for the end of the queue is sent before that state.
        while harness.events.try_recv().is_ok() {}
        harness.player.send(Command::Resume);
        harness.wait_for("a queue update with the restarted entry", |event| {
            matches!(event, Event::Queue(view) if view.current.map(|entry| entry.track) == Some(id))
        });
    }

    #[test]
    fn queue_updates_follow_the_current_entry() {
        let ids = [
            TrackId::generate(),
            TrackId::generate(),
            TrackId::generate(),
        ];
        let tracks = [
            (ids[0], Some(5_000)),
            (ids[1], Some(5_000)),
            (ids[2], Some(5_000)),
        ];
        let harness = Harness::new(&tracks, true);
        harness.play(&ids, 1);
        harness.player.send(Command::Next);
        let event = harness.wait_for("the queue at the last entry", |event| {
            matches!(event, Event::Queue(view) if view.current.map(|entry| entry.track) == Some(ids[2]))
        });
        let Event::Queue(view) = event else {
            unreachable!()
        };
        assert!(view.upcoming.is_empty());
        assert_eq!(view.upcoming_total, 0);
    }

    /// Manual check on a real sound device: `cargo test -p spotless-audio -- --ignored`.
    #[test]
    #[ignore = "plays a quiet one-second tone on the default output device"]
    fn a_tone_plays_on_the_default_output_device() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, 44_100, 2, 44_100, 440.0);
        let track = TrackId::generate();
        let resolve: ResolveTrack = Box::new(move |_| Some((path.clone(), AudioContainer::Wav)));
        let (event_sender, events) = mpsc::channel();
        let on_event: OnEvent = Box::new(move |event| {
            let _ = event_sender.send(event);
        });
        let player = Player::start(resolve, on_event).unwrap();
        player.send(Command::SetVolume(Volume::new(0.25).unwrap()));
        player.send(Command::PlayTracks {
            tracks: vec![track],
            start: Some(0),
        });
        let deadline = Instant::now() + TIMEOUT;
        let mut played = false;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match events.recv_timeout(left) {
                Ok(Event::State(state)) => {
                    assert_eq!(state.error, None);
                    played |= state.status == PlaybackStatus::Playing;
                    if played && state.status == PlaybackStatus::Stopped {
                        return;
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        panic!("the tone did not play to its end");
    }

    #[test]
    fn the_shuffle_generator_stays_below_its_bound() {
        let mut random = SplitMix64(42);
        assert_eq!(random.below(0), 0);
        let values: Vec<usize> = (0..1_000).map(|_| random.below(7)).collect();
        assert!(values.iter().all(|value| *value < 7));
        assert!((0..7).all(|value| values.contains(&value)));
    }
}
