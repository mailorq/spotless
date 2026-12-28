// SPDX-License-Identifier: GPL-3.0-or-later
use proptest::prelude::*;
use spotless_core::{
    AudioContainer, AudioProperties, Duplicates, NewTrack, PlaylistItemId, TrackId, TrackList,
};
use spotless_storage::Library;

#[derive(Clone, Debug)]
enum Operation {
    Add {
        tracks: Vec<usize>,
        skip: bool,
    },
    Remove {
        items: Vec<usize>,
    },
    Move {
        items: Vec<usize>,
        before: Option<usize>,
    },
}

fn operation() -> impl Strategy<Value = Operation> {
    prop_oneof![
        3 => (proptest::collection::vec(0usize..5, 1..6), any::<bool>())
            .prop_map(|(tracks, skip)| Operation::Add { tracks, skip }),
        1 => proptest::collection::vec(0usize..64, 1..4)
            .prop_map(|items| Operation::Remove { items }),
        3 => (
            proptest::collection::vec(0usize..64, 1..6),
            proptest::option::of(0usize..64)
        )
            .prop_map(|(items, before)| Operation::Move { items, before }),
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
        cover: None,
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
        let tracks: Vec<TrackId> = (0..5)
            .map(|index| {
                let bytes = format!("content {index}");
                library.import(&mut bytes.as_bytes(), &track(&format!("T{index}"))).unwrap().track_id
            })
            .collect();
        let playlist = library.create_playlist("Model", &[]).unwrap().id;
        let mut model: Vec<(PlaylistItemId, TrackId)> = Vec::new();

        for operation in operations {
            match operation {
                Operation::Add { tracks: picked, skip } => {
                    let picked: Vec<TrackId> = picked.into_iter().map(|index| tracks[index]).collect();
                    let policy = if skip { Duplicates::Skip } else { Duplicates::Add };
                    let mut expected = Vec::new();
                    for track in &picked {
                        let held = model.iter().any(|(_, held)| held == track) || expected.contains(track);
                        if !(skip && held) {
                            expected.push(*track);
                        }
                    }
                    let added = library.add_to_playlist(playlist, &picked, policy).unwrap();
                    prop_assert_eq!(added.items.len(), expected.len());
                    model.extend(added.items.into_iter().zip(expected));
                }
                Operation::Remove { items } if !model.is_empty() => {
                    let doomed: Vec<PlaylistItemId> = items.iter().map(|item| model[item % model.len()].0).collect();
                    model.retain(|(id, _)| !doomed.contains(id));
                    library.remove_from_playlist(playlist, &doomed).unwrap();
                }
                Operation::Move { items, before } if !model.is_empty() => {
                    let moved: Vec<PlaylistItemId> = items.iter().map(|item| model[item % model.len()].0).collect();
                    let anchor = before.map(|before| before % model.len());
                    let block: Vec<_> = model.iter().copied().filter(|(id, _)| moved.contains(id)).collect();
                    let staying_ahead = model[..anchor.unwrap_or(model.len())]
                        .iter()
                        .filter(|(id, _)| !moved.contains(id))
                        .count();
                    let anchor = anchor.map(|index| model[index].0);
                    model.retain(|(id, _)| !moved.contains(id));
                    model.splice(staying_ahead..staying_ahead, block);
                    library.move_in_playlist(playlist, &moved, anchor).unwrap();
                }
                _ => {}
            }

            let stored = library.playlist_items(playlist).unwrap();
            let positions: Vec<u32> = stored.iter().map(|item| item.position).collect();
            let expected_positions: Vec<u32> = (0..u32::try_from(model.len()).unwrap()).collect();
            prop_assert_eq!(positions, expected_positions);
            let order: Vec<(PlaylistItemId, TrackId)> = stored.iter().map(|item| (item.id, item.track_id)).collect();
            prop_assert_eq!(&order, &model);

            let mut paged = Vec::new();
            loop {
                let page = library.playlist_tracks(playlist, 3, u32::try_from(paged.len()).unwrap()).unwrap();
                let last = page.len() < 3;
                paged.extend(page.into_iter().map(|entry| (entry.item, entry.track.id)));
                if last {
                    break;
                }
            }
            prop_assert_eq!(&paged, &model);
            let ids: Vec<TrackId> = model.iter().map(|(_, track)| *track).collect();
            prop_assert_eq!(library.track_ids(TrackList::Playlist(playlist)).unwrap(), ids);
        }
    }
}
