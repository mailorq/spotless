// SPDX-License-Identifier: GPL-3.0-or-later
use std::time::Duration;

use spotless_core::{DomainError, PlaybackStatus, RepeatMode, TrackId, Volume};

use crate::queue::{EntryId, Queue, QueueEntry};

/// Pressing "previous" later than this into a track restarts it instead of going back.
pub const RESTART_THRESHOLD: Duration = Duration::from_secs(3);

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

/// Playback logic without I/O: commands change the queue and status and return the effects
/// for the output side, which reports back when a track ends or fails.
#[derive(Debug, Default)]
pub struct Controller {
    queue: Queue,
    status: PlaybackStatus,
    volume: Volume,
    error: Option<PlaybackError>,
    /// Tracks that failed in a row; stops skipping once every entry has failed.
    failures_in_a_row: usize,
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

    /// Replaces the queue and starts playing the entry at `start`. With shuffle on, the chosen
    /// entry plays first and the rest follow in a new random order.
    pub fn play_tracks(
        &mut self,
        tracks: &[TrackId],
        start: usize,
        random_below: &mut dyn FnMut(usize) -> usize,
    ) -> Result<Vec<Effect>, DomainError> {
        self.queue.replace(tracks, start)?;
        if self.queue.is_shuffled() {
            self.queue.set_shuffle(true, random_below);
        }
        self.failures_in_a_row = 0;
        Ok(self.load_current(false))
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
        self.failures_in_a_row = 0;
        let paused = self.status == PlaybackStatus::Paused;
        self.queue.skip_forward();
        self.load_current(paused)
    }

    /// Restarts the track when it has played for a while, otherwise goes to the previous entry.
    pub fn skip_previous(&mut self, position: Duration) -> Vec<Effect> {
        if self.status != PlaybackStatus::Stopped && position > RESTART_THRESHOLD {
            return vec![Effect::Seek(Duration::ZERO)];
        }
        self.failures_in_a_row = 0;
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

    pub fn set_shuffle(&mut self, on: bool, random_below: &mut dyn FnMut(usize) -> usize) {
        self.queue.set_shuffle(on, random_below);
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
        self.failures_in_a_row = 0;
        self.queue.advance_after_end();
        self.load_current(false)
    }

    /// The output side could not play the current track. Unplayable tracks are skipped
    /// until every entry of the queue has failed in a row.
    pub fn track_failed(&mut self, error: PlaybackError) -> Vec<Effect> {
        self.error = Some(error);
        self.failures_in_a_row += 1;
        if error == PlaybackError::DeviceUnavailable || self.failures_in_a_row >= self.queue.len() {
            self.status = PlaybackStatus::Stopped;
            return vec![Effect::Unload];
        }
        let paused = self.status == PlaybackStatus::Paused;
        self.queue.skip_forward();
        let effects = self.load_current(paused);
        self.error = Some(error);
        effects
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

    fn playing(ids: &[TrackId], start: usize) -> Controller {
        let mut controller = Controller::default();
        controller.play_tracks(ids, start, &mut first).unwrap();
        controller
    }

    #[test]
    fn playing_tracks_loads_the_start_entry() {
        let ids = tracks(3);
        let mut controller = Controller::default();
        assert_eq!(
            controller.play_tracks(&ids, 1, &mut first).unwrap(),
            vec![load(ids[1], false)]
        );
        assert_eq!(controller.snapshot().status, PlaybackStatus::Playing);
        assert_eq!(
            controller.play_tracks(&[], 0, &mut first).unwrap(),
            vec![Effect::Unload]
        );
        assert_eq!(controller.snapshot().status, PlaybackStatus::Stopped);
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
        controller.play_tracks(&ids, 0, &mut first).unwrap();
        assert_eq!(
            controller.seek(Duration::from_secs(5)),
            vec![Effect::Seek(Duration::from_secs(5))]
        );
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
            controller.play_tracks(&ids, 7, &mut random).unwrap(),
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
