// SPDX-License-Identifier: GPL-3.0-or-later
use std::time::Duration;

use spotless_core::{DomainError, PlaybackStatus, RepeatMode, TrackId, Volume};

use crate::queue::{EntryId, Queue, QueueContents, QueueEntry};

/// Pressing "previous" later than this into a track restarts it instead of going back.
pub const RESTART_THRESHOLD: Duration = Duration::from_secs(3);

/// So many unplayable tracks in a row mean that the files are gone as a whole, as with a
/// disconnected drive, and not that some of them are damaged.
const MAX_FAILURES_IN_A_ROW: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackError {
    FileMissing,
    UnsupportedFormat,
    DecodeFailed,
    DeviceUnavailable,
}

/// What the output side has to do after a command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    /// Opens the track at `start`; `paused` keeps it silent until resumed.
    Load {
        track: TrackId,
        start: Duration,
        paused: bool,
    },
    Pause,
    Resume,
    Seek(Duration),
    SetVolume(Volume),
    /// Stops output and releases the track.
    Unload,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub status: PlaybackStatus,
    pub current: Option<QueueEntry>,
    pub volume: Volume,
    pub repeat: RepeatMode,
    pub shuffle: bool,
    pub error: Option<PlaybackError>,
}

/// Tracks that failed one after another.
#[derive(Clone, Copy, Debug)]
struct FailedRun {
    first: EntryId,
    length: usize,
}

/// Playback logic without I/O: commands change the queue and status and return the effects
/// for the output side, which reports back when a track ends or fails.
#[derive(Debug, Default)]
pub struct Controller {
    queue: Queue,
    status: PlaybackStatus,
    volume: Volume,
    error: Option<PlaybackError>,
    failed_run: Option<FailedRun>,
}

