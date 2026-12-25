// SPDX-License-Identifier: GPL-3.0-or-later
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use common::setup;
use spotless_import::{Failure, Progress, Stop, folder_playlist, import};
use spotless_ingest::{IngestError, Rejection, StorageMode};
use spotless_sidecar::Cancel;

fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>, SystemTime)> {
    let mut files: Vec<_> = walk(root)
        .into_iter()
        .map(|path| {
            let modified = fs::metadata(&path).unwrap().modified().unwrap();
            (path.clone(), fs::read(&path).unwrap(), modified)
        })
        .collect();
    files.sort();
    files
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}

#[test]
fn a_folder_is_imported_with_its_tags_and_a_report() {
    let Some(setup) = setup() else { return };
    setup.tone(
        "Band/Disc/01 Song.mp3",
        &[
            "-c:a",
            "libmp3lame",
            "-metadata",
            "title=Song",
            "-metadata",
            "artist=One;Two",
            "-metadata",
            "album=Disc",
            "-metadata",
            "date=2004",
            "-metadata",
            "track=1/9",
        ],
    );
    let untagged = setup.tone("loose/Untagged Name.flac", &["-c:a", "flac"]);
    fs::copy(&untagged, setup.music.join("loose/copy.flac")).unwrap();
    let mut cut = fs::read(&untagged).unwrap();
    cut.truncate(cut.len() / 2);
    fs::write(setup.music.join("broken.flac"), cut).unwrap();
    fs::write(setup.music.join("notes.txt"), "not audio").unwrap();
    let before = snapshot(&setup.music);

    let scan = setup.scan();
    assert_eq!(scan.candidates.len(), 4);
    assert_eq!(scan.not_audio, 1);
    let calls = Mutex::new(Vec::<Progress>::new());
    let report = import(
        &scan.candidates,
        &setup.ingest,
        &setup.library,
        StorageMode::Original,
        4,
        &Cancel::new(),
        &|progress| calls.lock().unwrap().push(progress),
    );
    assert_eq!(report.stopped, None);
    assert_eq!(
        (
            report.progress.imported,
            report.progress.duplicates,
            report.progress.refused
        ),
        (2, 1, 1)
    );
    assert_eq!(
        report.refused,
        [(PathBuf::from("broken.flac"), Rejection::Truncated)]
    );
    assert!(report.failed.is_empty());
    assert_eq!(calls.lock().unwrap().last(), Some(&report.progress));

    let tracks = setup.library.tracks(10, 0).unwrap();
    assert_eq!(tracks.len(), 2);
    let song = tracks.iter().find(|track| track.title == "Song").unwrap();
    assert_eq!(song.artists, ["One", "Two"]);
    assert_eq!(song.track_number, Some(1));
    // Both untagged files hold the same audio; whichever is imported first names the track.
    assert!(
        tracks
            .iter()
            .any(|track| track.title == "Untagged Name" || track.title == "copy")
    );

    assert_eq!(snapshot(&setup.music), before);
    assert!(setup.quarantine_is_empty());

    // The same folder again: nothing new, nothing refused anew.
    let again = setup.run(&setup.scan(), &Cancel::new());
    assert_eq!((again.progress.imported, again.progress.duplicates), (0, 3));
    assert_eq!(setup.library.tracks(10, 0).unwrap().len(), 2);
}

#[test]
fn a_cancelled_import_stops_and_leaves_nothing_behind() {
    let Some(setup) = setup() else { return };
    for n in 0..12 {
        setup.tone(&format!("{n:02}.flac"), &["-c:a", "flac"]);
    }
    let scan = setup.scan();
    let cancel = Cancel::new();
    let report = import(
        &scan.candidates,
        &setup.ingest,
        &setup.library,
        StorageMode::Original,
        2,
        &cancel,
        &|progress| {
            if progress.done >= 2 {
                cancel.cancel();
            }
        },
    );
    assert_eq!(report.stopped, Some(Stop::Cancelled));
    assert!(report.progress.done < 12, "{:?}", report.progress);
    assert!(setup.quarantine_is_empty());
}

