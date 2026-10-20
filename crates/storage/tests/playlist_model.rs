// SPDX-License-Identifier: GPL-3.0-or-later
use proptest::prelude::*;
use spotless_core::{AudioContainer, AudioProperties, NewTrack, PlaylistItemId, TrackId};
use spotless_storage::Library;

#[derive(Clone, Debug)]
enum Operation {
    Add { track: usize, at: Option<usize> },
    Remove { item: usize },
    Move { item: usize, to: usize },
}

fn operation() -> impl Strategy<Value = Operation> {
    prop_oneof![
        (0usize..3, proptest::option::of(0usize..64))
            .prop_map(|(track, at)| Operation::Add { track, at }),
        (0usize..64).prop_map(|item| Operation::Remove { item }),
        (0usize..64, 0usize..64).prop_map(|(item, to)| Operation::Move { item, to }),
    ]
}

fn track(title: &str) -> NewTrack {
    NewTrack {
        title: title.into(),
        artists: vec!["Artist".into()],
        album: None,
        track_number: None,
        disc_number: None,
        duration_ms: None,
        audio: AudioProperties {
            container: AudioContainer::Flac,
            codec: "flac".into(),
            bitrate_kbps: None,
            sample_rate_hz: None,
            channels: None,
            lossless: true,
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Every sequence of playlist edits must produce the same order as a plain vector and keep
    /// positions contiguous from zero.
    #[test]
    fn playlist_edits_match_a_vector_model(operations in proptest::collection::vec(operation(), 1..40)) {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();
        let tracks: Vec<TrackId> = (0..3)
            .map(|index| {
                let bytes = format!("content {index}");
                library.import(&mut bytes.as_bytes(), &track(&format!("T{index}"))).unwrap().track_id
            })
            .collect();
        let playlist = library.create_playlist("Model").unwrap().id;
        let mut model: Vec<(PlaylistItemId, TrackId)> = Vec::new();

        for operation in operations {
            match operation {
                Operation::Add { track, at } => {
                    let at = at.map(|at| at % (model.len() + 1));
                    let added = library.add_to_playlist(playlist, &[tracks[track]], at).unwrap();
                    model.insert(at.unwrap_or(model.len()), (added[0], tracks[track]));
                }
                Operation::Remove { item } if !model.is_empty() => {
                    let (id, _) = model.remove(item % model.len());
                    library.remove_from_playlist(playlist, &[id]).unwrap();
                }
                Operation::Move { item, to } if !model.is_empty() => {
                    let from = item % model.len();
                    let to = to % model.len();
                    let moved = model.remove(from);
                    model.insert(to, moved);
                    library.move_in_playlist(playlist, moved.0, to).unwrap();
                }
                _ => {}
            }

            let stored = library.playlist_items(playlist).unwrap();
            let positions: Vec<u32> = stored.iter().map(|item| item.position).collect();
            let expected_positions: Vec<u32> = (0..u32::try_from(model.len()).unwrap()).collect();
            prop_assert_eq!(positions, expected_positions);
            let order: Vec<(PlaylistItemId, TrackId)> = stored.iter().map(|item| (item.id, item.track_id)).collect();
            prop_assert_eq!(&order, &model);
        }
    }
}
