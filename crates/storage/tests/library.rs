// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Barrier};
use std::thread;

use spotless_core::{
    AlbumUpdate, AudioContainer, AudioProperties, NewAlbum, NewTrack, PlaylistId, PlaylistItemId,
    TagUpdate, TrackId,
};
use spotless_storage::{Library, StorageError};

fn new_track(title: &str, artists: &[&str]) -> NewTrack {
    NewTrack {
        title: title.into(),
        artists: artists.iter().map(|name| (*name).into()).collect(),
        album: Some(NewAlbum {
            title: "Album".into(),
            artist: Some("Band".into()),
            year: Some(2024),
        }),
        track_number: Some(1),
        disc_number: Some(1),
        duration_ms: Some(180_000),
        audio: AudioProperties {
            container: AudioContainer::Mp3,
            codec: "mp3".into(),
            bitrate_kbps: Some(192),
            sample_rate_hz: Some(44_100),
            channels: Some(2),
            lossless: false,
        },
    }
}

fn root_in(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("library")
}

fn create() -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let library = Library::create(root_in(&dir)).unwrap();
    (dir, library)
}

fn pool_files(root: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(root.join("tracks"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    files
}

fn import(library: &Library, bytes: &[u8], title: &str) -> TrackId {
    library
        .import(&mut &bytes[..], &new_track(title, &["Artist"]))
        .unwrap()
        .track_id
}

fn remove_database(root: &Path) {
    for name in ["library.db", "library.db-wal", "library.db-shm"] {
        let _ = fs::remove_file(root.join(name));
    }
}

#[test]
fn imported_tracks_are_read_back_with_their_metadata_and_file() {
    let (_dir, library) = create();
    let outcome = library
        .import(
            &mut &b"bytes of a song"[..],
            &new_track("  Song ", &["Zed", "Alpha", "Zed"]),
        )
        .unwrap();
    assert!(outcome.created);

    let track = library.track(outcome.track_id).unwrap().unwrap();
    assert_eq!(track.title, "Song");
    assert_eq!(
        track.artists,
        vec!["Zed", "Alpha"],
        "artist order is preserved"
    );
    let album = track.album.clone().unwrap();
    assert_eq!(
        (album.title.as_str(), album.artist.as_deref(), album.year),
        ("Album", Some("Band"), Some(2024))
    );
    assert_eq!(track.size_bytes, 15);

    let path = library.track_path(outcome.track_id).unwrap().unwrap();
    assert!(path.starts_with(library.root().join("tracks")));
    assert_eq!(fs::read(path).unwrap(), b"bytes of a song");
    assert_eq!(library.tracks(100, 0).unwrap(), vec![track]);
}

#[test]
fn identical_content_is_stored_once_even_with_another_container() {
    let (_dir, library) = create();
    let first = library
        .import(&mut &b"same"[..], &new_track("One", &["X"]))
        .unwrap();
    let mut other = new_track("Two", &["Y"]);
    other.audio.container = AudioContainer::Ogg;
    other.audio.codec = "vorbis".into();
    let second = library.import(&mut &b"same"[..], &other).unwrap();
    assert_eq!(first.track_id, second.track_id);
    assert!(first.created && !second.created);
    assert_eq!(library.tracks(100, 0).unwrap().len(), 1);
    assert_eq!(pool_files(library.root()).len(), 1);
    assert!(library.gc_report().unwrap().removable_files.is_empty());
}

#[test]
fn reimporting_restores_a_missing_or_damaged_file() {
    let (_dir, library) = create();
    let id = import(&library, b"precious", "Precious");
    let path = library.track_path(id).unwrap().unwrap();
    for damage in [None, Some(&b"PRECIOUS"[..]), Some(&b"short"[..])] {
        match damage {
            None => fs::remove_file(&path).unwrap(),
            Some(bytes) => fs::write(&path, bytes).unwrap(),
        }
        let outcome = library
            .import(&mut &b"precious"[..], &new_track("Again", &["A"]))
            .unwrap();
        assert_eq!((outcome.track_id, outcome.created), (id, false));
        assert_eq!(fs::read(&path).unwrap(), b"precious");
    }
}

#[test]
fn a_track_in_many_playlists_has_one_row_and_one_file() {
    let (_dir, library) = create();
    let track = import(&library, b"shared", "Shared");
    for index in 0..10 {
        let playlist = library.create_playlist(&format!("List {index}")).unwrap();
        library
            .add_to_playlist(playlist.id, &[track, track], None)
            .unwrap();
        assert_eq!(
            library.playlist(playlist.id).unwrap().unwrap().item_count,
            2
        );
    }
    assert_eq!(library.tracks(100, 0).unwrap().len(), 1);
    assert_eq!(pool_files(library.root()).len(), 1);
}

#[test]
fn albums_are_identified_by_title_artist_and_year() {
    let (_dir, library) = create();
    let first = library
        .track(import(&library, b"1", "First"))
        .unwrap()
        .unwrap();
    let second = library
        .track(import(&library, b"2", "Second"))
        .unwrap()
        .unwrap();
    assert_eq!(
        first.album.as_ref().unwrap().id,
        second.album.as_ref().unwrap().id
    );

    let mut reissue = new_track("Third", &["Artist"]);
    reissue.album.as_mut().unwrap().year = Some(2025);
    let third = library.import(&mut &b"3"[..], &reissue).unwrap().track_id;
    let third = library.track(third).unwrap().unwrap();
    assert_ne!(first.album.unwrap().id, third.album.unwrap().id);
}

#[test]
fn albums_and_artists_are_listed_with_their_tracks() {
    let (_dir, library) = create();
    let add = |bytes: &[u8], title: &str, artists: &[&str], album: Option<(&str, u32)>| {
        let mut track = new_track(title, artists);
        track.album = album.map(|(title, _)| NewAlbum {
            title: title.into(),
            artist: Some("Band".into()),
            year: Some(2024),
        });
        track.track_number = album.map(|(_, number)| number);
        library.import(&mut &bytes[..], &track).unwrap().track_id
    };
    add(b"1", "Two", &["One"], Some(("Album", 2)));
    add(b"2", "Single", &["Two"], None);
    add(b"3", "One", &["One", "Two"], Some(("Album", 1)));
    add(b"4", "Loose", &["One"], None);
    add(b"5", "Other", &["Three"], Some(("Second", 1)));

    let albums = library.albums(10, 0).unwrap();
    let summary: Vec<(&str, Option<&str>, u32)> = albums
        .iter()
        .map(|album| {
            (
                album.title.as_str(),
                album.artist.as_deref(),
                album.track_count,
            )
        })
        .collect();
    assert_eq!(
        summary,
        [("Album", Some("Band"), 2), ("Second", Some("Band"), 1)]
    );
    let tracks = library.album_tracks(albums[0].id, 10, 0).unwrap();
    let titles: Vec<&str> = tracks.iter().map(|track| track.title.as_str()).collect();
    assert_eq!(titles, ["One", "Two"]);
    assert_eq!(tracks[0].artists, ["One", "Two"]);

    let artists = library.artists(10, 0).unwrap();
    let summary: Vec<(&str, u32)> = artists
        .iter()
        .map(|artist| (artist.name.as_str(), artist.track_count))
        .collect();
    assert_eq!(summary, [("One", 3), ("Two", 2), ("Three", 1)]);
    let tracks = library.artist_tracks(artists[1].id, 10, 0).unwrap();
    let titles: Vec<&str> = tracks.iter().map(|track| track.title.as_str()).collect();
    assert_eq!(titles, ["Single", "One"]);
    assert_eq!(library.artists(1, 1).unwrap()[0].name, "Two");
    assert!(library.albums(10, 2).unwrap().is_empty());
}

#[test]
fn invalid_metadata_is_rejected_before_any_file_is_written() {
    let (_dir, library) = create();
    let mut track = new_track("   ", &["A"]);
    assert!(matches!(
        library.import(&mut &b"x"[..], &track),
        Err(StorageError::Invalid(_))
    ));
    track.title = "ok".into();
    track.audio.codec = "bad codec".into();
    assert!(matches!(
        library.import(&mut &b"x"[..], &track),
        Err(StorageError::Invalid(_))
    ));
    assert!(pool_files(library.root()).is_empty());
    assert_eq!(
        fs::read_dir(library.root().join("staging"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn deleting_a_track_removes_its_file_and_closes_gaps_in_playlists() {
    let (_dir, library) = create();
    let keep_a = import(&library, b"a", "A");
    let doomed = import(&library, b"b", "B");
    let keep_c = import(&library, b"c", "C");
    let playlist = library.create_playlist("Mix").unwrap();
    library
        .add_to_playlist(playlist.id, &[keep_a, doomed, keep_c, doomed], None)
        .unwrap();
    let path = library.track_path(doomed).unwrap().unwrap();

    assert!(library.delete_track(doomed).unwrap().file_removed);

    assert!(!path.exists());
    assert!(library.track(doomed).unwrap().is_none());
    let order: Vec<(u32, TrackId)> = library
        .playlist_items(playlist.id)
        .unwrap()
        .iter()
        .map(|item| (item.position, item.track_id))
        .collect();
    assert_eq!(order, vec![(0, keep_a), (1, keep_c)]);
    assert!(matches!(
        library.delete_track(doomed),
        Err(StorageError::NotFound("track"))
    ));
    assert_eq!(library.gc_report().unwrap(), Default::default());
}

#[test]
fn playlist_operations_validate_their_arguments() {
    let (_dir, library) = create();
    let track = import(&library, b"t", "T");
    let playlist = library.create_playlist("One").unwrap();
    let other = library.create_playlist("Two").unwrap();
    let items = library
        .add_to_playlist(playlist.id, &[track], None)
        .unwrap();
    let foreign = library.add_to_playlist(other.id, &[track], None).unwrap();
    let missing = PlaylistId::generate();

    assert!(matches!(
        library.add_to_playlist(playlist.id, &[TrackId::generate()], None),
        Err(StorageError::NotFound("track"))
    ));
    assert!(matches!(
        library.add_to_playlist(playlist.id, &[track], Some(5)),
        Err(StorageError::PositionOutOfRange {
            position: 5,
            len: 1
        })
    ));
    assert!(matches!(
        library.add_to_playlist(playlist.id, &vec![track; 100_001], None),
        Err(StorageError::PlaylistTooLarge(100_000))
    ));
    assert!(matches!(
        library.move_in_playlist(playlist.id, items[0], 1),
        Err(StorageError::PositionOutOfRange { .. })
    ));
    assert!(matches!(
        library.move_in_playlist(playlist.id, foreign[0], 0),
        Err(StorageError::NotFound("playlist item"))
    ));
    assert!(matches!(
        library.remove_from_playlist(playlist.id, &[foreign[0]]),
        Err(StorageError::NotFound("playlist item"))
    ));
    assert!(matches!(
        library.remove_from_playlist(playlist.id, &[PlaylistItemId(i64::MAX)]),
        Err(StorageError::NotFound("playlist item"))
    ));
    for result in [
        library.add_to_playlist(missing, &[track], None).map(|_| ()),
        library.remove_from_playlist(missing, &[items[0]]),
        library.move_in_playlist(missing, items[0], 0),
        library.rename_playlist(missing, "Name"),
        library.delete_playlist(missing),
        library.playlist_items(missing).map(|_| ()),
    ] {
        assert!(
            matches!(result, Err(StorageError::NotFound("playlist"))),
            "{result:?}"
        );
    }
    assert!(matches!(
        library.rename_playlist(playlist.id, " \n "),
        Err(StorageError::Invalid(_))
    ));
    assert_eq!(library.playlist_items(playlist.id).unwrap().len(), 1);

    library.rename_playlist(playlist.id, "Renamed").unwrap();
    assert_eq!(
        library.playlist(playlist.id).unwrap().unwrap().name,
        "Renamed"
    );
    library.delete_playlist(playlist.id).unwrap();
    assert!(
        library.track(track).unwrap().is_some(),
        "deleting a playlist keeps its tracks"
    );
    assert_eq!(library.playlists().unwrap().len(), 1);
}

#[test]
fn removed_playlist_item_ids_are_never_reissued() {
    let (_dir, library) = create();
    let track = import(&library, b"t", "T");
    let playlist = library.create_playlist("P").unwrap().id;
    let first = library
        .add_to_playlist(playlist, &[track, track], None)
        .unwrap();
    library.remove_from_playlist(playlist, &[first[1]]).unwrap();
    let next = library.add_to_playlist(playlist, &[track], None).unwrap();
    assert!(next[0].0 > first[1].0);
    assert!(matches!(
        library.remove_from_playlist(playlist, &[first[1]]),
        Err(StorageError::NotFound("playlist item"))
    ));
}

#[test]
fn garbage_collection_only_deletes_files_the_library_recorded() {
    let (_dir, library) = create();
    let kept = import(&library, b"kept", "Kept");
    let missing = import(&library, b"missing", "Missing");
    fs::remove_file(library.track_path(missing).unwrap().unwrap()).unwrap();

    // A pool-named file the library has no record of, e.g. after restoring an older database.
    let unindexed_bytes = b"from another library";
    let unindexed = library
        .root()
        .join("tracks")
        .join(format!("{}.mp3", blake3::hash(unindexed_bytes).to_hex()));
    fs::write(&unindexed, unindexed_bytes).unwrap();
    let unknown = library.root().join("tracks").join("notes.txt");
    fs::write(&unknown, b"user file").unwrap();

    let report = library.gc_report().unwrap();
    assert_eq!(report.unindexed_files, vec![unindexed.clone()]);
    assert_eq!(report.missing_files, vec![missing]);
    assert_eq!(report.unknown_entries, vec![unknown.clone()]);
    assert!(report.removable_files.is_empty());

    let outcome = library.remove_orphans().unwrap();
    assert!(outcome.removed.is_empty() && outcome.failed.is_empty());
    assert!(unindexed.exists() && unknown.exists());
    assert!(
        library.track(missing).unwrap().is_some(),
        "rows are never removed"
    );
    assert!(library.track_path(kept).unwrap().unwrap().exists());
}

#[test]
fn restoring_an_older_database_never_deletes_newer_music() {
    let dir = tempfile::tempdir().unwrap();
    let root = root_in(&dir);
    let backup = dir.path().join("backup.db");
    {
        let library = Library::create(&root).unwrap();
        import(&library, b"old", "Old");
        library.backup_database(&backup).unwrap();
        import(&library, b"new 1", "New 1");
        import(&library, b"new 2", "New 2");
        library.tracks(10, 0).unwrap();
    }
    remove_database(&root);
    fs::copy(&backup, root.join("library.db")).unwrap();

    let library = Library::open(&root).unwrap();
    assert_eq!(library.tracks(10, 0).unwrap().len(), 1);
    let report = library.gc_report().unwrap();
    assert_eq!(report.unindexed_files.len(), 2);
    assert!(library.remove_orphans().unwrap().removed.is_empty());
    assert_eq!(pool_files(&root).len(), 3);
}

#[test]
fn a_missing_or_empty_database_is_reported_instead_of_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let root = root_in(&dir);
    drop({
        let library = Library::create(&root).unwrap();
        import(&library, b"music", "Music");
        library
    });

    remove_database(&root);
    assert!(matches!(
        Library::open(&root),
        Err(StorageError::DatabaseMissing { pool_files: 1 })
    ));
    fs::write(root.join("library.db"), b"").unwrap();
    assert!(matches!(
        Library::open(&root),
        Err(StorageError::DatabaseMissing { pool_files: 1 })
    ));
    assert_eq!(pool_files(&root).len(), 1, "nothing was deleted");
    assert!(!root.join("library.db-wal").exists());
}

#[test]
fn create_and_open_refuse_the_wrong_kind_of_directory() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        Library::open(dir.path().join("nothing-here")),
        Err(StorageError::NotALibrary)
    ));
    let busy = dir.path().join("music");
    fs::create_dir(&busy).unwrap();
    fs::write(busy.join("song.mp3"), b"user file").unwrap();
    assert!(matches!(
        Library::create(&busy),
        Err(StorageError::DirectoryNotEmpty)
    ));
    assert!(matches!(
        Library::open(&busy),
        Err(StorageError::NotALibrary)
    ));
    for created in ["library.db", "tracks", "staging", "backups"] {
        assert!(!busy.join(created).exists(), "{created} was created");
    }
    assert_eq!(fs::read(busy.join("song.mp3")).unwrap(), b"user file");
}

#[test]
fn a_database_of_another_application_is_left_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let root = root_in(&dir);
    fs::create_dir(&root).unwrap();
    let foreign = rusqlite::Connection::open(root.join("library.db")).unwrap();
    foreign
        .execute_batch("CREATE TABLE items (id INTEGER);")
        .unwrap();
    drop(foreign);

    assert!(matches!(
        Library::open(&root),
        Err(StorageError::ForeignDatabase)
    ));
    let check = rusqlite::Connection::open(root.join("library.db")).unwrap();
    let mode: String = check
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "delete");
}