#[test]
fn the_first_failure_of_a_kind_is_reported_with_its_cause() {
    let Some(setup) = setup() else { return };
    setup.tone("a.mp3", &["-c:a", "libmp3lame"]);
    setup.tone("b.mp3", &["-c:a", "libmp3lame"]);
    let scan = setup.scan();
    fs::remove_dir_all(setup.library.quarantine_dir().unwrap()).unwrap();
    let report = setup.run(&scan, &Cancel::new());
    assert_eq!(
        report.failed,
        ["a.mp3", "b.mp3"].map(|name| (PathBuf::from(name), Failure::Io))
    );
    let [(Failure::Io, cause)] = &report.causes[..] else {
        panic!("{:?}", report.causes);
    };
    assert!(matches!(cause.downcast_ref(), Some(IngestError::Io { .. })));
}

#[test]
fn files_with_broken_tags_are_imported_under_their_file_names() {
    let Some(setup) = setup() else { return };
    let source = setup.tone(
        "source.mp3",
        &[
            "-c:a",
            "libmp3lame",
            "-metadata",
            "title=Original",
            "-metadata",
            "artist=Someone",
        ],
    );
    let bytes = fs::read(&source).unwrap();
    fs::remove_file(&source).unwrap();
    assert_eq!(&bytes[..3], b"ID3");
    let tag_len = 10
        + bytes[6..10]
            .iter()
            .fold(0usize, |size, byte| (size << 7) | usize::from(*byte));
    // Each copy gets its tag body overwritten with a different garbage pattern, and some
    // claim frame sizes far beyond the tag.
    for n in 0..40u8 {
        let mut broken = bytes.clone();
        for (index, byte) in broken[10..tag_len].iter_mut().enumerate() {
            *byte = (index as u8).wrapping_mul(n).wrapping_add(n) | 0x01;
        }
        if n % 2 == 0 {
            broken[10..14].copy_from_slice(b"TIT2");
            broken[14..18].copy_from_slice(&[0x7F, 0x7F, 0x7F, 0x7F]);
        }
        fs::write(setup.music.join(format!("broken {n:02}.mp3")), broken).unwrap();
    }
    let report = setup.run(&setup.scan(), &Cancel::new());
    assert_eq!(report.stopped, None);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    let imported = report.progress.imported + report.progress.duplicates;
    assert_eq!(imported + report.progress.refused, 40, "{:?}", report);
    for track in setup.library.tracks(100, 0).unwrap() {
        assert!(track.title.starts_with("broken ") || track.title == "Original");
    }
}

#[test]
fn a_report_names_the_files_that_could_not_keep_their_original_audio() {
    let Some(setup) = setup() else { return };
    setup.tone("kept.flac", &["-c:a", "flac"]);
    setup.tone("a/voice.opus", &["-c:a", "libopus"]);
    let scan = setup.scan();
    let report = setup.run(&scan, &Cancel::new());
    assert_eq!(report.progress.imported, 2, "{report:?}");
    assert_eq!(report.converted, [Path::new("a").join("voice.opus")]);

    let again = setup.run(&scan, &Cancel::new());
    assert_eq!(again.progress.duplicates, 2, "{again:?}");
    assert!(again.converted.is_empty());
}

#[test]
fn a_conversion_the_user_asked_for_is_not_reported() {
    let Some(setup) = setup() else { return };
    setup.tone("voice.opus", &["-c:a", "libopus"]);
    let scan = setup.scan();
    let report = import(
        &scan.candidates,
        &setup.ingest,
        &setup.library,
        StorageMode::Mp3,
        1,
        &Cancel::new(),
        &|_| {},
    );
    assert_eq!(report.progress.imported, 1, "{report:?}");
    assert!(report.converted.is_empty());
}

