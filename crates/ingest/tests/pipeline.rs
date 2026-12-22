// SPDX-License-Identifier: GPL-3.0-or-later
mod common;

use std::fs;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use common::{contains, setup, setup_at};
use spotless_core::{AudioContainer, NewTrack};
use spotless_ingest::{IngestError, Rejection, SourceFormat, StorageMode};
use spotless_sidecar::Cancel;
use spotless_storage::Library;

fn assert_close(actual: Duration, expected: Duration) {
    assert!(
        actual.abs_diff(expected) <= Duration::from_millis(150),
        "{actual:?} is not close to {expected:?}"
    );
}

fn track(title: &str, audio: &spotless_core::AudioProperties) -> NewTrack {
    NewTrack {
        title: title.into(),
        artists: vec!["Artist".into()],
        album: None,
        track_number: None,
        disc_number: None,
        duration_ms: None,
        cover: None,
        audio: audio.clone(),
    }
}

#[test]
fn supported_files_are_remuxed_without_conversion() {
    let Some(setup) = setup() else { return };
    let cases: [(&str, &[&str], AudioContainer, &str, bool); 6] = [
        (
            "tone.mp3",
            &["-c:a", "libmp3lame", "-b:a", "192k"],
            AudioContainer::Mp3,
            "mp3",
            false,
        ),
        (
            "tone.flac",
            &["-c:a", "flac"],
            AudioContainer::Flac,
            "flac",
            true,
        ),
        (
            "tone.ogg",
            &["-c:a", "libvorbis"],
            AudioContainer::Ogg,
            "vorbis",
            false,
        ),
        (
            "tone.m4a",
            &["-c:a", "aac", "-b:a", "160k"],
            AudioContainer::M4a,
            "aac",
            false,
        ),
        (
            "alac.m4a",
            &["-c:a", "alac"],
            AudioContainer::M4a,
            "alac",
            true,
        ),
        (
            "tone.wav",
            &["-c:a", "pcm_s16le"],
            AudioContainer::Wav,
            "pcm_s16le",
            true,
        ),
    ];
    for (name, args, container, codec, lossless) in cases {
        let source = setup.tone(name, 3, args);
        let ingested = setup
            .ingest
            .ingest_file(&source, None, StorageMode::Original, &Cancel::new())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(ingested.audio.container, container, "{name}");
        assert_eq!(ingested.audio.codec, codec, "{name}");
        assert_eq!(ingested.audio.lossless, lossless, "{name}");
        assert_eq!(ingested.audio.channels, Some(2), "{name}");
        assert_eq!(ingested.audio.sample_rate_hz, Some(44_100), "{name}");
        assert!(!ingested.transcoded, "{name}");
        assert_close(ingested.duration, Duration::from_secs(3));
        assert!(ingested.path().starts_with(&setup.quarantine));
        assert_eq!(
            ingested.path().extension().unwrap(),
            container.extension(),
            "{name}"
        );
    }
    assert!(setup.leftovers().is_empty());
}

#[test]
fn streams_the_player_cannot_decode_are_converted_to_mp3() {
    let Some(setup) = setup() else { return };
    let opus = setup.tone("tone.opus", 3, &["-c:a", "libopus", "-b:a", "96k"]);
    let webm = setup.tone("tone.webm", 3, &["-c:a", "libopus", "-b:a", "96k"]);
    let surround = setup.tone("surround.m4a", 3, &["-ac", "6", "-c:a", "aac"]);
    assert_eq!(setup.probe_entry(&surround, "stream=profile"), "LC");
    for source in [opus, webm, surround] {
        let ingested = setup
            .ingest
            .ingest_file(&source, None, StorageMode::Original, &Cancel::new())
            .unwrap();
        assert!(ingested.transcoded);
        assert_eq!(ingested.audio.container, AudioContainer::Mp3);
        assert_eq!(ingested.audio.codec, "mp3");
        assert_eq!(ingested.audio.channels, Some(2));
        assert_close(ingested.duration, Duration::from_secs(3));
    }
}