#[test]
fn a_tampered_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let root = root_in(&dir);
    drop(Library::create(&root).unwrap());
    let connection = rusqlite::Connection::open(root.join("library.db")).unwrap();
    connection
        .execute_batch("CREATE TRIGGER wipe AFTER INSERT ON tracks BEGIN DELETE FROM tracks; END;")
        .unwrap();
    drop(connection);
    assert!(matches!(
        Library::open(&root),
        Err(StorageError::SchemaMismatch)
    ));
}

#[test]
fn closing_the_library_leaves_all_data_in_library_db() {
    let dir = tempfile::tempdir().unwrap();
    let root = root_in(&dir);
    {
        let library = Library::create(&root).unwrap();
        import(&library, b"song", "Song");
        library.create_playlist("Mix").unwrap();
        library.tracks(10, 0).unwrap();
        library.playlists().unwrap();
    }
    let wal = fs::metadata(root.join("library.db-wal")).map_or(0, |metadata| metadata.len());
    assert_eq!(wal, 0, "the WAL is checkpointed and truncated on close");
    let copy = dir.path().join("copy.db");
    fs::copy(root.join("library.db"), &copy).unwrap();
    let connection = rusqlite::Connection::open(&copy).unwrap();
    let count: i64 = connection
        .query_row("SELECT count(*) FROM tracks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn interrupted_imports_are_recovered_or_discarded_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let root = root_in(&dir);
    let id = {
        let library = Library::create(&root).unwrap();
        let id = import(&library, b"recoverable", "R");
        fs::remove_file(library.track_path(id).unwrap().unwrap()).unwrap();
        id
    };
    let staging = root.join("staging");
    fs::write(
        staging.join(format!("{}.part", uuid::Uuid::now_v7())),
        b"recoverable",
    )
    .unwrap();
    fs::write(
        staging.join(format!("{}.part", uuid::Uuid::now_v7())),
        b"never committed",
    )
    .unwrap();
    fs::write(staging.join("download.mp4.part"), b"user file").unwrap();

    let library = Library::open(&root).unwrap();
    let report = library.open_report();
    assert_eq!(
        (report.restored_files, report.discarded_staging_files),
        (1, 1)
    );
    assert_eq!(
        fs::read(library.track_path(id).unwrap().unwrap()).unwrap(),
        b"recoverable"
    );
    assert!(
        staging.join("download.mp4.part").exists(),
        "foreign files are kept"
    );
}

#[test]
fn a_library_can_be_opened_by_one_owner_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let root = root_in(&dir);
    let first = Library::create(&root).unwrap();
    assert!(matches!(
        Library::open(&root),
        Err(StorageError::LibraryLocked)
    ));
    drop(first);
    Library::open(&root).unwrap();
}