#[test]
fn albums_of_different_artists_with_the_same_title_stay_apart() {
    let Some(setup) = setup() else { return };
    // Different bit rates keep the two files from being one track.
    for (artist, bitrate) in [("Queen", "128k"), ("ABBA", "192k")] {
        let title = format!("title={artist} song");
        let artist_tag = format!("artist={artist}");
        setup.tone(
            &format!("{artist}/Greatest Hits/01.mp3"),
            &[
                "-c:a",
                "libmp3lame",
                "-b:a",
                bitrate,
                "-metadata",
                &title,
                "-metadata",
                &artist_tag,
                "-metadata",
                "album=Greatest Hits",
                "-metadata",
                "track=1",
            ],
        );
    }
    let report = setup.run(&setup.scan(), &Cancel::new());
    assert_eq!(report.progress.imported, 2, "{report:?}");
    let mut albums: Vec<(String, Option<String>, u32)> = setup
        .library
        .albums(10, 0)
        .unwrap()
        .into_iter()
        .map(|album| (album.title, album.artist, album.track_count))
        .collect();
    albums.sort();
    assert_eq!(
        albums,
        [
            ("Greatest Hits".into(), Some("ABBA".into()), 1),
            ("Greatest Hits".into(), Some("Queen".into()), 1),
        ]
    );
}

/// Writes a tone of `frequency` with `tags` to `relative` below the music folder.
fn tagged(setup: &common::Setup, relative: &str, frequency: u32, tags: &[(&str, &str)]) {
    let path = setup.music.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let ffmpeg = setup
        .tools
        .join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX));
    let mut command = std::process::Command::new(ffmpeg);
    command.args(["-v", "error", "-y", "-f", "lavfi", "-i"]);
    command.arg(format!("sine=frequency={frequency}:duration=3"));
    command.args(["-c:a", "libmp3lame"]);
    for (key, value) in tags {
        command.args(["-metadata", &format!("{key}={value}")]);
    }
    assert!(command.arg(&path).status().unwrap().success());
}

#[test]
fn importing_again_after_editing_tags_updates_the_track() {
    let Some(setup) = setup() else { return };
    tagged(
        &setup,
        "song.mp3",
        440,
        &[("title", "Wrong"), ("artist", "A"), ("album", "Old")],
    );
    setup.run(&setup.scan(), &Cancel::new());
    let before = setup.library.tracks(10, 0).unwrap();

    tagged(
        &setup,
        "song.mp3",
        440,
        &[("title", "Right"), ("artist", "B")],
    );
    let report = setup.run(&setup.scan(), &Cancel::new());
    assert_eq!(
        (report.progress.duplicates, report.progress.updated),
        (1, 1)
    );
    let after = setup.library.tracks(10, 0).unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].id, before[0].id);
    assert_eq!(after[0].title, "Right");
    assert_eq!(after[0].artists, ["B"]);
    // A tag the file no longer states stays.
    assert_eq!(after[0].album.as_ref().unwrap().title, "Old");

    let again = setup.run(&setup.scan(), &Cancel::new());
    assert_eq!(again.progress.updated, 0);
}

#[test]
fn copies_with_other_tags_take_those_of_the_first_file() {
    let Some(setup) = setup() else { return };
    tagged(
        &setup,
        "b/copy.mp3",
        440,
        &[("title", "Second"), ("track", "7")],
    );
    tagged(&setup, "a/copy.mp3", 440, &[("title", "First")]);
    let report = setup.run(&setup.scan(), &Cancel::new());
    assert_eq!(report.progress.imported, 1);
    assert_eq!(report.progress.updated, 0);
    let tracks = setup.library.tracks(10, 0).unwrap();
    assert_eq!(tracks[0].title, "First");
    assert_eq!(tracks[0].track_number, Some(7));
}

