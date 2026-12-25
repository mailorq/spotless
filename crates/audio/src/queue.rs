// SPDX-License-Identifier: GPL-3.0-or-later
use spotless_core::{DomainError, RepeatMode, TrackId};

/// Upper bound on queued entries, so a runaway caller cannot exhaust memory.
pub const MAX_QUEUE_LEN: usize = 100_000;

/// Identifies one entry of the queue; the same track may be queued more than once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntryId(u64);

impl EntryId {
    /// The number that identifies the entry across the interface boundary. An unknown number
    /// matches no entry, so a stale or forged value is harmless.
    pub const fn get(self) -> u64 {
        self.0
    }

    pub const fn from_raw(value: u64) -> Self {
        Self(value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueueEntry {
    pub id: EntryId,
    pub track: TrackId,
}

/// The play queue: entries in the order the user arranged them, and a play order that equals
/// it unless shuffle is on.
#[derive(Debug, Default)]
pub struct Queue {
    entries: Vec<QueueEntry>,
    /// The same entries in play order, equal to `entries` while shuffle is off. Holding the
    /// entries rather than their ids keeps reading the upcoming entries linear.
    order: Vec<QueueEntry>,
    /// Index into `order` of the current entry.
    cursor: Option<usize>,
    shuffle: bool,
    repeat: RepeatMode,
    next_id: u64,
}

impl Queue {
    pub fn entries(&self) -> &[QueueEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn current(&self) -> Option<QueueEntry> {
        self.order.get(self.cursor?).copied()
    }

    /// Entries in the order they will be played, starting after the current one.
    pub fn upcoming(&self) -> impl Iterator<Item = QueueEntry> + '_ {
        self.order[self.upcoming_start()..].iter().copied()
    }

    pub fn upcoming_len(&self) -> usize {
        self.order.len() - self.upcoming_start()
    }

    fn upcoming_start(&self) -> usize {
        self.cursor
            .map_or(0, |cursor| cursor + 1)
            .min(self.order.len())
    }

    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }

    pub fn set_repeat(&mut self, repeat: RepeatMode) {
        self.repeat = repeat;
    }

    pub fn is_shuffled(&self) -> bool {
        self.shuffle
    }

    /// Replaces the queue and makes the entry at `start` current. Shuffle stays on if it was
    /// on; the new entries keep their order until `set_shuffle` reshuffles them.
    pub fn replace(&mut self, tracks: &[TrackId], start: usize) -> Result<(), DomainError> {
        check_len(tracks.len())?;
        if !tracks.is_empty() && start >= tracks.len() {
            return Err(DomainError::InvalidField {
                field: "start",
                reason: "is outside the queue",
            });
        }
        self.entries = tracks.iter().map(|track| self.new_entry(*track)).collect();
        self.order = self.entries.clone();
        self.cursor = (!tracks.is_empty()).then_some(start);
        Ok(())
    }

    /// Appends tracks to the end of the queue.
    pub fn enqueue(&mut self, tracks: &[TrackId]) -> Result<Vec<EntryId>, DomainError> {
        check_len(self.entries.len() + tracks.len())?;
        let added: Vec<QueueEntry> = tracks.iter().map(|track| self.new_entry(*track)).collect();
        self.entries.extend(&added);
        self.order.extend(&added);
        if self.cursor.is_none() && !added.is_empty() {
            self.cursor = Some(self.order.len() - added.len());
        }
        Ok(added.iter().map(|entry| entry.id).collect())
    }

    /// Inserts tracks right after the current entry, in the user order and in the play order.
    pub fn play_next(&mut self, tracks: &[TrackId]) -> Result<Vec<EntryId>, DomainError> {
        check_len(self.entries.len() + tracks.len())?;
        let Some(current) = self.current() else {
            return self.enqueue(tracks);
        };
        let added: Vec<QueueEntry> = tracks.iter().map(|track| self.new_entry(*track)).collect();
        let at = self
            .position(current.id)
            .map_or(self.entries.len(), |at| at + 1);
        self.entries.splice(at..at, added.iter().copied());
        let cursor = self.cursor.unwrap_or(0);
        self.order
            .splice(cursor + 1..cursor + 1, added.iter().copied());
        Ok(added.iter().map(|entry| entry.id).collect())
    }

    /// Removes an entry. Returns `true` when it was the current one; the entry that followed
    /// it in play order becomes current.
    pub fn remove(&mut self, id: EntryId) -> bool {
        let Some(at) = self.position(id) else {
            return false;
        };
        self.entries.remove(at);
        let Some(removed_at) = self.order.iter().position(|entry| entry.id == id) else {
            return false;
        };
        self.order.remove(removed_at);
        let Some(cursor) = self.cursor else {
            return false;
        };
        let was_current = removed_at == cursor;
        if removed_at < cursor {
            self.cursor = Some(cursor - 1);
        } else if was_current && cursor >= self.order.len() {
            self.cursor = None;
        }
        was_current
    }

    /// Moves an entry to `to` in the user order. The play order follows unless shuffle is on.
    pub fn move_entry(&mut self, id: EntryId, to: usize) -> Result<(), DomainError> {
        let Some(from) = self.position(id) else {
            return Err(DomainError::InvalidId);
        };
        if to >= self.entries.len() {
            return Err(DomainError::InvalidField {
                field: "position",
                reason: "is outside the queue",
            });
        }
        let entry = self.entries.remove(from);
        self.entries.insert(to, entry);
        if !self.shuffle {
            self.rebuild_order();
        }
        Ok(())
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.cursor = None;
    }

    /// Turns shuffle on or off. The current entry stays current; with shuffle on, the others
    /// are played in a random order chosen by `random_below`, which returns a value below its
    /// argument.
    pub fn set_shuffle(&mut self, on: bool, random_below: &mut dyn FnMut(usize) -> usize) {
        self.shuffle = on;
        if !on {
            self.rebuild_order();
            return;
        }
        let current = self.current();
        let mut rest: Vec<QueueEntry> = self
            .entries
            .iter()
            .copied()
            .filter(|entry| Some(entry.id) != current.map(|current| current.id))
            .collect();
        // Fisher-Yates.
        for index in (1..rest.len()).rev() {
            let other = random_below(index + 1).min(index);
            rest.swap(index, other);
        }
        self.order = current.into_iter().chain(rest).collect();
        self.cursor = current.map(|_| 0);
    }

    /// Moves to the entry that plays when the current one ends on its own.
    pub fn advance_after_end(&mut self) -> Option<QueueEntry> {
        match self.repeat {
            RepeatMode::One => self.current(),
            RepeatMode::All => self.step_forward(true),
            RepeatMode::Off => self.step_forward(false),
        }
    }

    /// Moves to the next entry on request. Repeating one track does not hold the user on it.
    pub fn skip_forward(&mut self) -> Option<QueueEntry> {
        self.step_forward(self.repeat != RepeatMode::Off)
    }

    /// Moves to the previous entry. At the first entry it wraps when the whole queue repeats,
    /// otherwise it stays there.
    pub fn skip_back(&mut self) -> Option<QueueEntry> {
        let cursor = self.cursor?;
        let previous = if cursor > 0 {
            cursor - 1
        } else if self.repeat == RepeatMode::All {
            self.order.len() - 1
        } else {
            0
        };
        self.cursor = Some(previous);
        self.current()
    }

    /// Makes an entry current. An entry that is no longer in the queue changes nothing.
    pub(crate) fn go_to(&mut self, id: EntryId) {
        if let Some(index) = self.order.iter().position(|entry| entry.id == id) {
            self.cursor = Some(index);
        }
    }

    fn step_forward(&mut self, wrap: bool) -> Option<QueueEntry> {
        let next = self.cursor.map_or(0, |cursor| cursor + 1);
        if next < self.order.len() {
            self.cursor = Some(next);
        } else if wrap && !self.order.is_empty() {
            self.cursor = Some(0);
        } else {
            self.cursor = None;
        }
        self.current()
    }

    fn rebuild_order(&mut self) {
        let current = self.current().map(|entry| entry.id);
        self.order = self.entries.clone();
        self.cursor = current.and_then(|id| self.order.iter().position(|entry| entry.id == id));
    }

    fn new_entry(&mut self, track: TrackId) -> QueueEntry {
        self.next_id += 1;
        QueueEntry {
            id: EntryId(self.next_id),
            track,
        }
    }

    fn position(&self, id: EntryId) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }
}

fn check_len(len: usize) -> Result<(), DomainError> {
    if len > MAX_QUEUE_LEN {
        return Err(DomainError::InvalidField {
            field: "queue",
            reason: "is too long",
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracks(count: usize) -> Vec<TrackId> {
        (0..count).map(|_| TrackId::generate()).collect()
    }

    fn played(queue: &Queue) -> Vec<TrackId> {
        queue
            .current()
            .into_iter()
            .chain(queue.upcoming())
            .map(|entry| entry.track)
            .collect()
    }

    #[test]
    fn replace_starts_at_the_requested_entry_and_rejects_bad_starts() {
        let ids = tracks(3);
        let mut queue = Queue::default();
        queue.replace(&ids, 1).unwrap();
        assert_eq!(queue.current().map(|entry| entry.track), Some(ids[1]));
        assert!(queue.replace(&ids, 3).is_err());
        queue.replace(&[], 0).unwrap();
        assert_eq!(queue.current(), None);
    }

    #[test]
    fn the_same_track_can_be_queued_twice_with_distinct_entries() {
        let id = TrackId::generate();
        let mut queue = Queue::default();
        queue.replace(&[id, id], 0).unwrap();
        let (first, second) = (queue.entries()[0].id, queue.entries()[1].id);
        assert_ne!(first, second);
        assert!(!queue.remove(second));
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn advancing_follows_the_repeat_mode() {
        let ids = tracks(2);
        let mut queue = Queue::default();
        queue.replace(&ids, 1).unwrap();
        assert_eq!(
            queue.advance_after_end(),
            None,
            "off stops after the last entry"
        );

        queue.replace(&ids, 1).unwrap();
        queue.set_repeat(RepeatMode::All);
        assert_eq!(queue.advance_after_end().map(|e| e.track), Some(ids[0]));

        queue.set_repeat(RepeatMode::One);
        assert_eq!(queue.advance_after_end().map(|e| e.track), Some(ids[0]));
        assert_eq!(
            queue.skip_forward().map(|e| e.track),
            Some(ids[1]),
            "skipping leaves a repeated track"
        );
    }

    #[test]
    fn skipping_back_stays_at_the_first_entry_unless_the_queue_repeats() {
        let ids = tracks(3);
        let mut queue = Queue::default();
        queue.replace(&ids, 0).unwrap();
        assert_eq!(queue.skip_back().map(|e| e.track), Some(ids[0]));
        queue.set_repeat(RepeatMode::All);
        assert_eq!(queue.skip_back().map(|e| e.track), Some(ids[2]));
    }

    #[test]
    fn play_next_inserts_after_the_current_entry() {
        let ids = tracks(3);
        let extra = tracks(2);
        let mut queue = Queue::default();
        queue.replace(&ids, 0).unwrap();
        queue.play_next(&extra).unwrap();
        assert_eq!(
            played(&queue),
            vec![ids[0], extra[0], extra[1], ids[1], ids[2]]
        );
    }

    #[test]
    fn removing_the_current_entry_makes_the_next_one_current() {
        let ids = tracks(3);
        let mut queue = Queue::default();
        queue.replace(&ids, 1).unwrap();
        let current = queue.current().unwrap().id;
        assert!(queue.remove(current));
        assert_eq!(queue.current().map(|e| e.track), Some(ids[2]));
        let last = queue.current().unwrap().id;
        assert!(queue.remove(last));
        assert_eq!(queue.current(), None);
    }

    #[test]
    fn removing_an_earlier_entry_keeps_the_current_one() {
        let ids = tracks(3);
        let mut queue = Queue::default();
        queue.replace(&ids, 2).unwrap();
        let first = queue.entries()[0].id;
        assert!(!queue.remove(first));
        assert_eq!(queue.current().map(|e| e.track), Some(ids[2]));
    }

    #[test]
    fn moving_an_entry_reorders_playback_while_not_shuffled() {
        let ids = tracks(3);
        let mut queue = Queue::default();
        queue.replace(&ids, 0).unwrap();
        let last = queue.entries()[2].id;
        queue.move_entry(last, 1).unwrap();
        assert_eq!(played(&queue), vec![ids[0], ids[2], ids[1]]);
        assert!(queue.move_entry(last, 3).is_err());
    }

    #[test]
    fn shuffle_keeps_the_current_entry_and_plays_every_other_entry_once() {
        let ids = tracks(20);
        let mut queue = Queue::default();
        queue.replace(&ids, 5).unwrap();
        let mut state = 7usize;
        let mut random = |below: usize| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) % below
        };
        queue.set_shuffle(true, &mut random);
        let order = played(&queue);
        assert_eq!(order[0], ids[5]);
        let mut sorted = order.clone();
        sorted.sort();
        let mut expected = ids.clone();
        expected.sort();
        assert_eq!(sorted, expected);
        assert_ne!(
            order,
            ids[5..]
                .iter()
                .chain(&ids[..5])
                .copied()
                .collect::<Vec<_>>()
        );

        queue.set_shuffle(false, &mut random);
        assert_eq!(queue.current().map(|e| e.track), Some(ids[5]));
        assert_eq!(played(&queue), ids[5..].to_vec());
    }

    #[test]
    fn reading_the_upcoming_entries_of_a_full_queue_is_fast() {
        let mut queue = Queue::default();
        queue
            .replace(&vec![TrackId::generate(); MAX_QUEUE_LEN], 0)
            .unwrap();
        let started = std::time::Instant::now();
        for _ in 0..20 {
            assert_eq!(queue.upcoming().take(1_000).count(), 1_000);
            assert_eq!(queue.upcoming_len(), queue.upcoming().count());
            queue.skip_forward();
        }
        // Reading a full queue is linear, so even a debug build stays far below the limit.
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(queue.upcoming_len(), MAX_QUEUE_LEN - 21);
    }

    #[test]
    fn the_queue_length_is_bounded() {
        let mut queue = Queue::default();
        let one = TrackId::generate();
        let many = vec![one; MAX_QUEUE_LEN + 1];
        assert!(queue.replace(&many, 0).is_err());
        assert!(queue.enqueue(&many).is_err());
        assert!(queue.is_empty());
    }
}