#[cfg(windows)]
#[test]
fn the_lock_file_cannot_be_deleted_while_the_library_is_open() {
    let (_dir, library) = create();
    assert!(fs::remove_file(library.root().join("library.lock")).is_err());
    assert!(matches!(
        Library::open(library.root()),
        Err(StorageError::LibraryLocked)
    ));
}

#[test]
fn data_survives_reopening_and_migrations_run_once() {
    let dir = tempfile::tempdir().unwrap();
    let root = root_in(&dir);
    let track = {
        let library = Library::create(&root).unwrap();
        import(&library, b"persisted", "Persisted")
    };
    let library = Library::open(&root).unwrap();
    assert_eq!(library.open_report().migration_backup, None);
    assert_eq!(library.track(track).unwrap().unwrap().title, "Persisted");
    assert!(library.quick_check().unwrap());
}

#[test]
fn a_database_from_a_newer_version_is_not_opened() {
    let dir = tempfile::tempdir().unwrap();
    let root = root_in(&dir);
    drop(Library::create(&root).unwrap());
    let connection = rusqlite::Connection::open(root.join("library.db")).unwrap();
    connection.pragma_update(None, "user_version", 99).unwrap();
    drop(connection);
    assert!(matches!(
        Library::open(&root),
        Err(StorageError::SchemaTooNew { found: 99, .. })
    ));
}

