// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs;
use std::path::{Path, PathBuf};

use spotless_core::{
    AlbumUpdate, AudioContainer, AudioProperties, ContentHash, NewAlbum, NewTrack, SearchQuery,
    TagUpdate, Track, TrackId, TrackList, UngroupedTracks,
};
use spotless_storage::{CoverSize, Library, StorageError};

fn create() -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(dir.path().join("library")).unwrap();
    (dir, library)
}

fn picture(number: u8) -> ContentHash {
    ContentHash::from_bytes([number; 32])
}

/// The marks a JPEG file starts and ends with around `content`.
fn jpeg(content: &[u8]) -> Vec<u8> {
    [&[0xFF, 0xD8, 0xFF], content, &[0xFF, 0xD9]].concat()
}

fn add_cover(dir: &Path, library: &Library, number: u8) -> ContentHash {
    let (full, small) = (dir.join("full"), dir.join("small"));
    fs::write(&full, jpeg(&[number, 0])).unwrap();
    fs::write(&small, jpeg(&[number, 1])).unwrap();
    library.add_cover(&picture(number), &full, &small).unwrap();
    picture(number)
}

fn new_track(title: &str, album: Option<&str>, number: Option<u32>) -> NewTrack {
    NewTrack {
        title: title.into(),
        artists: vec!["Artist".into()],
        album: album.map(|title| NewAlbum {
            title: title.into(),
            artist: Some("Artist".into()),
            year: None,
        }),
        track_number: number,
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

fn import(library: &Library, track: &NewTrack) -> TrackId {
    let mut content = track.title.as_bytes();
    library.import(&mut content, track).unwrap().track_id
}

fn cover_files(library: &Library) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(library.root().join("covers"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    files
}

fn cover_path(library: &Library, cover: &ContentHash, size: CoverSize) -> PathBuf {
    let suffix = match size {
        CoverSize::Full => "",
        CoverSize::Small => "-small",
    };
    let name = format!("{}{suffix}.jpg", cover.to_hex());
    library.root().join("covers").join(name)
}

fn files_of(library: &Library, covers: &[ContentHash]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = covers
        .iter()
        .flat_map(|cover| {
            [CoverSize::Full, CoverSize::Small].map(|size| cover_path(library, cover, size))
        })
        .collect();
    files.sort();
    files
}

fn with_cover(cover: ContentHash) -> TagUpdate {
    TagUpdate {
        cover: Some(cover),
        ..TagUpdate::default()
    }
}

fn update(library: &Library, id: TrackId, tags: &TagUpdate) -> bool {
    library
        .update_tags(&[(id, tags.clone())], &|| false)
        .unwrap()[0]
}

#[test]
fn a_cover_is_stored_in_two_sizes_and_nothing_stays_in_staging() {
    let (dir, library) = create();
    assert!(!library.has_cover(&picture(1)));
    let cover = add_cover(dir.path(), &library, 1);
    // A second import of the same picture finds the files there.
    add_cover(dir.path(), &library, 1);
    assert!(library.has_cover(&cover));
    for (size, number) in [(CoverSize::Full, 0), (CoverSize::Small, 1)] {
        let path = cover_path(&library, &cover, size);
        assert_eq!(library.cover_file(&cover, size), Some(path));
        assert_eq!(library.read_cover(&cover, size), Some(jpeg(&[1, number])));
    }
    assert_eq!(cover_files(&library), files_of(&library, &[cover]));
    let staging = library.root().join("staging");
    assert_eq!(fs::read_dir(staging).unwrap().count(), 0);

    fs::remove_file(cover_path(&library, &cover, CoverSize::Small)).unwrap();
    assert!(!library.has_cover(&cover), "one of two files is no cover");
}

#[test]
fn an_album_shows_the_first_cover_in_its_order_and_lends_it_to_its_tracks() {
    let (dir, library) = create();
    let [late, early] = [1, 2].map(|number| add_cover(dir.path(), &library, number));
    let plain = import(&library, &new_track("One", Some("Album"), Some(1)));
    let covered = |title: &str, number: Option<u32>, cover| NewTrack {
        cover: Some(cover),
        ..new_track(title, Some("Album"), number)
    };
    let third = import(&library, &covered("Three", Some(3), late));
    let without_number = import(&library, &covered("Bonus", None, late));
    let second = import(&library, &covered("Two", Some(2), early));
    let alone = import(&library, &new_track("Alone", None, None));

    let cover = |id| library.track(id).unwrap().unwrap().cover;
    assert_eq!(library.albums(10, 0).unwrap()[0].cover, Some(early));
    assert_eq!(cover(plain), Some(early));
    assert_eq!(cover(second), Some(early));
    assert_eq!(cover(third), Some(late));
    assert_eq!(cover(without_number), Some(late));
    assert_eq!(cover(alone), None);

    // Every list shows a track with the same cover.
    let shown = |tracks: Vec<Track>| -> Vec<Option<ContentHash>> {
        tracks.iter().map(|track| track.cover).collect()
    };
    let album = library.albums(10, 0).unwrap()[0].id;
    let artist = library.artists(10, 0).unwrap()[0].id;
    let added = [Some(early), Some(late), Some(late), Some(early), None];
    assert_eq!(shown(library.tracks(10, 0).unwrap()), added);
    assert_eq!(shown(library.artist_tracks(artist, 10, 0).unwrap()), added);
    let ids = [plain, third, without_number, second, alone];
    assert_eq!(shown(library.tracks_by_id(&ids).unwrap()), added);
    assert_eq!(
        shown(library.album_tracks(album, 10, 0).unwrap()),
        [Some(early), Some(early), Some(late), Some(late)]
    );
    let query = SearchQuery::new("album");
    assert_eq!(
        library.search(&query, 5).unwrap().albums.items[0].cover,
        Some(early)
    );
    let found = shown(library.search_tracks(&query, 10, 0).unwrap());
    assert_eq!(found, added[..4]);
}

#[test]
fn a_playlist_shows_the_chosen_cover_and_else_that_of_its_first_track() {
    let (dir, library) = create();
    let [first, second, chosen] = [1, 2, 3].map(|number| add_cover(dir.path(), &library, number));
    let track = |title: &str, album: Option<&str>, cover| {
        import(
            &library,
            &NewTrack {
                cover,
                ..new_track(title, album, None)
            },
        )
    };
    track("Lender", Some("Album"), Some(first));
    let borrows = track("Borrower", Some("Album"), None);
    let own = track("Own", None, Some(second));
    let none = track("None", None, None);

    let playlist = library.create_playlist("Mix", &[borrows, own]).unwrap();
    assert_eq!((playlist.cover, playlist.own_cover), (Some(first), false));
    let items = library.playlist_items(playlist.id).unwrap();
    library
        .move_in_playlist(playlist.id, &[items[1].id], Some(items[0].id))
        .unwrap();
    assert_eq!(library.playlists(10, 0).unwrap()[0].cover, Some(second));

    let changed = library
        .set_playlist_cover(playlist.id, Some(&chosen))
        .unwrap();
    assert_eq!((changed.cover, changed.own_cover), (Some(chosen), true));
    assert!(changed.updated_at_ms >= playlist.updated_at_ms);
    assert_eq!(library.playlists(10, 0).unwrap(), [changed]);

    let without = library.set_playlist_cover(playlist.id, None).unwrap();
    assert_eq!((without.cover, without.own_cover), (Some(second), false));
    assert!(!library.has_cover(&chosen), "nothing refers to it any more");

    for tracks in [&[][..], &[none]] {
        assert_eq!(library.create_playlist("Bare", tracks).unwrap().cover, None);
    }
}

#[test]
fn a_cover_that_is_not_stored_is_not_referred_to() {
    let (_dir, library) = create();
    let track = import(
        &library,
        &NewTrack {
            cover: Some(picture(1)),
            ..new_track("Song", None, None)
        },
    );
    assert_eq!(library.track(track).unwrap().unwrap().cover, None);
    assert!(!update(&library, track, &with_cover(picture(1))));
    let playlist = library.create_playlist("Mix", &[track]).unwrap().id;
    assert!(matches!(
        library.set_playlist_cover(playlist, Some(&picture(1))),
        Err(StorageError::NotFound("cover"))
    ));
}

#[test]
fn an_update_gives_a_track_the_cover_it_states_and_keeps_the_one_it_does_not() {
    let (dir, library) = create();
    let [first, second] = [1, 2].map(|number| add_cover(dir.path(), &library, number));
    let lender = NewTrack {
        cover: Some(first),
        ..new_track("Lender", Some("Album"), Some(1))
    };
    import(&library, &lender);
    let track = import(&library, &new_track("Song", Some("Album"), Some(2)));

    // The cover it shows is that of the album, so its own picture is news even if equal.
    assert!(update(&library, track, &with_cover(first)));
    assert!(!update(&library, track, &with_cover(first)));
    let moved = TagUpdate {
        album: Some(AlbumUpdate {
            title: "Other".into(),
            artist: None,
            year: None,
        }),
        ..TagUpdate::default()
    };
    assert!(update(&library, track, &moved));
    assert_eq!(library.track(track).unwrap().unwrap().cover, Some(first));

    assert!(update(&library, track, &with_cover(second)));
    assert_eq!(library.track(track).unwrap().unwrap().cover, Some(second));
    assert!(library.has_cover(&first), "the lender still has it");
    let cancelled = library.update_tags(&[(track, with_cover(first))], &|| true);
    assert!(matches!(cancelled, Err(StorageError::Cancelled)));
    assert!(library.has_cover(&second));
}

#[test]
fn the_files_of_a_cover_go_with_the_last_reference_to_it() {
    let (dir, library) = create();
    let [shared, other] = [1, 2].map(|number| add_cover(dir.path(), &library, number));
    let track = |title: &str, cover| {
        import(
            &library,
            &NewTrack {
                cover: Some(cover),
                ..new_track(title, None, None)
            },
        )
    };
    let (one, two) = (track("One", shared), track("Two", shared));
    let playlist = library.create_playlist("Mix", &[]).unwrap().id;
    library.set_playlist_cover(playlist, Some(&shared)).unwrap();

    library.delete_track(one).unwrap();
    assert!(library.has_cover(&shared));
    assert!(update(&library, two, &with_cover(other)));
    assert!(library.has_cover(&shared), "the playlist still has it");
    library.delete_playlist(playlist).unwrap();
    assert_eq!(cover_files(&library), files_of(&library, &[other]));
    library.delete_track(two).unwrap();
    assert!(cover_files(&library).is_empty());
}

#[test]
fn a_missing_playlist_neither_gets_a_cover_nor_loses_one() {
    let (dir, library) = create();
    let cover = add_cover(dir.path(), &library, 1);
    let gone = library.create_playlist("Mix", &[]).unwrap().id;
    library.delete_playlist(gone).unwrap();
    for wanted in [Some(&cover), None] {
        assert!(matches!(
            library.set_playlist_cover(gone, wanted),
            Err(StorageError::NotFound("playlist"))
        ));
    }
    assert!(matches!(
        library.delete_playlist(gone),
        Err(StorageError::NotFound("playlist"))
    ));
}

#[test]
fn a_file_in_place_of_the_covers_folder_is_refused_without_a_database() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("library");
    drop(Library::create(&root).unwrap());
    fs::remove_dir(root.join("covers")).unwrap();
    // A library written before covers existed has no such folder.
    drop(Library::open(&root).unwrap());
    fs::remove_dir(root.join("covers")).unwrap();
    fs::write(root.join("covers"), b"").unwrap();
    assert!(matches!(
        Library::open(&root),
        Err(StorageError::UnsafeDirectory(_))
    ));
}

#[test]
fn a_library_without_covers_is_brought_up_to_date_with_its_tracks_and_playlists() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("library");
    let library = Library::create(&root).unwrap();
    let track = import(&library, &new_track("Song", Some("Album"), Some(1)));
    let playlist = library.create_playlist("Mix", &[track]).unwrap();
    drop(library);
    let connection = rusqlite::Connection::open(root.join("library.db")).unwrap();
    connection
        .execute_batch(
            "DROP INDEX tracks_album_cover;
             DROP INDEX tracks_cover;
             ALTER TABLE tracks DROP COLUMN cover_hash;
             ALTER TABLE playlists DROP COLUMN cover_hash;
             PRAGMA user_version = 2;",
        )
        .unwrap();
    drop(connection);

    let library = Library::open(&root).unwrap();
    let backup = library.open_report().migration_backup.clone().unwrap();
    assert!(backup.ends_with("library-v2.db"), "{}", backup.display());
    assert_eq!(library.track(track).unwrap().unwrap().cover, None);
    assert_eq!(library.playlists(10, 0).unwrap(), [playlist]);
    let cover = add_cover(dir.path(), &library, 1);
    assert!(update(&library, track, &with_cover(cover)));
}

#[test]
fn tracks_without_an_album_or_an_artist_have_lists_of_their_own() {
    let (_dir, library) = create();
    assert_eq!(
        library.ungrouped_tracks().unwrap(),
        UngroupedTracks::default()
    );
    let nameless = |title: &str, album| NewTrack {
        artists: Vec::new(),
        ..new_track(title, album, None)
    };
    import(&library, &new_track("Filed", Some("Album"), None));
    let loose = import(&library, &new_track("Loose", None, None));
    let bare = import(&library, &nameless("Bare", None));
    let unknown = import(&library, &nameless("Unknown", Some("Album")));

    assert_eq!(
        library.ungrouped_tracks().unwrap(),
        UngroupedTracks {
            no_album: 2,
            no_artist: 2
        }
    );
    let ids = |tracks: Vec<Track>| tracks.iter().map(|track| track.id).collect::<Vec<_>>();
    assert_eq!(
        ids(library.tracks_without_album(10, 0).unwrap()),
        [loose, bare]
    );
    assert_eq!(ids(library.tracks_without_album(1, 1).unwrap()), [bare]);
    assert_eq!(
        ids(library.tracks_without_artist(10, 0).unwrap()),
        [bare, unknown]
    );
    assert_eq!(
        library.track_ids(TrackList::NoAlbum).unwrap(),
        [loose, bare]
    );
    assert_eq!(
        library.track_ids(TrackList::NoArtist).unwrap(),
        [bare, unknown]
    );
}

#[test]
fn covers_are_looked_up_without_reading_all_tracks() {
    let (_dir, library) = create();
    let connection = rusqlite::Connection::open(library.root().join("library.db")).unwrap();
    let plan = |sql: &str| -> Vec<String> {
        connection
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map([], |row| row.get(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let of_album = plan(
        "SELECT t.cover_hash FROM tracks t WHERE t.album_id = 'x' AND t.cover_hash IS NOT NULL \
         ORDER BY ifnull(t.disc_number, 1), t.track_number IS NULL, t.track_number, \
         t.added_at_ms, t.id LIMIT 1",
    );
    assert_eq!(of_album.len(), 1, "no separate sort: {of_album:?}");
    assert!(of_album[0].contains("tracks_album_cover"), "{of_album:?}");
    let in_use = plan("SELECT 1 FROM tracks WHERE cover_hash = 'x'");
    assert!(in_use[0].starts_with("SEARCH"), "{in_use:?}");
    assert!(in_use[0].contains("tracks_cover"), "{in_use:?}");
}

#[test]
fn unused_covers_are_removed_and_used_ones_kept() {
    let (dir, library) = create();
    let [used, unused] = [1, 2].map(|number| add_cover(dir.path(), &library, number));
    import(
        &library,
        &NewTrack {
            cover: Some(used),
            ..new_track("Song", None, None)
        },
    );
    library.discard_unused_covers([used, unused, picture(3)]);
    assert_eq!(cover_files(&library), files_of(&library, &[used]));
}

#[test]
fn a_held_cover_stays_until_the_last_holder_lets_go() {
    let (dir, library) = create();
    let cover = picture(1);
    let [first, second] = [(); 2].map(|()| library.hold_cover(&cover));
    add_cover(dir.path(), &library, 1);
    let playlist = library.create_playlist("Mix", &[]).unwrap().id;
    library.set_playlist_cover(playlist, Some(&cover)).unwrap();
    library.set_playlist_cover(playlist, None).unwrap();
    drop(first);
    library.discard_unused_covers([cover]);
    assert_eq!(cover_files(&library), files_of(&library, &[cover]));
    drop(second);
    library.discard_unused_covers([cover]);
    assert!(cover_files(&library).is_empty());
}

#[test]
fn a_cover_file_that_is_not_whole_is_not_used_and_can_be_stored_again() {
    let (dir, library) = create();
    let cover = add_cover(dir.path(), &library, 1);
    let path = cover_path(&library, &cover, CoverSize::Small);
    let whole = fs::read(&path).unwrap();
    for (what, content) in [
        ("empty", Vec::new()),
        ("cut", whole[..whole.len() - 1].to_vec()),
        ("cut to its start", whole[..3].to_vec()),
        ("zeros", vec![0; whole.len()]),
        ("too large", jpeg(&vec![0; 4 << 20])),
    ] {
        fs::write(&path, content).unwrap();
        assert!(!library.has_cover(&cover), "{what}");
        assert_eq!(library.read_cover(&cover, CoverSize::Small), None, "{what}");
        assert_eq!(library.cover_file(&cover, CoverSize::Small), None, "{what}");
        assert!(library.read_cover(&cover, CoverSize::Full).is_some());
    }
    add_cover(dir.path(), &library, 1);
    assert!(library.has_cover(&cover));
    assert_eq!(library.read_cover(&cover, CoverSize::Small), Some(whole));
}

fn link_directory(link: &Path, target: &Path) {
    #[cfg(windows)]
    {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", "mklink", "/J"]).arg(link).arg(target);
        assert!(command.output().unwrap().status.success());
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
}

#[test]
fn a_link_in_place_of_the_covers_or_of_a_cover_is_not_followed() {
    let (dir, library) = create();
    let cover = add_cover(dir.path(), &library, 1);
    let (covers, outside) = (library.root().join("covers"), dir.path().join("outside"));
    fs::rename(&covers, &outside).unwrap();
    link_directory(&covers, &outside);
    let path = cover_path(&library, &cover, CoverSize::Full);
    let unused = || {
        assert!(!library.has_cover(&cover));
        assert_eq!(library.read_cover(&cover, CoverSize::Full), None);
        assert_eq!(library.cover_file(&cover, CoverSize::Full), None);
    };
    assert!(path.exists());
    unused();

    #[cfg(unix)]
    {
        fs::remove_file(&covers).unwrap();
        fs::rename(&outside, &covers).unwrap();
        assert!(library.has_cover(&cover));
        let target = dir.path().join("target.jpg");
        fs::rename(&path, &target).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        unused();
    }
}
