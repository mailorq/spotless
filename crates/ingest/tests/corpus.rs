// SPDX-License-Identifier: GPL-3.0-or-later
//! Files built to break the import. Every one is refused, or, where the foreign part can be
//! cut away, accepted without a byte of it.
mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Setup, contains, file_name, setup, setup_with};
use spotless_ingest::{IngestError, Limits, Rejection, StorageMode};
use spotless_sidecar::Cancel;

fn ingest(setup: &Setup, source: &Path) -> Result<spotless_ingest::Ingested, IngestError> {
    ingest_in(setup, source, StorageMode::Original)
}

fn ingest_in(
    setup: &Setup,
    source: &Path,
    mode: StorageMode,
) -> Result<spotless_ingest::Ingested, IngestError> {
    setup.ingest.ingest_file(source, None, mode, &Cancel::new())
}

fn rejection(setup: &Setup, source: &Path) -> Rejection {
    match ingest(setup, source) {
        Err(IngestError::Rejected(rejection)) => rejection,
        other => panic!("{} was not refused: {other:?}", file_name(source)),
    }
}

fn assert_refused_as(setup: &Setup, source: &Path, allowed: &[Rejection]) {
    let got = rejection(setup, source);
    assert!(
        allowed.contains(&got),
        "{}: {got:?} is not one of {allowed:?}",
        file_name(source)
    );
    assert!(setup.leftovers().is_empty(), "{}", file_name(source));
}

/// Keeps the first `percent` percent of `source` in a new file.
fn cut(setup: &Setup, source: &Path, name: &str, percent: usize) -> PathBuf {
    let bytes = fs::read(source).unwrap();
    let path = setup.path(name);
    fs::write(&path, &bytes[..bytes.len() * percent / 100]).unwrap();
    path
}

fn noise(setup: &Setup, name: &str, seconds: u32, codec_args: &[&str]) -> PathBuf {
    let path = setup.path(name);
    let source = format!("anoisesrc=d={seconds}:c=pink:r=44100");
    let mut args = vec!["-f", "lavfi", "-i", &source, "-ac", "2"];
    args.extend(codec_args);
    args.push(path.to_str().unwrap());
    setup.ffmpeg(&args);
    path
}

#[test]
fn cut_files_whose_container_records_the_length_are_refused() {
    let Some(setup) = setup() else { return };
    let flac = noise(&setup, "full.flac", 20, &["-c:a", "flac"]);
    let mp3 = noise(&setup, "full.mp3", 20, &["-c:a", "libmp3lame", "-q:a", "2"]);
    let wav = setup.tone("full.wav", 20, &["-c:a", "pcm_s16le"]);
    for (source, name) in [(flac, "cut.flac"), (mp3, "cut.mp3"), (wav, "cut.wav")] {
        let cut = cut(&setup, &source, name, 40);
        assert_refused_as(&setup, &cut, &[Rejection::Truncated]);
    }
}

#[test]
fn an_ogg_file_damaged_in_the_middle_is_not_stored_cut_short() {
    let Some(setup) = setup() else { return };
    let source = noise(&setup, "long.ogg", 60, &["-c:a", "libvorbis"]);
    let mut bytes = fs::read(&source).unwrap();
    let start = bytes.len() * 3 / 10;
    bytes[start..start + (64 << 10)].fill(0);
    let damaged = setup.path("damaged.ogg");
    fs::write(&damaged, bytes).unwrap();
    assert_refused_as(
        &setup,
        &damaged,
        &[
            Rejection::Truncated,
            Rejection::Unreadable,
            Rejection::Undecodable,
        ],
    );
}