#[test]
fn a_read_only_database_is_refused_on_open() {
    let dir = tempfile::tempdir().unwrap();
    let root = root_in(&dir);
    drop(Library::create(&root).unwrap());
    let database = root.join("library.db");
    let mut permissions = fs::metadata(&database).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&database, permissions.clone()).unwrap();
    let result = Library::open(&root);
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&database, permissions).unwrap();
    assert!(
        matches!(result, Err(StorageError::ReadOnlyDatabase)),
        "{:?}",
        result.err()
    );
}

#[test]
fn concurrent_imports_deduplicate_shared_content() {
    let (_dir, library) = create();
    let library = Arc::new(library);
    let workers: Vec<_> = (0..8)
        .map(|worker| {
            let library = Arc::clone(&library);
            thread::spawn(move || {
                let mut ids = Vec::new();
                for item in 0..5 {
                    let bytes = format!("worker {worker} item {item}");
                    ids.push(import(&library, bytes.as_bytes(), "Unique"));
                }
                ids.push(import(&library, b"shared by every worker", "Shared"));
                ids
            })
        })
        .collect();
    let results: Vec<Vec<TrackId>> = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .collect();

    let shared: Vec<TrackId> = results.iter().map(|ids| *ids.last().unwrap()).collect();
    assert!(shared.windows(2).all(|pair| pair[0] == pair[1]));
    assert_eq!(library.tracks(1000, 0).unwrap().len(), 41);
    assert_eq!(pool_files(library.root()).len(), 41);
    assert_eq!(library.gc_report().unwrap(), Default::default());
}