#[test]
fn a_compilation_in_one_folder_is_one_album() {
    let Some(setup) = setup() else { return };
    for (index, artist) in ["Anna", "Boris", "Clara"].iter().enumerate() {
        let number = (index + 1).to_string();
        tagged(
            &setup,
            &format!("hits/{index}.mp3"),
            300 + 100 * index as u32,
            &[("album", "Hits"), ("artist", artist), ("track", &number)],
        );
    }
    setup.run(&setup.scan(), &Cancel::new());
    let albums = setup.library.albums(10, 0).unwrap();
    assert_eq!(albums.len(), 1);
    assert_eq!(albums[0].artist.as_deref(), Some("Various Artists"));
    assert_eq!(albums[0].track_count, 3);
    let again = setup.run(&setup.scan(), &Cancel::new());
    assert_eq!(again.progress.updated, 0);
}

#[test]
fn a_copy_elsewhere_does_not_take_a_track_out_of_its_compilation() {
    let Some(setup) = setup() else { return };
    for (index, artist) in ["Anna", "Boris"].iter().enumerate() {
        let number = (index + 1).to_string();
        tagged(
            &setup,
            &format!("hits/{index}.mp3"),
            300 + 100 * index as u32,
            &[
                ("album", "Hits"),
                ("artist", artist),
                ("track", &number),
                ("date", "2000"),
            ],
        );
    }
    setup.run(&setup.scan(), &Cancel::new());
    // Only the copy is imported the second time.
    fs::remove_dir_all(setup.music.join("hits")).unwrap();
    tagged(
        &setup,
        "favorites/a.mp3",
        300,
        &[("album", "Hits"), ("artist", "Anna")],
    );
    setup.run(&setup.scan(), &Cancel::new());
    let albums = setup.library.albums(10, 0).unwrap();
    assert_eq!(albums.len(), 1, "{albums:?}");
    assert_eq!(albums[0].artist.as_deref(), Some("Various Artists"));
    assert_eq!((albums[0].year, albums[0].track_count), (Some(2000), 2));
}

#[test]
fn a_new_track_without_a_title_takes_the_name_of_the_first_file() {
    let Some(setup) = setup() else { return };
    tagged(&setup, "b/alpha.mp3", 440, &[]);
    tagged(&setup, "a/zeta.mp3", 440, &[]);
    let report = setup.run(&setup.scan(), &Cancel::new());
    assert_eq!(report.progress.imported, 1);
    assert_eq!(setup.library.tracks(10, 0).unwrap()[0].title, "zeta");
}

#[test]
fn a_cancelled_import_changes_no_tags() {
    let Some(setup) = setup() else { return };
    tagged(&setup, "song.mp3", 440, &[("title", "Old")]);
    setup.run(&setup.scan(), &Cancel::new());
    tagged(&setup, "song.mp3", 440, &[("title", "New")]);
    let scan = setup.scan();
    let cancel = Cancel::new();
    // Cancelled once the file is done, before its tags would be applied.
    let report = import(
        &scan.candidates,
        &setup.ingest,
        &setup.library,
        StorageMode::Original,
        1,
        &cancel,
        &|_| cancel.cancel(),
    );
    assert_eq!(report.stopped, Some(Stop::Cancelled));
    assert_eq!(report.progress.updated, 0);
    assert_eq!(setup.library.tracks(10, 0).unwrap()[0].title, "Old");
}

/// The three tracks of an album with a guest, with `date` where given.
fn guest_album(setup: &common::Setup, date: Option<&str>) {
    for (index, artist) in ["Queen", "Queen feat. X", "Queen"].iter().enumerate() {
        let number = (index + 1).to_string();
        let mut tags = vec![("album", "Hot"), ("artist", *artist), ("track", &number)];
        tags.extend(date.map(|date| ("date", date)));
        tagged(
            setup,
            &format!("hot/{index}.mp3"),
            300 + 100 * index as u32,
            &tags,
        );
    }
}