#[test]
fn an_ogg_file_with_bytes_missing_or_a_damaged_page_is_not_stored_short() {
    let Some(setup) = setup() else { return };
    let vorbis = noise(&setup, "long.ogg", 60, &["-c:a", "libvorbis"]);
    let opus = noise(&setup, "long.opus", 60, &["-c:a", "libopus", "-b:a", "96k"]);
    for source in [vorbis, opus] {
        let bytes = fs::read(&source).unwrap();
        // A resumed download that went on at the wrong offset: the demuxer finds the next
        // page and logs nothing.
        let start = bytes.len() * 3 / 10 + 1234;
        let mut holed = bytes[..start].to_vec();
        holed.extend(&bytes[start + 100_000..]);
        // A few damaged pages are skipped with a checksum warning only.
        let mut zeroed = bytes.clone();
        zeroed[start..start + (8 << 10)].fill(0);
        for (kind, damaged) in [("holed", holed), ("zeroed", zeroed)] {
            let path = setup.path(&format!("{kind}-{}", file_name(&source)));
            fs::write(&path, damaged).unwrap();
            for mode in [StorageMode::Original, StorageMode::Mp3] {
                let result = ingest_in(&setup, &path, mode);
                assert!(
                    matches!(
                        result,
                        Err(IngestError::Rejected(
                            Rejection::Truncated | Rejection::Unreadable | Rejection::Undecodable
                        ))
                    ),
                    "{} {mode:?}: {result:?}",
                    file_name(&path)
                );
            }
        }
    }
    assert!(setup.leftovers().is_empty());
}

#[test]
fn data_appended_to_an_ogg_file_is_cut_away_however_long() {
    let Some(setup) = setup() else { return };
    let vorbis = noise(&setup, "tone.ogg", 10, &["-c:a", "libvorbis"]);
    let opus = noise(&setup, "tone.opus", 10, &["-c:a", "libopus"]);
    for source in [vorbis, opus] {
        // From about 60 KiB on, ffmpeg reports the appended data as a demuxer error.
        for appended in [64 << 10, 2 << 20] {
            let mut bytes = fs::read(&source).unwrap();
            bytes.extend((0..=255u8).cycle().take(appended));
            let path = setup.path(&format!("appended-{appended}-{}", file_name(&source)));
            fs::write(&path, bytes).unwrap();
            let ingested = ingest(&setup, &path)
                .unwrap_or_else(|error| panic!("{}: {error}", file_name(&path)));
            assert_close(ingested.duration, 10.0);
        }
    }
}

#[test]
fn mp4_packets_damaged_between_the_decode_windows_are_refused() {
    let Some(setup) = setup() else { return };
    // The decode check reads five seconds at the start, in the middle and at the end; the
    // zeros cover about 10 to 23 s of AAC and 27 to 33 s of ALAC.
    let aac = noise(&setup, "long.m4a", 60, &["-c:a", "aac", "-b:a", "128k"]);
    let alac = noise(&setup, "long-alac.m4a", 60, &["-c:a", "alac"]);
    for (source, from, to) in [(aac, 0.17, 0.38), (alac, 0.45, 0.55)] {
        let mut bytes = fs::read(&source).unwrap();
        let len = bytes.len() as f64;
        bytes[(len * from) as usize..(len * to) as usize].fill(0);
        let damaged = setup.path(&format!("damaged-{}", file_name(&source)));
        fs::write(&damaged, bytes).unwrap();
        assert_refused_as(&setup, &damaged, &[Rejection::Undecodable]);
    }
}

#[test]
fn matroska_audio_that_starts_late_is_accepted_at_its_length() {
    let Some(setup) = setup() else { return };
    for (name, codec) in [("late.mka", "flac"), ("late.webm", "libvorbis")] {
        let source = noise(&setup, name, 20, &["-c:a", codec, "-output_ts_offset", "5"]);
        assert!(
            setup
                .probe_entry(&source, "format=duration")
                .starts_with("25.")
        );
        for mode in [StorageMode::Original, StorageMode::Mp3] {
            let ingested = ingest_in(&setup, &source, mode)
                .unwrap_or_else(|error| panic!("{name} {mode:?}: {error}"));
            assert_close(ingested.duration, 20.0);
        }
    }
}

#[test]
fn a_matroska_file_damaged_in_the_middle_is_not_stored_with_a_gap() {
    let Some(setup) = setup() else { return };
    let webm = noise(&setup, "long.webm", 30, &["-c:a", "libopus"]);
    let mka = noise(&setup, "long.mka", 30, &["-c:a", "flac"]);
    for source in [webm, mka] {
        ingest(&setup, &source).unwrap_or_else(|error| panic!("{}: {error}", file_name(&source)));
        let mut bytes = fs::read(&source).unwrap();
        let start = bytes.len() * 3 / 10;
        bytes[start..start + (64 << 10)].fill(0);
        let damaged = setup.path(&format!("damaged-{}", file_name(&source)));
        fs::write(&damaged, bytes).unwrap();
        assert_refused_as(&setup, &damaged, &[Rejection::Truncated]);
    }
}

