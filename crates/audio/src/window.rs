// SPDX-License-Identifier: GPL-3.0-or-later
use spotless_core::TrackId;

use crate::queue::MAX_QUEUE_LEN;

/// The place of `track` nearest to `position`: the list may have changed since the caller saw
/// the track there, and may hold it more than once.
pub fn nearest_position(tracks: &[TrackId], track: TrackId, position: usize) -> Option<usize> {
    tracks
        .iter()
        .enumerate()
        .filter(|(_, candidate)| **candidate == track)
        .map(|(index, _)| index)
        .min_by_key(|index| index.abs_diff(position))
}

/// The part of a list that fits into the queue, and the index of the track at `start` in it.
/// It begins there, or earlier when fewer tracks follow than fit.
pub fn queue_window(tracks: &[TrackId], start: usize) -> (&[TrackId], usize) {
    let first = start.min(tracks.len().saturating_sub(MAX_QUEUE_LEN));
    let end = tracks.len().min(first + MAX_QUEUE_LEN);
    (&tracks[first..end], start - first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_is_found_nearest_to_where_it_was() {
        let [a, b] = [TrackId::generate(), TrackId::generate()];
        let list = [a, b, b, a, b];
        assert_eq!(nearest_position(&list, a, 0), Some(0));
        assert_eq!(nearest_position(&list, a, 2), Some(3));
        assert_eq!(nearest_position(&list, b, 90), Some(4));
        assert_eq!(nearest_position(&list, TrackId::generate(), 0), None);
        assert_eq!(nearest_position(&[], a, 0), None);
    }

    #[test]
    fn a_list_longer_than_the_queue_is_cut_around_the_start() {
        let short: Vec<TrackId> = (0..3).map(|_| TrackId::generate()).collect();
        assert_eq!(queue_window(&short, 2), (&short[..], 2));
        assert_eq!(queue_window(&[], 0), (&[][..], 0));

        let long: Vec<TrackId> = (0..MAX_QUEUE_LEN + 10)
            .map(|_| TrackId::generate())
            .collect();
        let (window, start) = queue_window(&long, 4);
        assert_eq!((window.len(), start), (MAX_QUEUE_LEN, 0));
        assert_eq!(window[start], long[4]);
        let (window, start) = queue_window(&long, MAX_QUEUE_LEN);
        assert_eq!((window.len(), start), (MAX_QUEUE_LEN, MAX_QUEUE_LEN - 10));
        assert_eq!(window[start], long[MAX_QUEUE_LEN]);
        assert_eq!(window.last(), long.last());
    }
}
