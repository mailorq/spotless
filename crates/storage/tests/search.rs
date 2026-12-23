// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::atomic::{AtomicBool, Ordering};

use spotless_core::{
    AlbumUpdate, AudioContainer, AudioProperties, NewAlbum, NewTrack, SearchQuery, TagUpdate,
    TrackId, TrackList,
};
use spotless_storage::Library;

fn create() -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(dir.path().join("library")).unwrap();
    (dir, library)
}

/// `album` is a title and, when there is one, an album artist.
fn import(
    library: &Library,
    title: &str,
    artists: &[&str],
    album: Option<(&str, Option<&str>)>,
) -> TrackId {
    let track = NewTrack {
        title: title.into(),
        artists: artists.iter().map(|&name| name.into()).collect(),
        album: album.map(|(title, artist)| NewAlbum {
            title: title.into(),
            artist: artist.map(Into::into),
            year: None,
        }),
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
    };
    let content = format!("{title}{artists:?}{album:?}");
    library
        .import(&mut content.as_bytes(), &track)
        .unwrap()
        .track_id
}

fn titles(library: &Library, query: &str) -> Vec<String> {
    let tracks = library
        .search_tracks(&SearchQuery::new(query), 500, 0)
        .unwrap();
    tracks.into_iter().map(|track| track.title).collect()
}

/// The names of the albums, artists and playlists found.
fn cards(library: &Library, query: &str) -> [Vec<String>; 3] {
    let found = library.search(&SearchQuery::new(query), 500).unwrap();
    assert_eq!(found.albums.total, found.albums.items.len());
    assert_eq!(found.artists.total, found.artists.items.len());
    assert_eq!(found.playlists.total, found.playlists.items.len());
    [
        found.albums.items.into_iter().map(|it| it.title).collect(),
        found.artists.items.into_iter().map(|it| it.name).collect(),
        found
            .playlists
            .items
            .into_iter()
            .map(|it| it.name)
            .collect(),
    ]
}

#[test]
fn words_are_found_across_title_artists_and_album() {
    let (_dir, library) = create();
    let album = Some(("Группа крови", Some("Кино")));
    import(&library, "Спокойная ночь", &["Кино", "Гость"], album);
    import(&library, "Война", &["Кино"], album);
    import(&library, "Night", &["Other"], None);

    for query in [
        "ночь",
        "НОЧЬ кино",
        "крови гость",
        "ноч кров гос",
        "кино спокой",
    ] {
        assert_eq!(titles(&library, query), ["Спокойная ночь"], "{query}");
    }
    assert_eq!(titles(&library, "кино"), ["Спокойная ночь", "Война"]);
    assert_eq!(titles(&library, "ночь война"), [""; 0]);
    assert_eq!(titles(&library, "%"), [""; 0]);
    assert_eq!(titles(&library, " "), [""; 0]);
}

#[test]
fn better_titles_come_first_and_equal_ones_in_the_order_they_were_added() {
    let (_dir, library) = create();
    import(&library, "Innuendo", &["Queen"], None);
    import(&library, "Killerqueen", &["Someone"], None);
    import(&library, "Dancing Queen", &["ABBA"], None);
    import(&library, "Queen of Hearts", &["Juice Newton"], None);
    import(&library, "Bicycle Race", &["Queen"], None);
    assert_eq!(
        titles(&library, "queen"),
        [
            "Queen of Hearts",
            "Dancing Queen",
            "Killerqueen",
            "Innuendo",
            "Bicycle Race"
        ]
    );
}

#[test]
fn pages_and_the_whole_list_agree() {
    let (_dir, library) = create();
    for number in 0..12 {
        import(&library, &format!("Song {number}"), &["Band"], None);
        import(&library, &format!("Other {number}"), &["Nobody"], None);
    }
    let query = SearchQuery::new("song band");
    let ids = library.track_ids(TrackList::Search(query.clone())).unwrap();
    assert_eq!(ids.len(), 12);
    assert_eq!(library.search(&query, 1).unwrap().tracks, 12);
    let mut paged = Vec::new();
    for offset in [0, 5, 10, 15] {
        let page = library.search_tracks(&query, 5, offset).unwrap();
        assert_eq!(page.len(), 5.min(12_usize.saturating_sub(offset as usize)));
        paged.extend(page.into_iter().map(|track| track.id));
    }
    assert_eq!(paged, ids);
}