impl Controller {
    pub fn queue(&self) -> &Queue {
        &self.queue
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            status: self.status,
            current: self.queue.current(),
            volume: self.volume,
            repeat: self.queue.repeat(),
            shuffle: self.queue.is_shuffled(),
            error: self.error,
        }
    }

    /// Replaces the queue and starts playing the entry at `start`. With shuffle on, that entry
    /// plays first and the rest follow in a new random order. Without a chosen entry the list
    /// starts at its first track, or at a random one with shuffle on.
    pub fn play_tracks(
        &mut self,
        tracks: &[TrackId],
        start: Option<usize>,
        random_below: &mut dyn FnMut(usize) -> usize,
    ) -> Result<Vec<Effect>, DomainError> {
        let start = start.unwrap_or_else(|| match tracks.len() {
            length if length > 1 && self.queue.is_shuffled() => {
                random_below(length).min(length - 1)
            }
            _ => 0,
        });
        self.queue.replace(tracks, start)?;
        if self.queue.is_shuffled() {
            self.queue.set_shuffle(true, random_below);
        }
        self.failed_run = None;
        Ok(self.load_current(false))
    }

    /// Puts back a queue kept from an earlier run, paused at its current entry. Nothing is
    /// loaded: the output side holds the position until playback is asked for.
    pub fn restore(
        &mut self,
        contents: &QueueContents,
        cursor: Option<usize>,
        repeat: RepeatMode,
    ) -> Result<(), DomainError> {
        self.queue.restore(contents, cursor)?;
        self.queue.set_repeat(repeat);
        self.error = None;
        self.failed_run = None;
        self.status = if self.queue.current().is_some() {
            PlaybackStatus::Paused
        } else {
            PlaybackStatus::Stopped
        };
        Ok(())
    }

    pub fn pause(&mut self) -> Vec<Effect> {
        if self.status != PlaybackStatus::Playing {
            return Vec::new();
        }
        self.status = PlaybackStatus::Paused;
        vec![Effect::Pause]
    }

    /// Resumes a paused track, or starts the current entry again after playback stopped.
    pub fn resume(&mut self) -> Vec<Effect> {
        match self.status {
            PlaybackStatus::Playing => Vec::new(),
            PlaybackStatus::Paused => {
                self.status = PlaybackStatus::Playing;
                vec![Effect::Resume]
            }
            PlaybackStatus::Stopped => {
                self.failed_run = None;
                if self.queue.current().is_none() {
                    self.queue.skip_forward();
                }
                self.load_current(false)
            }
        }
    }

    pub fn toggle(&mut self) -> Vec<Effect> {
        if self.status == PlaybackStatus::Playing {
            self.pause()
        } else {
            self.resume()
        }
    }

    pub fn stop(&mut self) -> Vec<Effect> {
        if self.status == PlaybackStatus::Stopped {
            return Vec::new();
        }
        self.status = PlaybackStatus::Stopped;
        vec![Effect::Unload]
    }

    /// Skips to the next entry. A paused player stays paused, so skipping never starts sound
    /// the user did not ask for.
    pub fn skip_next(&mut self) -> Vec<Effect> {
        self.failed_run = None;
        let paused = self.status == PlaybackStatus::Paused;
        self.queue.skip_forward();
        self.load_current(paused)
    }

    /// Restarts the track when it has played for a while, otherwise goes to the previous entry.
    pub fn skip_previous(&mut self, position: Duration) -> Vec<Effect> {
        if self.status != PlaybackStatus::Stopped && position > RESTART_THRESHOLD {
            return vec![Effect::Seek(Duration::ZERO)];
        }
        self.failed_run = None;
        let paused = self.status == PlaybackStatus::Paused;
        self.queue.skip_back();
        self.load_current(paused)
    }

    pub fn seek(&mut self, position: Duration) -> Vec<Effect> {
        if self.status == PlaybackStatus::Stopped {
            return Vec::new();
        }
        vec![Effect::Seek(position)]
    }

    pub fn set_volume(&mut self, volume: Volume) -> Vec<Effect> {
        self.volume = volume;
        vec![Effect::SetVolume(volume)]
    }

    pub fn set_repeat(&mut self, repeat: RepeatMode) {
        self.queue.set_repeat(repeat);
    }

    /// Asking for what is set already keeps the order.
    pub fn set_shuffle(&mut self, on: bool, random_below: &mut dyn FnMut(usize) -> usize) {
        if on != self.queue.is_shuffled() {
            self.queue.set_shuffle(on, random_below);
        }
    }

    pub fn enqueue(&mut self, tracks: &[TrackId]) -> Result<Vec<EntryId>, DomainError> {
        self.queue.enqueue(tracks)
    }

    pub fn play_next(&mut self, tracks: &[TrackId]) -> Result<Vec<EntryId>, DomainError> {
        self.queue.play_next(tracks)
    }

    pub fn move_entry(&mut self, id: EntryId, to: usize) -> Result<(), DomainError> {
        self.queue.move_entry(id, to)
    }

    /// Removes an entry; removing the playing one moves on to the entry that followed it.
    pub fn remove(&mut self, id: EntryId) -> Vec<Effect> {
        if !self.queue.remove(id) || self.status == PlaybackStatus::Stopped {
            return Vec::new();
        }
        let paused = self.status == PlaybackStatus::Paused;
        self.load_current(paused)
    }

    pub fn clear(&mut self) -> Vec<Effect> {
        self.queue.clear();
        self.stop()
    }

    /// The output side finished the current track.
    pub fn track_ended(&mut self) -> Vec<Effect> {
        self.failed_run = None;
        self.queue.advance_after_end();
        self.load_current(false)
    }

    /// The output side could not play the current track. Unplayable tracks are skipped; when
    /// that leads nowhere, playback stops at the first of them, so the place in the queue is
    /// kept for when the files are back.
    pub fn track_failed(&mut self, error: PlaybackError) -> Vec<Effect> {
        let effects = self.skip_failed(error);
        self.error = Some(error);
        effects
    }

    fn skip_failed(&mut self, error: PlaybackError) -> Vec<Effect> {
        let Some(current) = self.queue.current() else {
            return self.stop();
        };
        if error == PlaybackError::DeviceUnavailable {
            return self.stop();
        }
        let run = self.failed_run.get_or_insert(FailedRun {
            first: current.id,
            length: 0,
        });
        run.length += 1;
        let first = run.first;
        if run.length < self.queue.len().min(MAX_FAILURES_IN_A_ROW)
            && self.queue.skip_forward().is_some()
        {
            return self.load_current(self.status == PlaybackStatus::Paused);
        }
        self.queue.go_to(first);
        self.stop()
    }

    fn load_current(&mut self, paused: bool) -> Vec<Effect> {
        self.error = None;
        match self.queue.current() {
            Some(entry) => {
                self.status = if paused {
                    PlaybackStatus::Paused
                } else {
                    PlaybackStatus::Playing
                };
                vec![Effect::Load {
                    track: entry.track,
                    start: Duration::ZERO,
                    paused,
                }]
            }
            None => self.stop(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracks(count: usize) -> Vec<TrackId> {
        (0..count).map(|_| TrackId::generate()).collect()
    }

    /// A `random_below` that always picks the first candidate.
    fn first(_: usize) -> usize {
        0
    }

    fn load(track: TrackId, paused: bool) -> Effect {
        Effect::Load {
            track,
            start: Duration::ZERO,
            paused,
        }
    }

    fn current(controller: &Controller) -> Option<TrackId> {
        controller.snapshot().current.map(|entry| entry.track)
    }

    fn playing(ids: &[TrackId], start: usize) -> Controller {
        let mut controller = Controller::default();
        controller
            .play_tracks(ids, Some(start), &mut first)
            .unwrap();
        controller
    }

    #[test]
    fn playing_tracks_loads_the_start_entry() {
        let ids = tracks(3);
        let mut controller = Controller::default();
        assert_eq!(
            controller.play_tracks(&ids, Some(1), &mut first).unwrap(),
            vec![load(ids[1], false)]
        );
        assert_eq!(controller.snapshot().status, PlaybackStatus::Playing);
        assert_eq!(
            controller.play_tracks(&[], Some(0), &mut first).unwrap(),
            vec![Effect::Unload]
        );
        assert_eq!(controller.snapshot().status, PlaybackStatus::Stopped);
    }

    #[test]
    fn a_whole_list_starts_anywhere_with_shuffle_on_and_at_the_top_without() {
        let ids = tracks(5);
        let mut last = |below: usize| below - 1;
        let mut controller = Controller::default();
        assert_eq!(
            controller.play_tracks(&ids, None, &mut last).unwrap(),
            vec![load(ids[0], false)]
        );
        controller.set_shuffle(true, &mut first);
        assert_eq!(
            controller.play_tracks(&ids, None, &mut last).unwrap(),
            vec![load(ids[4], false)]
        );
        assert_eq!(controller.queue().upcoming_len(), 4);
        assert_eq!(
            controller.play_tracks(&[], None, &mut last).unwrap(),
            vec![Effect::Unload]
        );
    }

    #[test]
    fn pause_and_resume_only_act_in_the_matching_state() {
        let ids = tracks(1);
        let mut controller = playing(&ids, 0);
        assert_eq!(controller.resume(), Vec::new());
        assert_eq!(controller.pause(), vec![Effect::Pause]);
        assert_eq!(controller.pause(), Vec::new());
        assert_eq!(controller.toggle(), vec![Effect::Resume]);
        assert_eq!(controller.toggle(), vec![Effect::Pause]);
    }

    #[test]
    fn resuming_after_the_queue_ended_starts_it_again() {
        let ids = tracks(2);
        let mut controller = playing(&ids, 1);
        assert_eq!(controller.track_ended(), vec![Effect::Unload]);
        assert_eq!(controller.resume(), vec![load(ids[0], false)]);
    }

    #[test]
    fn skipping_keeps_a_paused_player_paused() {
        let ids = tracks(3);
        let mut controller = playing(&ids, 0);
        controller.pause();
        assert_eq!(controller.skip_next(), vec![load(ids[1], true)]);
        assert_eq!(controller.snapshot().status, PlaybackStatus::Paused);
        controller.resume();
        assert_eq!(controller.skip_next(), vec![load(ids[2], false)]);
    }

    #[test]
    fn previous_restarts_a_track_that_played_for_a_while() {
        let ids = tracks(2);
        let mut controller = playing(&ids, 1);
        assert_eq!(
            controller.skip_previous(Duration::from_secs(10)),
            vec![Effect::Seek(Duration::ZERO)]
        );
        assert_eq!(
            controller.skip_previous(Duration::from_secs(1)),
            vec![load(ids[0], false)]
        );
    }

    #[test]
    fn a_finished_queue_stops_unless_it_repeats() {
        let ids = tracks(2);
        let mut controller = playing(&ids, 0);
        assert_eq!(controller.track_ended(), vec![load(ids[1], false)]);
        assert_eq!(controller.track_ended(), vec![Effect::Unload]);

        let mut controller = playing(&ids, 1);
        controller.set_repeat(RepeatMode::All);
        assert_eq!(controller.track_ended(), vec![load(ids[0], false)]);
        controller.set_repeat(RepeatMode::One);
        assert_eq!(controller.track_ended(), vec![load(ids[0], false)]);
    }

    #[test]
    fn unplayable_tracks_are_skipped_until_every_entry_failed() {
        let ids = tracks(3);
        let mut controller = playing(&ids, 0);
        controller.set_repeat(RepeatMode::All);
        assert_eq!(
            controller.track_failed(PlaybackError::DecodeFailed),
            vec![load(ids[1], false)]
        );
        assert_eq!(
            controller.snapshot().error,
            Some(PlaybackError::DecodeFailed)
        );
        assert_eq!(
            controller.track_failed(PlaybackError::FileMissing),
            vec![load(ids[2], false)]
        );
        assert_eq!(
            controller.track_failed(PlaybackError::DecodeFailed),
            vec![Effect::Unload],
            "repeating the queue must not loop over broken tracks forever"
        );
        assert_eq!(controller.snapshot().status, PlaybackStatus::Stopped);
        assert_eq!(current(&controller), Some(ids[0]));
    }

    /// Fails tracks until playback stops and returns how many it took.
    fn fail_until_stopped(controller: &mut Controller) -> usize {
        let mut failed = 0;
        while controller.snapshot().status != PlaybackStatus::Stopped {
            controller.track_failed(PlaybackError::FileMissing);
            failed += 1;
        }
        failed
    }

    #[test]
    fn files_that_are_gone_as_a_whole_stop_playback_where_the_run_began() {
        let ids = tracks(MAX_FAILURES_IN_A_ROW * 3);
        let mut controller = playing(&ids, 4);
        controller.track_ended();
        assert_eq!(fail_until_stopped(&mut controller), MAX_FAILURES_IN_A_ROW);
        assert_eq!(current(&controller), Some(ids[5]));
        assert_eq!(
            controller.snapshot().error,
            Some(PlaybackError::FileMissing)
        );
    }

    #[test]
    fn a_track_that_plays_ends_a_run_of_failures() {
        let ids = tracks(MAX_FAILURES_IN_A_ROW * 3);
        let mut controller = playing(&ids, 0);
        let before = MAX_FAILURES_IN_A_ROW - 1;
        for _ in 0..before {
            controller.track_failed(PlaybackError::FileMissing);
        }
        controller.track_ended();
        assert_eq!(fail_until_stopped(&mut controller), MAX_FAILURES_IN_A_ROW);
        assert_eq!(current(&controller), Some(ids[before + 1]));
    }

    #[test]
    fn a_queue_whose_last_tracks_fail_stops_at_the_first_of_them() {
        let ids = tracks(4);
        let mut controller = playing(&ids, 0);
        controller.track_ended();
        assert_eq!(fail_until_stopped(&mut controller), 3);
        assert_eq!(current(&controller), Some(ids[1]));
        assert_eq!(
            controller.snapshot().error,
            Some(PlaybackError::FileMissing)
        );
    }

    #[test]
    fn playing_again_after_a_run_of_failures_skips_as_before() {
        let ids = tracks(3);
        let mut controller = playing(&ids, 0);
        fail_until_stopped(&mut controller);
        assert_eq!(controller.resume(), vec![load(ids[0], false)]);
        assert_eq!(
            controller.track_failed(PlaybackError::FileMissing),
            vec![load(ids[1], false)]
        );
    }

    #[test]
    fn a_run_whose_first_track_was_removed_stops_where_it_is() {
        let ids = tracks(MAX_FAILURES_IN_A_ROW + 10);
        let mut controller = playing(&ids, 0);
        let first = controller.snapshot().current.unwrap().id;
        controller.track_failed(PlaybackError::DecodeFailed);
        controller.remove(first);
        fail_until_stopped(&mut controller);
        assert_eq!(current(&controller), Some(ids[MAX_FAILURES_IN_A_ROW - 1]));
    }

    #[test]
    fn a_missing_output_device_stops_instead_of_skipping() {
        let ids = tracks(3);
        let mut controller = playing(&ids, 0);
        assert_eq!(
            controller.track_failed(PlaybackError::DeviceUnavailable),
            vec![Effect::Unload]
        );
        assert_eq!(controller.snapshot().current.map(|e| e.track), Some(ids[0]));
    }

    #[test]
    fn removing_the_playing_entry_moves_on() {
        let ids = tracks(3);
        let mut controller = playing(&ids, 0);
        let current = controller.snapshot().current.unwrap().id;
        assert_eq!(controller.remove(current), vec![load(ids[1], false)]);
        let other = controller.queue().entries()[1].id;
        assert_eq!(controller.remove(other), Vec::new());
    }

    #[test]
    fn seeking_needs_a_loaded_track() {
        let ids = tracks(1);
        let mut controller = Controller::default();
        assert_eq!(controller.seek(Duration::from_secs(5)), Vec::new());
        controller.play_tracks(&ids, Some(0), &mut first).unwrap();
        assert_eq!(
            controller.seek(Duration::from_secs(5)),
            vec![Effect::Seek(Duration::from_secs(5))]
        );
    }

    #[test]
    fn asking_for_the_shuffle_that_is_on_keeps_the_order() {
        let ids = tracks(9);
        let mut controller = playing(&ids, 0);
        let mut last = |below: usize| below - 1;
        controller.set_shuffle(true, &mut first);
        let order: Vec<_> = controller.queue().upcoming().collect();
        controller.set_shuffle(true, &mut last);
        assert_eq!(controller.queue().upcoming().collect::<Vec<_>>(), order);
        controller.set_shuffle(false, &mut last);
        controller.set_shuffle(true, &mut last);
        assert_ne!(controller.queue().upcoming().collect::<Vec<_>>(), order);
    }

    #[test]
    fn playing_new_tracks_keeps_shuffle_on_and_starts_with_the_chosen_track() {
        let ids = tracks(30);
        let mut controller = playing(&ids[..2], 0);
        controller.set_shuffle(true, &mut first);
        let mut state = 11usize;
        let mut random = |below: usize| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 33) % below
        };
        assert_eq!(
            controller.play_tracks(&ids, Some(7), &mut random).unwrap(),
            vec![load(ids[7], false)]
        );
        assert!(controller.snapshot().shuffle);
        let upcoming: Vec<TrackId> = controller.queue().upcoming().map(|e| e.track).collect();
        assert_eq!(upcoming.len(), 29);
        assert!(!upcoming.contains(&ids[7]));
        let in_order: Vec<TrackId> = ids.iter().copied().filter(|id| *id != ids[7]).collect();
        assert_ne!(upcoming, in_order, "the rest is reshuffled");
    }

    #[test]
    fn volume_changes_are_forwarded_and_remembered() {
        let mut controller = Controller::default();
        let volume = Volume::new(0.2).unwrap();
        assert_eq!(
            controller.set_volume(volume),
            vec![Effect::SetVolume(volume)]
        );
        assert_eq!(controller.snapshot().volume, volume);
    }
}