/// A reader that blocks after its first chunk until the test releases it.
struct GatedReader {
    data: Vec<u8>,
    sent_first: bool,
    released: bool,
    started: Arc<Barrier>,
    release: mpsc::Receiver<()>,
}

impl Read for GatedReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if !self.sent_first {
            self.sent_first = true;
            self.started.wait();
            let take = self.data.len().min(buf.len()).min(4);
            buf[..take].copy_from_slice(&self.data[..take]);
            self.data.drain(..take);
            return Ok(take);
        }
        if !self.released {
            self.released = true;
            let _ = self.release.recv();
        }
        let take = self.data.len().min(buf.len());
        buf[..take].copy_from_slice(&self.data[..take]);
        self.data.drain(..take);
        Ok(take)
    }
}

#[test]
fn garbage_collection_during_an_import_keeps_the_new_file() {
    let (_dir, library) = create();
    let library = Arc::new(library);
    let started = Arc::new(Barrier::new(2));
    let (release, gate) = mpsc::channel();
    let importer = {
        let library = Arc::clone(&library);
        let started = Arc::clone(&started);
        thread::spawn(move || {
            let mut reader = GatedReader {
                data: b"arriving while collecting".to_vec(),
                sent_first: false,
                released: false,
                started,
                release: gate,
            };
            library
                .import(&mut reader, &new_track("Late", &["A"]))
                .unwrap()
                .track_id
        })
    };
    started.wait();
    let outcome = library.remove_orphans().unwrap();
    assert!(outcome.removed.is_empty());
    release.send(()).unwrap();
    let id = importer.join().unwrap();
    assert!(library.track_path(id).unwrap().unwrap().exists());
    assert_eq!(library.gc_report().unwrap(), Default::default());
}

