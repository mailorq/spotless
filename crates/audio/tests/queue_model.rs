// SPDX-License-Identifier: GPL-3.0-or-later
//! Random edit sequences keep the queue invariants: every entry is played exactly once per pass,
//! the current entry survives reordering, and the user order matches a plain vector model.
use proptest::prelude::*;
use spotless_audio::Queue;
use spotless_core::{RepeatMode, TrackId};

#[derive(Clone, Debug)]
enum Op {
    Enqueue(usize),
    PlayNext(usize),
    Remove(usize),
    Move(usize, usize),
    Shuffle(bool, u64),
    Skip,
    Back,
    End,
    Repeat(u8),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (1usize..4).prop_map(Op::Enqueue),
        (1usize..3).prop_map(Op::PlayNext),
        any::<usize>().prop_map(Op::Remove),
        (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Op::Move(a, b)),
        (any::<bool>(), any::<u64>()).prop_map(|(on, seed)| Op::Shuffle(on, seed)),
        Just(Op::Skip),
        Just(Op::Back),
        Just(Op::End),
        (0u8..3).prop_map(Op::Repeat),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn edits_keep_the_queue_consistent(start in 1usize..6, ops in prop::collection::vec(op(), 1..60)) {
        let mut queue = Queue::default();
        let initial: Vec<TrackId> = (0..start).map(|_| TrackId::generate()).collect();
        queue.replace(&initial, 0).unwrap();
        // Model of the user order, by entry id.
        let mut model: Vec<_> = queue.entries().iter().map(|entry| entry.id).collect();

        for op in ops {
            match op {
                Op::Enqueue(count) => {
                    let added = queue.enqueue(&vec![TrackId::generate(); count]).unwrap();
                    model.extend(added);
                }
                Op::PlayNext(count) => {
                    let current = queue.current().map(|entry| entry.id);
                    let added = queue.play_next(&vec![TrackId::generate(); count]).unwrap();
                    match current.and_then(|id| model.iter().position(|entry| *entry == id)) {
                        Some(at) => { model.splice(at + 1..at + 1, added); }
                        None => model.extend(added),
                    }
                }
                Op::Remove(index) if !model.is_empty() => {
                    let id = model.remove(index % model.len());
                    queue.remove(id);
                }
                Op::Move(from, to) if !model.is_empty() => {
                    let (from, to) = (from % model.len(), to % model.len());
                    let id = model.remove(from);
                    model.insert(to, id);
                    let current = queue.current();
                    queue.move_entry(id, to).unwrap();
                    prop_assert_eq!(queue.current(), current, "moving keeps the current entry");
                }
                Op::Shuffle(on, seed) => {
                    let current = queue.current();
                    let mut state = seed;
                    let mut random = |below: usize| {
                        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                        usize::try_from(state >> 33).unwrap() % below
                    };
                    queue.set_shuffle(on, &mut random);
                    prop_assert_eq!(queue.current(), current, "shuffle keeps the current entry");
                }
                Op::Skip => { queue.skip_forward(); }
                Op::Back => { queue.skip_back(); }
                Op::End => { queue.advance_after_end(); }
                Op::Repeat(mode) => queue.set_repeat(match mode {
                    0 => RepeatMode::Off,
                    1 => RepeatMode::One,
                    _ => RepeatMode::All,
                }),
                _ => {}
            }

            let entries: Vec<_> = queue.entries().iter().map(|entry| entry.id).collect();
            prop_assert_eq!(&entries, &model);
            // The play order is a permutation of the entries, with the current entry first
            // among those still to play.
            if let Some(current) = queue.current() {
                prop_assert!(model.contains(&current.id));
                let upcoming: Vec<_> = queue.upcoming().map(|entry| entry.id).collect();
                prop_assert!(!upcoming.contains(&current.id));
                let mut unique = upcoming.clone();
                unique.sort();
                unique.dedup();
                prop_assert_eq!(unique.len(), upcoming.len());
                if !queue.is_shuffled() {
                    let at = model.iter().position(|id| *id == current.id).unwrap();
                    prop_assert_eq!(&upcoming[..], &model[at + 1..]);
                }
            }
        }
    }
}