#[test]
fn a_chained_ogg_file_that_changes_its_rate_is_not_stored_cut_short() {
    let Some(setup) = setup() else { return };
    let mut chained = Vec::new();
    for (name, rate) in [
        ("one.ogg", "44100"),
        ("two.ogg", "48000"),
        ("three.ogg", "44100"),
    ] {
        let path = setup.path(name);
        let source = format!("sine=frequency=440:sample_rate={rate}:duration=20");
        setup.ffmpeg(&[
            "-f",
            "lavfi",
            "-i",
            &source,
            "-c:a",
            "libvorbis",
            path.to_str().unwrap(),
        ]);
        chained.extend(fs::read(path).unwrap());
    }
    let path = setup.path("chained.ogg");
    fs::write(&path, chained).unwrap();
    assert_refused_as(
        &setup,
        &path,
        &[
            Rejection::Truncated,
            Rejection::Unreadable,
            Rejection::Undecodable,
        ],
    );
}

#[test]
fn cut_mp4_files_are_refused() {
    let Some(setup) = setup() else { return };
    let moov_last = noise(&setup, "last.m4a", 20, &["-c:a", "aac"]);
    let moov_first = noise(
        &setup,
        "first.m4a",
        20,
        &["-c:a", "aac", "-movflags", "+faststart"],
    );
    for (source, name) in [(moov_last, "cut-last.m4a"), (moov_first, "cut-first.m4a")] {
        let cut = cut(&setup, &source, name, 50);
        assert_refused_as(
            &setup,
            &cut,
            &[
                Rejection::Truncated,
                Rejection::Unreadable,
                Rejection::Undecodable,
            ],
        );
    }
}

#[test]
fn an_html_page_with_mp3_frames_after_it_is_refused() {
    let Some(setup) = setup() else { return };
    let mp3 = setup.tone(
        "tone.mp3",
        3,
        &["-c:a", "libmp3lame", "-id3v2_version", "0"],
    );
    let mut polyglot = b"<!doctype html><html><script>alert(document.cookie)</script>".to_vec();
    polyglot.extend(fs::read(&mp3).unwrap());
    let path = setup.path("polyglot.mp3");
    fs::write(&path, polyglot).unwrap();
    assert_refused_as(&setup, &path, &[Rejection::UnknownFormat]);
}

#[test]
fn data_appended_after_the_audio_is_cut_away() {
    let Some(setup) = setup() else { return };
    let cases: [(&str, &[&str]); 5] = [
        ("tone.mp3", &["-c:a", "libmp3lame"]),
        ("tone.flac", &["-c:a", "flac"]),
        ("tone.ogg", &["-c:a", "libvorbis"]),
        ("tone.m4a", &["-c:a", "aac"]),
        ("tone.wav", &["-c:a", "pcm_s16le"]),
    ];
    for (name, args) in cases {
        let source = setup.tone(name, 3, args);
        let mut polyglot = fs::read(&source).unwrap();
        polyglot.extend(b"<html><script>alert('APPENDED-MARKER')</script></html>");
        let path = setup.path(&format!("appended-{name}"));
        fs::write(&path, polyglot).unwrap();
        let ingested = ingest(&setup, &path).unwrap_or_else(|error| panic!("{name}: {error}"));
        let stored = fs::read(ingested.path()).unwrap();
        assert!(!contains(&stored, b"APPENDED-MARKER"), "{name}");
    }
}

