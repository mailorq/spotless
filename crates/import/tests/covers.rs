// SPDX-License-Identifier: GPL-3.0-or-later
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{Setup, setup};
use spotless_core::{ContentHash, PlaylistId, Track};
use spotless_import::{CoverError, ImportReport, Stop, choose_playlist_cover, import};
use spotless_ingest::{IngestError, Rejection, StorageMode};
use spotless_sidecar::Cancel;
use spotless_storage::{StorageError, content_hash};

fn ffmpeg(setup: &Setup, args: &[&str]) {
    let program = format!("ffmpeg{}", std::env::consts::EXE_SUFFIX);
    let mut command = Command::new(setup.tools.join(program));
    let status = command.args(["-v", "error", "-y"]).args(args).status();
    assert!(status.unwrap().success(), "{args:?}");
}

fn picture(setup: &Setup, name: &str, color: &str) -> PathBuf {
    let path = setup.dir.path().join(name);
    let source = format!("color=c={color}:s=200x200");
    let target = path.to_str().unwrap();
    ffmpeg(
        setup,
        &["-f", "lavfi", "-i", &source, "-frames:v", "1", target],
    );
    path
}

/// Writes a tone of `frequency` on the album "Album", with `picture` as its cover.
fn song(setup: &Setup, relative: &str, frequency: u32, picture: Option<&Path>) {
    let path = setup.music.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let source = format!("sine=frequency={frequency}:duration=3");
    let mut args = vec!["-f", "lavfi", "-i", &source];
    if let Some(picture) = picture {
        args.extend([
            "-i",
            picture.to_str().unwrap(),
            "-map",
            "0:a",
            "-map",
            "1:v",
        ]);
        args.extend(["-c:v", "copy", "-disposition:v", "attached_pic"]);
    }
    args.extend(["-c:a", "libmp3lame", "-metadata", "artist=Band"]);
    args.extend(["-metadata", "album=Album", path.to_str().unwrap()]);
    ffmpeg(setup, &args);
}

fn run(setup: &Setup) -> ImportReport {
    let report = setup.run(&setup.scan(), &Cancel::new());
    assert!(setup.quarantine_is_empty());
    report
}

fn tracks(setup: &Setup) -> Vec<Track> {
    setup.library.tracks(100, 0).unwrap()
}