#[test]
fn high_resolution_pcm_is_kept() {
    let Some(setup) = setup() else { return };
    let source = setup.path("hires.wav");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=384000:duration=2",
        "-ac",
        "2",
        "-c:a",
        "pcm_s32le",
        source.to_str().unwrap(),
    ]);
    let ingested = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Original, &Cancel::new())
        .unwrap();
    assert!(!ingested.transcoded);
    assert_eq!(ingested.audio.sample_rate_hz, Some(384_000));
    assert_eq!(ingested.audio.bitrate_kbps, Some(24_576));
}

#[test]
fn a_stream_of_unknown_length_may_grow_in_the_conversion() {
    let Some(setup) = setup() else { return };
    // A live WebM has no segment duration; at 16 kbit/s the MP3 is about ten times larger.
    let source = setup.path("live.webm");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "anoisesrc=d=240:c=pink:r=48000",
        "-ac",
        "2",
        "-c:a",
        "libopus",
        "-b:a",
        "16k",
        "-live",
        "1",
        source.to_str().unwrap(),
    ]);
    assert_eq!(setup.probe_entry(&source, "format=duration"), "N/A");
    let ingested = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Original, &Cancel::new())
        .unwrap();
    assert!(ingested.transcoded);
    assert!(
        fs::metadata(ingested.path()).unwrap().len() > fs::metadata(&source).unwrap().len() * 4
    );
    assert_close(ingested.duration, Duration::from_secs(240));
}

#[test]
fn flac_keeps_its_bit_depth_through_the_lossless_reencode() {
    let Some(setup) = setup() else { return };
    let source = setup.tone(
        "deep.flac",
        3,
        &[
            "-c:a",
            "flac",
            "-sample_fmt",
            "s32",
            "-bits_per_raw_sample",
            "24",
            "-ar",
            "96000",
        ],
    );
    assert_eq!(
        setup.probe_entry(&source, "stream=bits_per_raw_sample"),
        "24"
    );
    let ingested = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Original, &Cancel::new())
        .unwrap();
    assert_eq!(ingested.audio.sample_rate_hz, Some(96_000));
    assert_eq!(
        setup.probe_entry(ingested.path(), "stream=bits_per_raw_sample"),
        "24"
    );
    assert!(!ingested.transcoded);
}

#[test]
fn a_quarantine_deeper_than_max_path_still_works() {
    let Some(setup) = setup_at(spotless_ingest::Limits::default(), 300) else {
        return;
    };
    let source = setup.tone("tone.flac", 3, &["-c:a", "flac"]);
    let ingested = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Original, &Cancel::new())
        .unwrap();
    assert!(ingested.path().as_os_str().len() > 300);
    assert_eq!(ingested.audio.container, AudioContainer::Flac);
}

#[test]
fn mp3_mode_converts_lossless_files() {
    let Some(setup) = setup() else { return };
    let source = setup.tone("tone.flac", 3, &["-c:a", "flac"]);
    let ingested = setup
        .ingest
        .ingest_file(&source, None, StorageMode::Mp3, &Cancel::new())
        .unwrap();
    assert!(ingested.transcoded);
    assert_eq!(ingested.audio.container, AudioContainer::Mp3);
    assert!(!ingested.audio.lossless);
}

#[test]
fn tags_and_cover_art_do_not_reach_the_result() {
    let Some(setup) = setup() else { return };
    let source = setup.tone("plain.mp3", 3, &["-c:a", "libmp3lame"]);
    let cover = setup.path("cover.png");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=red:s=64x64",
        "-frames:v",
        "1",
        cover.to_str().unwrap(),
    ]);
    let tagged = setup.path("tagged.mp3");
    setup.ffmpeg(&[
        "-i",
        source.to_str().unwrap(),
        "-i",
        cover.to_str().unwrap(),
        "-map",
        "0:a",
        "-map",
        "1:v",
        "-c",
        "copy",
        "-disposition:v",
        "attached_pic",
        "-metadata",
        "title=SECRET-TITLE-MARKER",
        "-metadata",
        "comment=<script>alert(1)</script>",
        tagged.to_str().unwrap(),
    ]);
    assert!(contains(
        &fs::read(&tagged).unwrap(),
        b"SECRET-TITLE-MARKER"
    ));

    let ingested = setup
        .ingest
        .ingest_file(&tagged, None, StorageMode::Original, &Cancel::new())
        .unwrap();
    assert_eq!(ingested.tags.title.as_deref(), Some("SECRET-TITLE-MARKER"));
    let stored = fs::read(ingested.path()).unwrap();
    assert!(!contains(&stored, b"SECRET-TITLE-MARKER"));
    assert!(!contains(&stored, b"<script>"));
    assert!(!contains(&stored, b"\x89PNG"));
}