#[test]
fn albums_artists_and_playlists_are_found_by_their_names() {
    let (_dir, library) = create();
    import(&library, "One", &["Björk"], Some(("Début", Some("Björk"))));
    import(
        &library,
        "Two",
        &["Bjork Tribute"],
        Some(("Tribute", Some("Various"))),
    );
    let track = import(
        &library,
        "Three",
        &["Else"],
        Some(("A Björk Evening", None)),
    );
    library.create_playlist("Best of björk", &[track]).unwrap();
    library.create_playlist("Else", &[]).unwrap();

    let [albums, artists, playlists] = cards(&library, "bjork");
    assert_eq!(albums, ["A Björk Evening", "Début"]);
    assert_eq!(artists, ["Björk", "Bjork Tribute"]);
    assert_eq!(playlists, ["Best of björk"]);
    assert_eq!(cards(&library, "bjork debut")[0], ["Début"]);
    // "Various" is on no track, so no list shows it as an artist.
    assert_eq!(
        cards(&library, "various"),
        [vec!["Tribute".to_owned()], Vec::new(), Vec::new()]
    );
    assert_eq!(cards(&library, " "), [const { Vec::<String>::new() }; 3]);
}

#[test]
fn a_limit_keeps_the_best_cards_and_counts_all() {
    let (_dir, library) = create();
    for name in ["Cart", "Zebra Art", "Beta Art", "Art of Noise"] {
        import(&library, name, &[name], None);
    }
    let found = library.search(&SearchQuery::new("art"), 3).unwrap();
    let names: Vec<_> = found.artists.items.iter().map(|it| &it.name).collect();
    assert_eq!(names, ["Art of Noise", "Beta Art", "Zebra Art"]);
    assert_eq!(found.artists.items[0].track_count, 1);
    assert_eq!((found.artists.total, found.tracks), (4, 4));
}

#[test]
fn a_search_follows_changes_of_the_library() {
    let (_dir, library) = create();
    let id = import(&library, "Untitled", &["Unknown"], None);
    let update = TagUpdate {
        title: Some("Aurora".into()),
        artists: vec!["Polar".into()],
        album: Some(AlbumUpdate {
            title: "Lights".into(),
            artist: None,
            year: None,
        }),
        track_number: None,
        disc_number: None,
        cover: None,
    };
    library.update_tags(&[(id, update)], &|| false).unwrap();
    assert_eq!(titles(&library, "untitled"), [""; 0]);
    assert_eq!(titles(&library, "aurora polar lights"), ["Aurora"]);
    assert_eq!(cards(&library, "unknown")[1], [""; 0]);
    library.delete_track(id).unwrap();
    assert_eq!(titles(&library, "aurora"), [""; 0]);
    assert_eq!(cards(&library, "lights")[0], [""; 0]);
}

#[test]
fn a_search_finds_what_was_committed_before_it_while_others_read_the_names() {
    let (_dir, library) = create();
    let id = import(&library, "Take", &["Band"], None);
    for number in 0..200 {
        import(&library, &format!("Other {number}"), &["Band"], None);
    }
    let rename = |title: &str| {
        let update = TagUpdate {
            title: Some(title.into()),
            artists: vec!["Band".into()],
            album: None,
            track_number: None,
            disc_number: None,
            cover: None,
        };
        library.update_tags(&[(id, update)], &|| false).unwrap();
    };
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                // Bounded, so that a panic of the test is not waited for without end.
                for _ in 0..100_000 {
                    if done.load(Ordering::Relaxed) {
                        break;
                    }
                    library.search(&SearchQuery::new("take"), 5).unwrap();
                }
            });
        }
        let missed: Vec<_> = (0..100)
            .filter(|number| {
                // The first change makes the others read the names, the second one comes meanwhile.
                rename("Take");
                let title = format!("Take {number}");
                rename(&title);
                titles(&library, &title) != [title]
            })
            .collect();
        done.store(true, Ordering::Relaxed);
        assert_eq!(missed, [0; 0]);
    });
}

#[test]
fn searches_run_beside_imports_and_checkpoints() {
    let (_dir, library) = create();
    let query = SearchQuery::new("song");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for number in 0..40 {
                import(&library, &format!("Song {number}"), &["Band"], None);
            }
        });
        scope.spawn(|| {
            for _ in 0..40 {
                library.checkpoint().unwrap();
            }
        });
        for _ in 0..3 {
            scope.spawn(|| {
                let mut seen = 0;
                for _ in 0..100 {
                    let found = library.search(&query, 5).unwrap().tracks;
                    assert!(found >= seen, "{found} after {seen}");
                    seen = found;
                    library.search_tracks(&query, 500, 0).unwrap();
                }
            });
        }
    });
    assert_eq!(library.search(&query, 5).unwrap().tracks, 40);
}