#[test]
fn an_album_keeps_its_year_when_the_files_stop_stating_it() {
    let Some(setup) = setup() else { return };
    guest_album(&setup, Some("1981"));
    setup.run(&setup.scan(), &Cancel::new());
    guest_album(&setup, None);
    setup.run(&setup.scan(), &Cancel::new());
    let albums = setup.library.albums(10, 0).unwrap();
    assert_eq!(albums.len(), 1, "{albums:?}");
    assert_eq!((albums[0].year, albums[0].track_count), (Some(1981), 3));
}

#[test]
fn one_file_imported_again_does_not_leave_its_compilation() {
    let Some(setup) = setup() else { return };
    let song = |relative: &str, frequency, artist, track, date| {
        tagged(
            &setup,
            relative,
            frequency,
            &[
                ("album", "Hits"),
                ("artist", artist),
                ("track", track),
                ("date", date),
            ],
        );
    };
    song("hits/1.mp3", 300, "Anna", "1", "2000");
    song("hits/2.mp3", 400, "Boris", "2", "2001");
    // A copy with its own year, read before the compilation.
    song("copies/anna.mp3", 300, "Anna", "1", "1999");
    let check = || {
        let albums = setup.library.albums(10, 0).unwrap();
        assert_eq!(albums.len(), 1, "{albums:?}");
        assert_eq!((albums[0].year, albums[0].track_count), (None, 2));
    };
    setup.run(&setup.scan(), &Cancel::new());
    check();
    fs::remove_dir_all(setup.music.join("hits")).unwrap();
    setup.run(&setup.scan(), &Cancel::new());
    check();
}

#[test]
fn the_year_of_a_copy_does_not_split_a_compilation_without_one() {
    let Some(setup) = setup() else { return };
    for (relative, frequency, artist, number) in [
        ("hits/1.mp3", 300, "Anna", "1"),
        ("hits/2.mp3", 400, "Boris", "2"),
    ] {
        let tags = [("album", "Hits"), ("artist", artist), ("track", number)];
        tagged(&setup, relative, frequency, &tags);
    }
    let copy = [("album", "Hits"), ("artist", "Anna"), ("date", "1999")];
    tagged(&setup, "copies/anna.mp3", 300, &copy);
    setup.run(&setup.scan(), &Cancel::new());
    let albums = setup.library.albums(10, 0).unwrap();
    assert_eq!(albums.len(), 1, "{albums:?}");
    assert_eq!((albums[0].year, albums[0].track_count), (None, 2));
}

#[test]
fn a_folder_becomes_a_playlist_in_the_order_of_its_files() {
    let Some(setup) = setup() else { return };
    for (relative, frequency, title) in [
        ("10 Last.mp3", 300, "Last"),
        ("2 Middle.mp3", 400, "Middle"),
        ("1 First.mp3", 500, "First"),
    ] {
        tagged(&setup, relative, frequency, &[("title", title)]);
    }
    fs::copy(
        setup.music.join("1 First.mp3"),
        setup.music.join("3 First again.mp3"),
    )
    .unwrap();
    // One of the files is in the library before the folder is imported.
    let mut one = setup.scan();
    one.candidates
        .retain(|file| file.relative == Path::new("2 Middle.mp3"));
    assert_eq!(setup.run(&one, &Cancel::new()).progress.imported, 1);

    let report = setup.run(&setup.scan(), &Cancel::new());
    let playlist = folder_playlist(&setup.library, " My\nmix ", &report)
        .unwrap()
        .unwrap();
    assert_eq!((playlist.name.as_str(), playlist.item_count), ("My mix", 3));
    let entries = setup.library.playlist_tracks(playlist.id, 10, 0).unwrap();
    let titles: Vec<&str> = entries
        .iter()
        .map(|entry| entry.track.title.as_str())
        .collect();
    assert_eq!(titles, ["First", "Middle", "Last"]);
}