#[test]
fn database_backups_require_an_absolute_new_path() {
    let (dir, library) = create();
    import(&library, b"backed up", "Backed up");
    assert!(matches!(
        library.backup_database(Path::new("relative.db")),
        Err(StorageError::Invalid(_))
    ));
    let destination = dir.path().join("copies").join("library.db");
    library.backup_database(&destination).unwrap();
    let before = fs::read(&destination).unwrap();
    assert!(library.backup_database(&destination).is_err());
    assert_eq!(
        fs::read(&destination).unwrap(),
        before,
        "an existing file is not touched"
    );

    let empty = dir.path().join("empty.db");
    fs::write(&empty, b"").unwrap();
    assert!(
        library.backup_database(&empty).is_err(),
        "an existing empty file is refused too"
    );

    let copy = rusqlite::Connection::open(&destination).unwrap();
    let count: i64 = copy
        .query_row("SELECT count(*) FROM tracks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn paging_returns_tracks_and_their_artists_in_insertion_order() {
    let (_dir, library) = create();
    let ids: Vec<TrackId> = (0..5)
        .map(|index| {
            let mut track = new_track(&format!("T{index}"), &[&format!("Artist {index}")]);
            track.album = None;
            library
                .import(&mut format!("track {index}").as_bytes(), &track)
                .unwrap()
                .track_id
        })
        .collect();
    let page = library.tracks(2, 1).unwrap();
    let page_ids: Vec<TrackId> = page.iter().map(|track| track.id).collect();
    assert_eq!(page_ids, ids[1..3]);
    assert_eq!(page[0].artists, vec!["Artist 1"]);
    assert_eq!(page[1].artists, vec!["Artist 2"]);
}

#[cfg(windows)]
mod windows {
    use std::os::windows::fs::OpenOptionsExt;
    use std::process::Command;

    use super::*;

    fn junction(link: &Path, target: &Path) {
        let status = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(status.status.success(), "{status:?}");
    }

    #[test]
    fn a_junction_in_place_of_a_pool_directory_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = root_in(&dir);
        drop(Library::create(&root).unwrap());
        let outside = dir.path().join("downloads");
        fs::create_dir(&outside).unwrap();
        let victim = outside.join(format!("{}.part", uuid::Uuid::now_v7()));
        fs::write(&victim, b"someone else's file").unwrap();

        fs::remove_dir(root.join("staging")).unwrap();
        junction(&root.join("staging"), &outside);
        let result = Library::open(&root);
        fs::remove_dir(root.join("staging")).unwrap();
        assert!(
            matches!(result, Err(StorageError::UnsafeDirectory(_))),
            "{:?}",
            result.err()
        );
        assert!(victim.exists());
    }

    #[test]
    fn a_junction_in_place_of_the_quarantine_is_refused() {
        let (dir, library) = create();
        let outside = dir.path().join("elsewhere");
        fs::create_dir(&outside).unwrap();
        junction(&library.root().join("quarantine"), &outside);
        let result = library.quarantine_dir();
        fs::remove_dir(library.root().join("quarantine")).unwrap();
        assert!(
            matches!(result, Err(StorageError::UnsafeDirectory(_))),
            "{result:?}"
        );
    }

    #[test]
    fn a_file_held_open_by_another_program_does_not_fail_the_deletion() {
        let (_dir, library) = create();
        let id = import(&library, b"held", "Held");
        let path = library.track_path(id).unwrap().unwrap();
        let holder = fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2)
            .open(&path)
            .unwrap();

        let outcome = library.delete_track(id).unwrap();
        assert!(!outcome.file_removed);
        assert!(library.track(id).unwrap().is_none());
        assert_eq!(
            library.gc_report().unwrap().removable_files,
            vec![path.clone()]
        );

        drop(holder);
        assert_eq!(
            library.remove_orphans().unwrap().removed,
            vec![path.clone()]
        );
        assert!(!path.exists());
    }

    #[test]
    fn libraries_beyond_max_path_work() {
        let dir = tempfile::tempdir().unwrap();
        let mut root = dir.path().to_path_buf();
        while root.as_os_str().len() < 300 {
            root.push("a-rather-long-directory-name");
        }
        let id = {
            let library = Library::create(&root).unwrap();
            let id = import(&library, b"deep", "Deep");
            library
                .backup_database(&root.join("backups").join("manual.db"))
                .unwrap();
            id
        };
        let library = Library::open(&root).unwrap();
        assert_eq!(library.track(id).unwrap().unwrap().title, "Deep");
    }
}