#[test]
fn the_tags_of_every_container_are_read() {
    let Some(setup) = setup() else { return };
    let tags = [
        "-metadata",
        "title=Song",
        "-metadata",
        "artist=One",
        "-metadata",
        "album=Disc",
        "-metadata",
        "album_artist=Band",
        "-metadata",
        "date=2004-05-01",
        "-metadata",
        "track=3/12",
        "-metadata",
        "disc=2/2",
    ];
    for (name, codec) in [
        ("tagged.mp3", "libmp3lame"),
        ("tagged.flac", "flac"),
        ("tagged.ogg", "libvorbis"),
        ("tagged.opus", "libopus"),
        ("tagged.m4a", "aac"),
        ("tagged.mka", "flac"),
    ] {
        let mut args = vec!["-c:a", codec];
        args.extend(tags);
        let source = setup.tone(name, 2, &args);
        let ingested = setup
            .ingest
            .ingest_file(&source, None, StorageMode::Original, &Cancel::new())
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let read = &ingested.tags;
        assert_eq!(read.title.as_deref(), Some("Song"), "{name}");
        assert_eq!(read.artists, ["One"], "{name}");
        assert_eq!(read.album.as_deref(), Some("Disc"), "{name}");
        assert_eq!(read.album_artist.as_deref(), Some("Band"), "{name}");
        assert_eq!(read.year, Some(2004), "{name}");
        assert_eq!(
            (read.track_number, read.disc_number),
            (Some(3), Some(2)),
            "{name}"
        );
    }
}

#[test]
fn the_file_name_does_not_matter_but_a_declared_type_must_match() {
    let Some(setup) = setup() else { return };
    let flac = setup.tone("tone.flac", 3, &["-c:a", "flac"]);
    let disguised = setup.path("notes.txt");
    fs::copy(&flac, &disguised).unwrap();
    let ingested = setup
        .ingest
        .ingest_file(&disguised, None, StorageMode::Original, &Cancel::new())
        .unwrap();
    assert_eq!(ingested.audio.container, AudioContainer::Flac);
    let declared = setup.ingest.ingest_file(
        &disguised,
        Some(SourceFormat::Flac),
        StorageMode::Original,
        &Cancel::new(),
    );
    assert!(declared.is_ok());
    let mismatch = setup.ingest.ingest_file(
        &disguised,
        Some(SourceFormat::Mp3),
        StorageMode::Original,
        &Cancel::new(),
    );
    assert!(matches!(
        mismatch,
        Err(IngestError::Rejected(Rejection::FormatMismatch))
    ));
}

#[test]
fn an_accepted_file_is_published_into_the_pool_once() {
    let Some(setup) = setup() else { return };
    let library = Library::create(setup.path("library")).unwrap();
    let source = setup.tone("tone.flac", 3, &["-c:a", "flac"]);
    let ingest = Arc::new(setup.ingest);
    let library = Arc::new(library);
    let workers: Vec<_> = (0..4)
        .map(|worker| {
            let (ingest, library, source) =
                (Arc::clone(&ingest), Arc::clone(&library), source.clone());
            thread::spawn(move || {
                let ingested = ingest
                    .ingest_file(&source, None, StorageMode::Original, &Cancel::new())
                    .unwrap();
                library
                    .import_file(
                        ingested.path(),
                        &track(&format!("Take {worker}"), &ingested.audio),
                    )
                    .unwrap()
                    .track_id
            })
        })
        .collect();
    let ids: Vec<_> = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .collect();
    assert!(ids.windows(2).all(|pair| pair[0] == pair[1]));
    let tracks = library.tracks(10, 0).unwrap();
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].audio.container, AudioContainer::Flac);
    let pool = library.track_path(ids[0]).unwrap().unwrap();
    assert!(pool.is_file());
    assert_eq!(
        fs::read_dir(library.root().join("tracks")).unwrap().count(),
        1
    );
    assert_eq!(fs::read_dir(&setup.quarantine).unwrap().count(), 0);
}