/// Byte offsets of the audio packets of `path`, as ffprobe reads them.
fn packet_offsets(setup: &Setup, path: &Path) -> Vec<usize> {
    setup
        .probe_entry(path, "packet=pos")
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

fn assert_close(actual: std::time::Duration, seconds: f64) {
    let difference = (actual.as_secs_f64() - seconds).abs();
    assert!(difference < 0.2, "{actual:?} is not about {seconds} s");
}

#[test]
fn a_variable_rate_mp3_with_much_appended_data_keeps_its_recorded_length() {
    let Some(setup) = setup() else { return };
    let source = noise(&setup, "vbr.mp3", 20, &["-c:a", "libmp3lame", "-q:a", "2"]);
    let mut bytes = fs::read(&source).unwrap();
    // More than a sixteenth of the size: ffmpeg then distrusts the Xing frame.
    let junk = b"<html>APPENDED-MARKER</html>".repeat(bytes.len() / 4 / 28);
    bytes.extend(junk);
    let path = setup.path("vbr-appended.mp3");
    fs::write(&path, bytes).unwrap();
    let ingested = ingest(&setup, &path).unwrap();
    assert!(!contains(
        &fs::read(ingested.path()).unwrap(),
        b"APPENDED-MARKER"
    ));
    assert_close(ingested.duration, 20.0);
}

#[test]
fn data_between_mp3_frames_is_dropped_and_the_audio_kept() {
    let Some(setup) = setup() else { return };
    let source = setup.tone(
        "tone.mp3",
        6,
        &["-c:a", "libmp3lame", "-id3v2_version", "0"],
    );
    let mp3 = fs::read(&source).unwrap();
    let boundary = packet_offsets(&setup, &source)[100];
    let mut spliced = mp3[..boundary].to_vec();
    spliced.extend(b"<html><script>alert('INSERTED-MARKER')</script></html>");
    spliced.extend(&mp3[boundary..]);
    let path = setup.path("spliced.mp3");
    fs::write(&path, spliced).unwrap();
    let ingested = ingest(&setup, &path).unwrap();
    assert!(!contains(
        &fs::read(ingested.path()).unwrap(),
        b"INSERTED-MARKER"
    ));
    assert_close(ingested.duration, 6.0);
}

#[test]
fn a_damaged_frame_header_costs_that_frame_and_not_the_rest() {
    let Some(setup) = setup() else { return };
    for (name, args) in [
        (
            "plain.mp3",
            &[
                "-c:a",
                "libmp3lame",
                "-b:a",
                "128k",
                "-id3v2_version",
                "0",
                "-write_xing",
                "0",
            ][..],
        ),
        ("xing.mp3", &["-c:a", "libmp3lame", "-b:a", "128k"]),
    ] {
        let source = setup.tone(name, 20, args);
        let mut bytes = fs::read(&source).unwrap();
        let offset = packet_offsets(&setup, &source)[200];
        bytes[offset..offset + 4].fill(0);
        let damaged = setup.path(&format!("damaged-{name}"));
        fs::write(&damaged, bytes).unwrap();
        let ingested = ingest(&setup, &damaged).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_close(ingested.duration, 20.0);
        assert!(
            ingested.audio.bitrate_kbps.is_some_and(|kbps| kbps > 100),
            "{name}"
        );
    }
}

#[test]
fn two_mp3_files_joined_together_are_kept_whole() {
    let Some(setup) = setup() else { return };
    let first = setup.tone(
        "first.mp3",
        5,
        &[
            "-c:a",
            "libmp3lame",
            "-id3v2_version",
            "0",
            "-write_xing",
            "0",
        ],
    );
    let second = setup.tone("second.mp3", 5, &["-c:a", "libmp3lame"]);
    let mut joined = fs::read(first).unwrap();
    joined.extend(fs::read(second).unwrap());
    let path = setup.path("joined.mp3");
    fs::write(&path, joined).unwrap();
    let ingested = ingest(&setup, &path).unwrap();
    assert_close(ingested.duration, 10.0);
}

#[test]
fn an_mp3_that_changes_its_channel_count_or_rate_inside_is_refused() {
    let Some(setup) = setup() else { return };
    // The middle part lies between the windows the decode check reads.
    for (name, channels, rate) in [("mono.mp3", "1", "44100"), ("rate.mp3", "2", "48000")] {
        let mut joined = Vec::new();
        for (part, seconds, channels, rate) in [
            ("a.mp3", 10, "2", "44100"),
            ("b.mp3", 5, channels, rate),
            ("c.mp3", 25, "2", "44100"),
        ] {
            let path = setup.path(part);
            let source = format!("sine=frequency=440:sample_rate={rate}:duration={seconds}");
            setup.ffmpeg(&[
                "-f",
                "lavfi",
                "-i",
                &source,
                "-ac",
                channels,
                "-c:a",
                "libmp3lame",
                "-id3v2_version",
                "0",
                "-write_xing",
                "0",
                path.to_str().unwrap(),
            ]);
            joined.extend(fs::read(path).unwrap());
        }
        let path = setup.path(name);
        fs::write(&path, joined).unwrap();
        assert_refused_as(&setup, &path, &[Rejection::UnsupportedAudio]);
    }
}

#[test]
fn an_mp3_with_two_tags_or_zeros_after_its_tag_is_accepted() {
    let Some(setup) = setup() else { return };
    let source = setup.tone("tagged.mp3", 10, &["-c:a", "libmp3lame"]);
    let bytes = fs::read(&source).unwrap();
    assert_eq!(&bytes[..3], b"ID3");
    let tag = 10
        + bytes[6..10]
            .iter()
            .fold(0usize, |size, byte| (size << 7) | usize::from(*byte));
    let mut two_tags = bytes[..tag].to_vec();
    two_tags.extend(&bytes);
    let mut padded = bytes[..tag].to_vec();
    padded.extend(vec![0u8; 5_000]);
    padded.extend(&bytes[tag..]);
    for (name, file) in [("two-tags.mp3", two_tags), ("padded.mp3", padded)] {
        let path = setup.path(name);
        fs::write(&path, file).unwrap();
        let ingested = ingest(&setup, &path).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_close(ingested.duration, 10.0);
    }
}

#[test]
fn a_stored_result_passes_the_pipeline_again() {
    let Some(setup) = setup() else { return };
    for (name, args) in [
        ("tone.mp3", &["-c:a", "libmp3lame"][..]),
        ("tone.flac", &["-c:a", "flac"]),
        ("tone.m4a", &["-c:a", "aac"]),
        ("tone.ogg", &["-c:a", "libvorbis"]),
    ] {
        let source = setup.tone(name, 4, args);
        let first = ingest(&setup, &source).unwrap();
        let stored = setup.path(&format!("stored-{name}"));
        fs::copy(first.path(), &stored).unwrap();
        let second = ingest(&setup, &stored).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_close(second.duration, first.duration.as_secs_f64());
    }
}

#[test]
fn archives_playlists_and_scripts_named_as_audio_are_refused() {
    let Some(setup) = setup() else { return };
    let mp3 = fs::read(setup.tone("tone.mp3", 3, &["-c:a", "libmp3lame"])).unwrap();
    let mut zip = b"PK\x03\x04\x14\x00\x00\x00\x00\x00".to_vec();
    zip.extend(&mp3);
    let cases: [(&str, Vec<u8>); 5] = [
        ("archive.mp3", zip),
        (
            "playlist.mp3",
            b"#EXTM3U\n#EXT-X-TARGETDURATION:10\n#EXTINF:10,\nfile:///etc/passwd\n#EXTINF:10,\nfile:///C:/Windows/win.ini\n#EXT-X-ENDLIST\n".to_vec(),
        ),
        (
            "concat.flac",
            b"ffconcat version 1.0\nfile '/etc/passwd'\nfile 'C:\\Windows\\win.ini'\n".to_vec(),
        ),
        ("page.ogg", b"<html><body>not audio</body></html>".repeat(100)),
        ("empty.wav", Vec::new()),
    ];
    for (name, bytes) in cases {
        let path = setup.path(name);
        fs::write(&path, bytes).unwrap();
        assert_refused_as(&setup, &path, &[Rejection::UnknownFormat]);
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut chunk = u32::try_from(data.len()).unwrap().to_be_bytes().to_vec();
    chunk.extend(kind);
    chunk.extend(data);
    let mut covered = kind.to_vec();
    covered.extend(data);
    chunk.extend(crc32(&covered).to_be_bytes());
    chunk
}

/// A PNG whose header claims 30000 x 30000 pixels: decoding it would need 3.6 GB.
fn bomb_png() -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = 30_000u32.to_be_bytes().to_vec();
    header.extend(30_000u32.to_be_bytes());
    header.extend([8, 6, 0, 0, 0]);
    png.extend(png_chunk(b"IHDR", &header));
    png.extend(png_chunk(
        b"IDAT",
        &[0x78, 0x9C, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
    ));
    png.extend(png_chunk(b"IEND", &[]));
    png
}

/// An ID3v2.3 tag with `picture` as front cover.
fn id3_with_picture(picture: &[u8]) -> Vec<u8> {
    let mut frame = vec![0u8];
    frame.extend(b"image/png\0");
    frame.push(3);
    frame.push(0);
    frame.extend(picture);
    let mut body = b"APIC".to_vec();
    body.extend(u32::try_from(frame.len()).unwrap().to_be_bytes());
    body.extend([0, 0]);
    body.extend(frame);
    let size = u32::try_from(body.len()).unwrap();
    let mut tag = b"ID3\x03\x00\x00".to_vec();
    for shift in [21, 14, 7, 0] {
        tag.push(u8::try_from((size >> shift) & 0x7F).unwrap());
    }
    tag.extend(body);
    tag
}

#[test]
fn a_cover_bomb_is_refused_without_being_decoded() {
    let Some(setup) = setup() else { return };
    let mp3 = setup.tone(
        "tone.mp3",
        3,
        &["-c:a", "libmp3lame", "-id3v2_version", "0"],
    );
    let mut bytes = id3_with_picture(&bomb_png());
    bytes.extend(fs::read(&mp3).unwrap());
    let path = setup.path("bomb.mp3");
    fs::write(&path, bytes).unwrap();
    assert_refused_as(
        &setup,
        &path,
        &[Rejection::CoverTooLarge, Rejection::Unreadable],
    );
}

#[test]
fn files_with_more_pictures_than_allowed_are_refused() {
    let Some(setup) = setup() else { return };
    let tone = setup.tone("tone.mp3", 3, &["-c:a", "libmp3lame"]);
    let picture = setup.path("picture.png");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=green:s=64x64",
        "-frames:v",
        "1",
        picture.to_str().unwrap(),
    ]);
    let many = setup.path("many.mp3");
    let mut args = vec!["-i", tone.to_str().unwrap()];
    for _ in 0..5 {
        args.extend(["-i", picture.to_str().unwrap()]);
    }
    args.extend(["-map", "0:a"]);
    let maps: Vec<String> = (1..=5).map(|input| format!("{input}:v")).collect();
    for map in &maps {
        args.extend(["-map", map.as_str()]);
    }
    args.extend([
        "-c",
        "copy",
        "-disposition:v",
        "attached_pic",
        many.to_str().unwrap(),
    ]);
    setup.ffmpeg(&args);
    assert_refused_as(
        &setup,
        &many,
        &[Rejection::ExtraStreams, Rejection::Unreadable],
    );
}