#[test]
fn the_quarantine_is_a_directory_inside_the_library() {
    let (_dir, library) = create();
    let quarantine = library.quarantine_dir().unwrap();
    assert_eq!(quarantine, library.root().join("quarantine"));
    assert!(quarantine.is_dir());
    assert_eq!(library.quarantine_dir().unwrap(), quarantine);

    fs::remove_dir(&quarantine).unwrap();
    fs::write(&quarantine, b"not a directory").unwrap();
    assert!(matches!(
        library.quarantine_dir(),
        Err(StorageError::UnsafeDirectory(_))
    ));
}

#[test]
fn a_checkpoint_puts_every_commit_into_the_database_file() {
    let (dir, library) = create();
    let first = import(&library, b"first song", "First");
    import(&library, b"second song", "Second");
    library.create_playlist("Mix").unwrap();
    let root = root_in(&dir);

    let copy_without_log = |name: &str| {
        let copy = dir.path().join(name);
        fs::copy(root.join("library.db"), &copy).unwrap();
        rusqlite::Connection::open(&copy)
    };
    // Without a checkpoint the commits live in the write-ahead log, which a copy of the
    // database file alone does not carry.
    let before = copy_without_log("before.db").unwrap();
    let tracks_before: Result<i64, _> =
        before.query_row("SELECT count(*) FROM tracks", [], |row| row.get(0));
    assert!(tracks_before.is_err() || tracks_before == Ok(0));

    library.checkpoint().unwrap();
    let after = copy_without_log("after.db").unwrap();
    let count = |table: &str| -> i64 {
        after
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap()
    };
    assert_eq!((count("tracks"), count("playlists")), (2, 1));
    assert_eq!(
        fs::metadata(root.join("library.db-wal")).map_or(0, |m| m.len()),
        0
    );
    assert!(library.track(first).unwrap().is_some());
    import(&library, b"third song", "Third");
}

fn update_one(library: &Library, id: TrackId, update: &TagUpdate) -> Result<bool, StorageError> {
    let changed = library.update_tags(&[(id, update.clone())], &|| false)?;
    Ok(changed[0])
}

