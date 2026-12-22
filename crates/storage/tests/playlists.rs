// SPDX-License-Identifier: GPL-3.0-or-later
use std::time::{Duration, Instant};

use spotless_core::{
    AudioContainer, AudioProperties, Duplicates, NewAlbum, NewTrack, Playlist, PlaylistId,
    PlaylistItemId, TrackId, TrackList,
};
use spotless_storage::{Library, StorageError};

fn create() -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(dir.path().join("library")).unwrap();
    (dir, library)
}

fn new_track(title: &str, artists: &[&str], album: Option<(&str, u32)>) -> NewTrack {
    NewTrack {
        title: title.into(),
        artists: artists.iter().map(|&name| name.into()).collect(),
        album: album.map(|(title, _)| NewAlbum {
            title: title.into(),
            artist: None,
            year: None,
        }),
        track_number: album.map(|(_, number)| number),
        disc_number: None,
        duration_ms: Some(1_000),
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

fn import(library: &Library, title: &str) -> TrackId {
    library
        .import(&mut title.as_bytes(), &new_track(title, &["Artist"], None))
        .unwrap()
        .track_id
}

fn titles(library: &Library, playlist: PlaylistId) -> Vec<String> {
    library
        .playlist_tracks(playlist, 500, 0)
        .unwrap()
        .into_iter()
        .map(|entry| entry.track.title)
        .collect()
}

fn items(library: &Library, playlist: PlaylistId) -> Vec<PlaylistItemId> {
    let items = library.playlist_items(playlist).unwrap();
    items.iter().map(|item| item.id).collect()
}

#[test]
fn a_page_of_a_playlist_holds_the_tracks_with_their_details() {
    let (_dir, library) = create();
    let track = library
        .import(
            &mut &b"a"[..],
            &new_track("Song", &["One", "Two"], Some(("Disc", 4))),
        )
        .unwrap()
        .track_id;
    let other = import(&library, "Other");
    let playlist = library
        .create_playlist("Mix", &[track, other, track])
        .unwrap();
    assert_eq!(playlist.item_count, 3);

    let page = library.playlist_tracks(playlist.id, 2, 0).unwrap();
    assert_eq!(page.len(), 2);
    assert_eq!(page[0].track, library.track(track).unwrap().unwrap());
    assert_eq!(page[0].track.artists, ["One", "Two"]);
    let rest = library.playlist_tracks(playlist.id, 2, 2).unwrap();
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0].track.id, track);
    assert_ne!(
        rest[0].item, page[0].item,
        "each entry of a track is its own item"
    );
    assert!(
        library
            .playlist_tracks(playlist.id, 2, 3)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_playlist_with_an_unknown_track_is_not_created_at_all() {
    let (_dir, library) = create();
    let track = import(&library, "A");
    assert!(matches!(
        library.create_playlist("Mix", &[track, TrackId::generate()]),
        Err(StorageError::NotFound("track"))
    ));
    assert!(matches!(
        library.create_playlist("Mix", &vec![track; 100_001]),
        Err(StorageError::PlaylistTooLarge(100_000))
    ));
    assert!(matches!(
        library.create_playlist(" \t ", &[track]),
        Err(StorageError::Invalid(_))
    ));
    assert!(library.playlists(10, 0).unwrap().is_empty());
}

#[test]
fn playlists_come_in_pages_in_the_order_they_were_created() {
    let (_dir, library) = create();
    let created: Vec<Playlist> = ["B", "A", "A"]
        .iter()
        .map(|name| library.create_playlist(name, &[]).unwrap())
        .collect();
    let mut listed = library.playlists(2, 0).unwrap();
    assert_eq!(listed.len(), 2);
    listed.extend(library.playlists(2, 2).unwrap());
    assert_eq!(listed, created);
}

#[test]
fn renaming_returns_the_name_as_it_is_stored() {
    let (_dir, library) = create();
    let track = import(&library, "A");
    let playlist = library.create_playlist("Mix", &[track]).unwrap();
    let renamed = library.rename_playlist(playlist.id, "  Evening ").unwrap();
    assert_eq!((renamed.name.as_str(), renamed.item_count), ("Evening", 1));
    assert_eq!(library.playlist(playlist.id).unwrap(), Some(renamed));
    assert!(matches!(
        library.rename_playlist(playlist.id, " \n "),
        Err(StorageError::Invalid(_))
    ));
    assert_eq!(
        library.playlist(playlist.id).unwrap().unwrap().name,
        "Evening"
    );
}

#[test]
fn tracks_a_playlist_already_holds_are_refused_skipped_or_added() {
    let (_dir, library) = create();
    let [a, b, c] = ["A", "B", "C"].map(|title| import(&library, title));
    let playlist = library.create_playlist("Mix", &[a, b]).unwrap().id;

    let refused = library
        .add_to_playlist(playlist, &[b, c, a, b], Duplicates::Refuse)
        .unwrap();
    assert_eq!((refused.items.len(), refused.duplicates), (0, 3));
    assert_eq!(titles(&library, playlist), ["A", "B"]);

    let skipped = library
        .add_to_playlist(playlist, &[b, c, c], Duplicates::Skip)
        .unwrap();
    assert_eq!((skipped.items.len(), skipped.duplicates), (1, 1));
    assert_eq!(titles(&library, playlist), ["A", "B", "C"]);

    let added = library
        .add_to_playlist(playlist, &[a, c], Duplicates::Add)
        .unwrap();
    assert_eq!((added.items.len(), added.duplicates), (2, 2));
    assert_eq!(titles(&library, playlist), ["A", "B", "C", "A", "C"]);

    let empty = library.create_playlist("New", &[]).unwrap().id;
    let fresh = library
        .add_to_playlist(empty, &[a, a], Duplicates::Refuse)
        .unwrap();
    assert_eq!((fresh.items.len(), fresh.duplicates), (2, 0));
}

#[test]
fn a_block_of_items_moves_in_playlist_order() {
    let (_dir, library) = create();
    let tracks = ["A", "B", "C", "D", "E"].map(|title| import(&library, title));
    let playlist = library.create_playlist("Mix", &tracks).unwrap().id;
    let [a, b, c, d, e] = items(&library, playlist)[..] else {
        panic!("five items");
    };
    let order = |moved: &[PlaylistItemId], before| {
        library.move_in_playlist(playlist, moved, before).unwrap();
        titles(&library, playlist).concat()
    };
    assert_eq!(order(&[d, b], Some(a)), "BDACE");
    assert_eq!(order(&[a], None), "BDCEA");
    assert_eq!(
        order(&[b, c], Some(c)),
        "DBCEA",
        "gathers at its own member"
    );
    assert_eq!(
        order(&[e, e], Some(d)),
        "EDBCA",
        "a repeated item moves once"
    );
    assert_eq!(order(&[], Some(d)), "EDBCA");
}

#[test]
fn a_change_that_does_nothing_leaves_the_playlist_as_it_was() {
    let (_dir, library) = create();
    let tracks = ["A", "B"].map(|title| import(&library, title));
    let playlist = library.create_playlist("Mix", &tracks).unwrap();
    let ids = items(&library, playlist.id);
    std::thread::sleep(Duration::from_millis(5));

    library
        .move_in_playlist(playlist.id, &[ids[0]], Some(ids[1]))
        .unwrap();
    library
        .add_to_playlist(playlist.id, &tracks, Duplicates::Skip)
        .unwrap();
    library
        .add_to_playlist(playlist.id, &tracks, Duplicates::Refuse)
        .unwrap();
    library.remove_from_playlist(playlist.id, &[]).unwrap();
    assert_eq!(library.playlist(playlist.id).unwrap(), Some(playlist));
}

#[test]
fn playlist_operations_validate_their_arguments() {
    let (_dir, library) = create();
    let track = import(&library, "T");
    let playlist = library.create_playlist("One", &[track]).unwrap().id;
    let other = library.create_playlist("Two", &[track]).unwrap().id;
    let own = items(&library, playlist)[0];
    let foreign = items(&library, other)[0];
    let unknown = PlaylistItemId(i64::MAX);
    let missing = PlaylistId::generate();

    assert!(matches!(
        library.add_to_playlist(playlist, &[TrackId::generate()], Duplicates::Add),
        Err(StorageError::NotFound("track"))
    ));
    assert!(matches!(
        library.add_to_playlist(playlist, &vec![track; 100_000], Duplicates::Add),
        Err(StorageError::PlaylistTooLarge(100_000))
    ));
    for result in [
        library.move_in_playlist(playlist, &[foreign], None),
        library.move_in_playlist(playlist, &[own, unknown], None),
        library.move_in_playlist(playlist, &[own], Some(foreign)),
        library.remove_from_playlist(playlist, &[foreign]),
        library.remove_from_playlist(playlist, &[own, unknown]),
    ] {
        assert!(
            matches!(result, Err(StorageError::NotFound("playlist item"))),
            "{result:?}"
        );
    }
    for result in [
        library
            .add_to_playlist(missing, &[track], Duplicates::Add)
            .map(|_| ()),
        library.remove_from_playlist(missing, &[own]),
        library.move_in_playlist(missing, &[own], None),
        library.rename_playlist(missing, "Name").map(|_| ()),
        library.delete_playlist(missing),
        library.playlist_items(missing).map(|_| ()),
        library.playlist_tracks(missing, 1, 0).map(|_| ()),
        library.track_ids(TrackList::Playlist(missing)).map(|_| ()),
    ] {
        assert!(
            matches!(result, Err(StorageError::NotFound("playlist"))),
            "{result:?}"
        );
    }
    assert_eq!(items(&library, playlist), [own]);
}

#[test]
fn deleting_a_playlist_keeps_its_tracks() {
    let (_dir, library) = create();
    let track = import(&library, "T");
    let playlist = library.create_playlist("One", &[track]).unwrap().id;
    library.create_playlist("Two", &[track]).unwrap();
    library.delete_playlist(playlist).unwrap();
    assert!(library.track(track).unwrap().is_some());
    assert_eq!(library.playlists(10, 0).unwrap().len(), 1);
}

#[test]
fn removed_playlist_item_ids_are_never_reissued() {
    let (_dir, library) = create();
    let track = import(&library, "T");
    let playlist = library.create_playlist("P", &[track, track]).unwrap().id;
    let last = items(&library, playlist)[1];
    library.remove_from_playlist(playlist, &[last]).unwrap();
    let next = library
        .add_to_playlist(playlist, &[track], Duplicates::Add)
        .unwrap()
        .items[0];
    assert!(next.0 > last.0);
    assert!(matches!(
        library.remove_from_playlist(playlist, &[last]),
        Err(StorageError::NotFound("playlist item"))
    ));
}

#[test]
fn the_ids_of_a_list_follow_the_order_of_its_pages() {
    let (_dir, library) = create();
    for (title, artists, album) in [
        ("Late", &["X"][..], Some(("Disc", 9))),
        ("Early", &["Y", "X"][..], Some(("Disc", 1))),
        ("Single", &["Y"][..], None),
    ] {
        library
            .import(&mut title.as_bytes(), &new_track(title, artists, album))
            .unwrap();
    }
    let ids = |tracks: Vec<spotless_core::Track>| -> Vec<TrackId> {
        tracks.into_iter().map(|track| track.id).collect()
    };
    assert_eq!(
        library.track_ids(TrackList::All).unwrap(),
        ids(library.tracks(10, 0).unwrap())
    );
    for album in library.albums(10, 0).unwrap() {
        assert_eq!(
            library.track_ids(TrackList::Album(album.id)).unwrap(),
            ids(library.album_tracks(album.id, 10, 0).unwrap())
        );
    }
    for artist in library.artists(10, 0).unwrap() {
        assert_eq!(
            library.track_ids(TrackList::Artist(artist.id)).unwrap(),
            ids(library.artist_tracks(artist.id, 10, 0).unwrap())
        );
    }
}

/// Prints how long changes of the longest playlist take:
/// `cargo test --release -p spotless-storage --test playlists -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn measure_the_longest_playlist() {
    let (_dir, library) = create();
    let track = import(&library, "T");
    let timed = |what: &str, change: &dyn Fn()| {
        let started = Instant::now();
        change();
        println!("{what}: {:?}", started.elapsed());
    };
    let playlist = library.create_playlist("Long", &[]).unwrap().id;
    timed("add 100000", &|| {
        library
            .add_to_playlist(playlist, &vec![track; 100_000], Duplicates::Add)
            .unwrap();
    });
    let ids = items(&library, playlist);
    timed("move one down", &|| {
        library
            .move_in_playlist(playlist, &[ids[10]], Some(ids[12]))
            .unwrap();
    });
    timed("move the last to the top", &|| {
        library
            .move_in_playlist(playlist, &[ids[99_999]], Some(ids[0]))
            .unwrap();
    });
    timed("remove the first", &|| {
        library.remove_from_playlist(playlist, &[ids[0]]).unwrap();
    });
    timed("first page", &|| {
        library.playlist_tracks(playlist, 500, 0).unwrap();
    });
    timed("last page", &|| {
        library.playlist_tracks(playlist, 500, 99_400).unwrap();
    });
    timed("all ids", &|| {
        library.track_ids(TrackList::Playlist(playlist)).unwrap();
    });
    timed("add with a check for duplicates", &|| {
        library
            .add_to_playlist(playlist, &[track], Duplicates::Refuse)
            .unwrap();
    });
}