#[test]
fn files_without_audio_are_refused() {
    let Some(setup) = setup() else { return };
    let header_only = setup.path("header.wav");
    let mut wav = b"RIFF\x24\x00\x00\x00WAVEfmt ".to_vec();
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(44_100u32.to_le_bytes());
    wav.extend((44_100u32 * 4).to_le_bytes());
    wav.extend(4u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(0u32.to_le_bytes());
    fs::write(&header_only, wav).unwrap();
    let silent_flac = setup.path("zero.flac");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=d=1",
        "-t",
        "0",
        "-c:a",
        "flac",
        silent_flac.to_str().unwrap(),
    ]);
    let picture_only = setup.path("picture.mkv");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=blue:s=32x32:d=1",
        "-c:v",
        "mjpeg",
        picture_only.to_str().unwrap(),
    ]);
    for path in [header_only, silent_flac, picture_only] {
        assert_refused_as(
            &setup,
            &path,
            &[
                Rejection::TooShort,
                Rejection::NoAudio,
                Rejection::Unreadable,
                Rejection::Undecodable,
            ],
        );
    }
}

#[test]
fn streams_beyond_one_audio_track_are_refused() {
    let Some(setup) = setup() else { return };
    let with_video = setup.path("video.m4a");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=s=64x64:d=3",
        "-f",
        "lavfi",
        "-i",
        "sine=d=3",
        "-c:v",
        "mpeg4",
        "-c:a",
        "aac",
        with_video.to_str().unwrap(),
    ]);
    // A decoder outside the list ffprobe may use makes the probe fail: unreadable.
    assert_refused_as(
        &setup,
        &with_video,
        &[Rejection::ExtraStreams, Rejection::Unreadable],
    );

    let two_tracks = setup.path("two.mkv");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=f=440:d=3",
        "-f",
        "lavfi",
        "-i",
        "sine=f=880:d=3",
        "-map",
        "0",
        "-map",
        "1",
        "-c:a",
        "flac",
        two_tracks.to_str().unwrap(),
    ]);
    assert_refused_as(&setup, &two_tracks, &[Rejection::MultipleAudioStreams]);

    let subtitles = setup.path("subtitles.srt");
    fs::write(&subtitles, "1\n00:00:00,000 --> 00:00:02,000\nhello\n").unwrap();
    let with_subtitles = setup.path("subtitled.mkv");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=d=3",
        "-i",
        subtitles.to_str().unwrap(),
        "-c:a",
        "flac",
        "-c:s",
        "srt",
        with_subtitles.to_str().unwrap(),
    ]);
    assert_refused_as(
        &setup,
        &with_subtitles,
        &[Rejection::ExtraStreams, Rejection::Unreadable],
    );
}