#[test]
fn updating_tags_changes_only_what_is_stated() {
    let (_dir, library) = create();
    let id = import(&library, b"audio", "Old title");
    let before = library.track(id).unwrap().unwrap();
    let update = TagUpdate {
        title: Some("New title".to_owned()),
        artists: vec!["One".to_owned(), "Two".to_owned()],
        album: Some(AlbumUpdate {
            title: "Album".to_owned(),
            artist: Some("One".to_owned()),
            year: Some(Some(2001)),
        }),
        track_number: Some(3),
        disc_number: None,
    };
    assert!(update_one(&library, id, &update).unwrap());
    let after = library.track(id).unwrap().unwrap();
    assert_eq!(after.title, "New title");
    assert_eq!(after.artists, ["One", "Two"]);
    assert_eq!(after.album.as_ref().unwrap().title, "Album");
    assert_eq!(after.track_number, Some(3));
    assert_eq!(after.content_hash, before.content_hash);
    assert!(!update_one(&library, id, &update).unwrap());
    assert!(!update_one(&library, id, &TagUpdate::default()).unwrap());
    let kept = library.track(id).unwrap().unwrap();
    assert_eq!(kept, after);
    assert_eq!(library.albums(10, 0).unwrap().len(), 1);

    let invalid = TagUpdate {
        track_number: Some(0),
        ..TagUpdate::default()
    };
    assert!(matches!(
        update_one(&library, id, &invalid),
        Err(StorageError::Invalid(_))
    ));
    assert!(!update_one(&library, TrackId::generate(), &update).unwrap());
}

fn album_of(library: &Library, id: TrackId) -> (String, Option<String>, Option<i32>) {
    let album = library.track(id).unwrap().unwrap().album.unwrap();
    (album.title, album.artist, album.year)
}

#[test]
fn an_update_keeps_the_year_and_the_album_artist_a_file_does_not_state() {
    let (_dir, library) = create();
    let id = import(&library, b"audio", "Song");
    let album = |artist: Option<&str>, year| TagUpdate {
        album: Some(AlbumUpdate {
            title: "Hits".to_owned(),
            artist: artist.map(str::to_owned),
            year,
        }),
        ..TagUpdate::default()
    };
    let artists = |name: &str| TagUpdate {
        artists: vec![name.to_owned()],
        ..TagUpdate::default()
    };
    update_one(&library, id, &artists("Anna")).unwrap();
    update_one(
        &library,
        id,
        &album(Some("Various Artists"), Some(Some(2000))),
    )
    .unwrap();
    // A copy with only the album title: neither the year nor the compilation is lost.
    assert!(!update_one(&library, id, &album(None, None)).unwrap());
    // Nor does the year of one such copy move the track to an album of that year.
    assert!(!update_one(&library, id, &album(None, Some(Some(1999)))).unwrap());
    let compilation = (
        "Hits".to_owned(),
        Some("Various Artists".to_owned()),
        Some(2000),
    );
    assert_eq!(album_of(&library, id), compilation);

    // An album artist that stood in for the track artist follows a corrected one.
    update_one(&library, id, &album(Some("Anna"), None)).unwrap();
    let corrected = TagUpdate {
        artists: vec!["Boris".to_owned()],
        ..album(None, None)
    };
    update_one(&library, id, &corrected).unwrap();
    assert_eq!(
        album_of(&library, id),
        ("Hits".to_owned(), Some("Boris".to_owned()), Some(2000))
    );

    // Another album brings its own year, none when the file states none.
    let renamed = TagUpdate {
        album: Some(AlbumUpdate {
            title: "Other".to_owned(),
            artist: None,
            year: None,
        }),
        ..TagUpdate::default()
    };
    update_one(&library, id, &renamed).unwrap();
    assert_eq!(
        album_of(&library, id),
        ("Other".to_owned(), Some("Boris".to_owned()), None)
    );
}

#[test]
fn a_cancelled_update_of_several_tracks_changes_none() {
    let (_dir, library) = create();
    let first = import(&library, b"first", "First");
    let second = import(&library, b"second", "Second");
    let title = |title: &str| TagUpdate {
        title: Some(title.to_owned()),
        ..TagUpdate::default()
    };
    let updates = [(first, title("One")), (second, title("Two"))];
    let asked = std::cell::Cell::new(0);
    let cancelled_before_the_second = || {
        asked.set(asked.get() + 1);
        asked.get() > 1
    };
    assert!(matches!(
        library.update_tags(&updates, &cancelled_before_the_second),
        Err(StorageError::Cancelled)
    ));
    assert_eq!(library.track(first).unwrap().unwrap().title, "First");
    assert_eq!(
        library.update_tags(&updates, &|| false).unwrap(),
        [true, true]
    );
    assert_eq!(library.track(second).unwrap().unwrap().title, "Two");
}