/// The covers whose files are in the library.
fn stored(setup: &Setup) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(setup.library.root().join("covers"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn files_of(covers: &[ContentHash]) -> Vec<String> {
    let mut names: Vec<String> = covers
        .iter()
        .map(ContentHash::to_hex)
        .flat_map(|cover| [format!("{cover}.jpg"), format!("{cover}-small.jpg")])
        .collect();
    names.sort();
    names
}

#[test]
fn the_picture_an_album_repeats_becomes_one_cover() {
    let Some(setup) = setup() else { return };
    let red = picture(&setup, "red.png", "red");
    for number in 1..=6 {
        song(
            &setup,
            &format!("{number}.mp3"),
            300 + 50 * number,
            Some(&red),
        );
    }
    let report = run(&setup);
    assert_eq!(report.progress.imported, 6);
    let cover = content_hash(&red).unwrap();
    assert!(
        tracks(&setup)
            .iter()
            .all(|track| track.cover == Some(cover))
    );
    assert_eq!(setup.library.albums(10, 0).unwrap()[0].cover, Some(cover));
    assert_eq!(stored(&setup), files_of(&[cover]));
}

#[test]
fn importing_again_gives_covers_to_tracks_that_had_none() {
    let Some(setup) = setup() else { return };
    let [red, blue] = ["red", "blue"].map(|color| picture(&setup, &format!("{color}.png"), color));
    let [red_cover, blue_cover] = [&red, &blue].map(|picture| content_hash(picture).unwrap());
    let import_with = |picture: Option<&Path>| {
        song(&setup, "one.mp3", 440, picture);
        song(&setup, "two.mp3", 550, picture);
        let progress = run(&setup).progress;
        let mut covers: Vec<_> = tracks(&setup).iter().map(|track| track.cover).collect();
        covers.dedup();
        (progress.duplicates, progress.updated, covers)
    };
    assert_eq!(import_with(None), (0, 0, vec![None]));
    assert_eq!(import_with(Some(&red)), (2, 2, vec![Some(red_cover)]));
    assert_eq!(import_with(Some(&red)), (2, 0, vec![Some(red_cover)]));
    // A file that lost its picture leaves the stored one.
    assert_eq!(import_with(None), (2, 0, vec![Some(red_cover)]));
    assert_eq!(import_with(Some(&blue)), (2, 2, vec![Some(blue_cover)]));
    assert_eq!(stored(&setup), files_of(&[blue_cover]));

    // Files that went missing or were cut come back with the next import.
    let covers = setup.library.root().join("covers");
    fs::remove_dir_all(&covers).unwrap();
    assert_eq!(import_with(Some(&blue)), (2, 0, vec![Some(blue_cover)]));
    assert_eq!(stored(&setup), files_of(&[blue_cover]));
    let small = covers.join(format!("{}-small.jpg", blue_cover.to_hex()));
    let whole = fs::read(&small).unwrap();
    fs::write(&small, &whole[..100]).unwrap();
    assert_eq!(import_with(Some(&blue)), (2, 0, vec![Some(blue_cover)]));
    assert!(fs::read(&small).unwrap() == whole);
}

#[test]
fn a_cover_the_library_cannot_take_is_reported_and_costs_no_track() {
    let Some(setup) = setup() else { return };
    let red = picture(&setup, "red.png", "red");
    song(&setup, "one.mp3", 440, Some(&red));
    let covers = setup.library.root().join("covers");
    fs::remove_dir_all(&covers).unwrap();
    fs::write(&covers, b"").unwrap();
    let report = run(&setup);
    assert_eq!((report.progress.imported, report.progress.failed), (1, 0));
    assert_eq!(tracks(&setup)[0].cover, None);
    assert!(
        matches!(report.cover_failure, Some(CoverError::Storage(_))),
        "{:?}",
        report.cover_failure
    );
}

#[test]
fn copies_with_other_pictures_take_that_of_the_first_file() {
    let Some(setup) = setup() else { return };
    let [red, blue] = ["red", "blue"].map(|color| picture(&setup, &format!("{color}.png"), color));
    song(&setup, "a/song.mp3", 440, Some(&red));
    song(&setup, "b/song.mp3", 440, Some(&blue));
    let progress = run(&setup).progress;
    assert_eq!((progress.imported, progress.duplicates), (1, 1));
    let cover = content_hash(&red).unwrap();
    assert_eq!(tracks(&setup)[0].cover, Some(cover));
    assert_eq!(stored(&setup), files_of(&[cover]));
}

#[test]
fn an_import_that_stops_leaves_no_cover_without_a_track() {
    let Some(setup) = setup() else { return };
    let red = picture(&setup, "red.png", "red");
    song(&setup, "one.mp3", 440, None);
    song(&setup, "two.mp3", 550, None);
    run(&setup);
    song(&setup, "one.mp3", 440, Some(&red));
    song(&setup, "two.mp3", 550, Some(&red));
    let cancel = Cancel::new();
    let report = import(
        &setup.scan().candidates,
        &setup.ingest,
        &setup.library,
        StorageMode::Original,
        1,
        &cancel,
        &|_| cancel.cancel(),
    );
    assert_eq!(report.stopped, Some(Stop::Cancelled));
    assert_eq!(report.progress.duplicates, 1);
    assert_eq!(stored(&setup), [""; 0]);
    assert_eq!(tracks(&setup)[0].cover, None);
}

#[test]
fn a_file_whose_picture_cannot_be_read_is_imported_without_a_cover() {
    let Some(setup) = setup() else { return };
    let red = picture(&setup, "red.png", "red");
    song(&setup, "song.mp3", 440, Some(&red));
    let path = setup.music.join("song.mp3");
    let mut bytes = fs::read(&path).unwrap();
    let data = bytes.windows(4).position(|part| part == b"IDAT").unwrap();
    bytes[data + 4..data + 24].fill(0xAA);
    fs::write(&path, bytes).unwrap();
    assert_eq!(run(&setup).progress.imported, 1);
    assert_eq!(tracks(&setup)[0].cover, None);
    assert_eq!(stored(&setup), [""; 0]);
}

#[test]
fn a_playlist_gets_the_picture_the_user_picked() {
    let Some(setup) = setup() else { return };
    let library = &setup.library;
    let choose = |playlist, source: &Path| {
        choose_playlist_cover(playlist, source, &setup.ingest, library, &Cancel::new())
    };
    let [red, blue] = ["red", "blue"].map(|color| picture(&setup, &format!("{color}.jpg"), color));
    let original = fs::read(&red).unwrap();
    let playlist = library.create_playlist("Mix", &[]).unwrap().id;

    let changed = choose(playlist, &red).unwrap();
    let cover = content_hash(&red).unwrap();
    assert_eq!((changed.cover, changed.own_cover), (Some(cover), true));
    assert_eq!(fs::read(&red).unwrap(), original);
    let cover = content_hash(&blue).unwrap();
    assert_eq!(choose(playlist, &blue).unwrap().cover, Some(cover));
    assert_eq!(stored(&setup), files_of(&[cover]));

    let text = setup.dir.path().join("text.jpg");
    fs::write(&text, b"not a picture").unwrap();
    assert!(matches!(
        choose(playlist, &text),
        Err(CoverError::Ingest(IngestError::Rejected(
            Rejection::UnknownFormat
        )))
    ));
    assert!(matches!(
        choose(PlaylistId::generate(), &red),
        Err(CoverError::Storage(StorageError::NotFound("playlist")))
    ));
    assert_eq!(library.playlists(10, 0).unwrap()[0].cover, Some(cover));
    assert_eq!(stored(&setup), files_of(&[cover]));
    assert!(setup.quarantine_is_empty());
}

#[test]
fn a_cover_that_is_stored_halfway_is_taken_back() {
    let Some(setup) = setup() else { return };
    let red = picture(&setup, "red.png", "red");
    let hash = content_hash(&red).unwrap();
    let playlist = setup.library.create_playlist("Mix", &[]).unwrap().id;
    // A folder in the place of the second file stops the storing after the first.
    let blocked = format!("{}.jpg", hash.to_hex());
    fs::create_dir(setup.library.root().join("covers").join(&blocked)).unwrap();

    let chosen = choose_playlist_cover(
        playlist,
        &red,
        &setup.ingest,
        &setup.library,
        &Cancel::new(),
    );
    assert!(matches!(chosen, Err(CoverError::Storage(_))), "{chosen:?}");
    assert_eq!(stored(&setup), [blocked]);
    assert!(setup.quarantine_is_empty());
}

#[test]
fn a_cover_an_import_uses_outlives_the_playlist_that_had_it() {
    let Some(setup) = setup() else { return };
    let library = &setup.library;
    let red = picture(&setup, "red.png", "red");
    song(&setup, "one.mp3", 440, None);
    song(&setup, "two.mp3", 550, None);
    run(&setup);
    let playlist = library.create_playlist("Mix", &[]).unwrap().id;
    choose_playlist_cover(playlist, &red, &setup.ingest, library, &Cancel::new()).unwrap();
    song(&setup, "one.mp3", 440, Some(&red));
    song(&setup, "two.mp3", 550, Some(&red));
    let report = import(
        &setup.scan().candidates,
        &setup.ingest,
        library,
        StorageMode::Original,
        1,
        &Cancel::new(),
        &|_| {
            library.set_playlist_cover(playlist, None).unwrap();
        },
    );
    assert_eq!(report.progress.updated, 2);
    let cover = content_hash(&red).unwrap();
    assert!(
        tracks(&setup)
            .iter()
            .all(|track| track.cover == Some(cover))
    );
    assert_eq!(stored(&setup), files_of(&[cover]));
}