#[test]
fn codecs_outside_the_supported_set_are_refused() {
    let Some(setup) = setup() else { return };
    let ac3 = setup.tone("tone.mkv", 3, &["-c:a", "ac3"]);
    assert_refused_as(
        &setup,
        &ac3,
        &[Rejection::UnsupportedCodec, Rejection::Unreadable],
    );
    let mp2 = setup.tone("tone.mp2", 3, &["-c:a", "mp2"]);
    assert_refused_as(&setup, &mp2, &[Rejection::UnknownFormat]);
}

#[test]
fn flac_deeper_than_the_reencode_keeps_is_refused() {
    let Some(setup) = setup() else { return };
    let deep = setup.path("deep32.flac");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "anoisesrc=d=3:c=white:r=48000:a=0.5",
        "-ac",
        "2",
        "-c:a",
        "flac",
        "-sample_fmt",
        "s32",
        "-strict",
        "experimental",
        deep.to_str().unwrap(),
    ]);
    assert_eq!(setup.probe_entry(&deep, "stream=bits_per_raw_sample"), "32");
    assert_refused_as(&setup, &deep, &[Rejection::UnsupportedAudio]);
}

#[test]
fn flac_at_a_rate_the_player_cannot_decode_is_refused() {
    let Some(setup) = setup() else { return };
    let fast = setup.path("fast.flac");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:sample_rate=705600:duration=2",
        "-c:a",
        "flac",
        fast.to_str().unwrap(),
    ]);
    assert_eq!(setup.probe_entry(&fast, "stream=sample_rate"), "705600");
    assert_refused_as(&setup, &fast, &[Rejection::UnsupportedAudio]);
}

#[test]
fn a_conversion_that_grows_past_the_size_limit_is_stopped_and_refused() {
    let Some(setup) = setup_with(Limits {
        max_bytes: 200_000,
        ..Limits::default()
    }) else {
        return;
    };
    // Opus at 10 kbit/s becomes an MP3 many times its size.
    let opus = setup.path("small.opus");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "anoisesrc=d=60:c=white:r=48000",
        "-ac",
        "2",
        "-c:a",
        "libopus",
        "-b:a",
        "10k",
        opus.to_str().unwrap(),
    ]);
    assert!(fs::metadata(&opus).unwrap().len() < 200_000);
    assert_refused_as(&setup, &opus, &[Rejection::TooLarge]);
}

#[test]
fn files_over_the_size_limit_are_refused_before_they_are_read() {
    let Some(setup) = setup_with(Limits {
        max_bytes: 10_000,
        ..Limits::default()
    }) else {
        return;
    };
    let flac = setup.tone("tone.flac", 3, &["-c:a", "flac"]);
    assert_refused_as(&setup, &flac, &[Rejection::TooLarge]);
}
