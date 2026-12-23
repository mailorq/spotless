// SPDX-License-Identifier: GPL-3.0-or-later
mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Setup, setup, setup_with};
use spotless_core::AudioContainer;
use spotless_ingest::{Cover, IngestError, Ingested, Limits, Rejection, StorageMode};
use spotless_sidecar::Cancel;

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const WHITE: [u8; 3] = [255, 255, 255];

/// A picture whose left half is `left` and right half `right`.
fn halves(setup: &Setup, name: &str, size: [u32; 2], [left, right]: [&str; 2]) -> PathBuf {
    let path = setup.path(name);
    let half = |color| format!("color=c={color}:s={}x{},format=rgba", size[0] / 2, size[1]);
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        &half(left),
        "-f",
        "lavfi",
        "-i",
        &half(right),
        "-filter_complex",
        "hstack",
        "-frames:v",
        "1",
        path.to_str().unwrap(),
    ]);
    path
}

fn plain(setup: &Setup, name: &str, size: [u32; 2]) -> PathBuf {
    let path = setup.path(name);
    let source = format!("color=c=red:s={}x{}", size[0], size[1]);
    let target = path.to_str().unwrap();
    setup.ffmpeg(&["-f", "lavfi", "-i", &source, "-frames:v", "1", target]);
    path
}

fn cover(setup: &Setup, picture: &Path) -> Result<Cover, IngestError> {
    let picture = setup.ingest.picture(picture, &Cancel::new())?;
    setup.ingest.cover(picture.path(), &Cancel::new())
}

fn side(setup: &Setup, path: &Path) -> [u32; 2] {
    let size = setup.probe_entry(path, "stream=width,height");
    let mut sides = size.lines().map(|line| line.trim().parse().unwrap());
    [sides.next().unwrap(), sides.next().unwrap()]
}

/// The colour at the given place, counted in quarters of the sides.
fn colour(setup: &Setup, path: &Path, [x, y]: [u32; 2]) -> [u8; 3] {
    let raw = setup.path("pixel.rgb");
    let filter = format!("crop=1:1:iw*{x}/4:ih*{y}/4:exact=1,format=rgb24");
    setup.ffmpeg(&[
        "-i",
        path.to_str().unwrap(),
        "-vf",
        &filter,
        "-f",
        "rawvideo",
        raw.to_str().unwrap(),
    ]);
    fs::read(raw).unwrap().try_into().unwrap()
}

fn assert_colour(actual: [u8; 3], expected: [u8; 3], what: &str) {
    let close = actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 24);
    assert!(close, "{what}: {actual:?} is not {expected:?}");
}

fn ingest(setup: &Setup, source: &Path) -> Ingested {
    setup
        .ingest
        .ingest_file(source, None, StorageMode::Original, &Cancel::new())
        .unwrap_or_else(|error| panic!("{}: {error}", source.display()))
}

/// Puts `pictures`, each with its kind, next to the audio of `tone`.
fn with_pictures(setup: &Setup, name: &str, tone: &Path, pictures: &[(&Path, &str)]) -> PathBuf {
    let path = setup.path(name);
    let mut args: Vec<String> = vec!["-i".into(), tone.to_str().unwrap().into()];
    for (picture, _) in pictures {
        args.extend(["-i".into(), picture.to_str().unwrap().into()]);
    }
    args.extend(["-map".into(), "0:a".into()]);
    for (index, (_, kind)) in pictures.iter().enumerate() {
        args.extend(["-map".into(), format!("{}:v", index + 1)]);
        args.extend([
            format!("-metadata:s:v:{index}"),
            format!("comment={kind}"),
            format!("-disposition:v:{index}"),
            "attached_pic".into(),
        ]);
    }
    args.extend(["-c".into(), "copy".into(), path.to_str().unwrap().into()]);
    setup.ffmpeg(&args.iter().map(String::as_str).collect::<Vec<_>>());
    path
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let group = (0..3).fold(0, |group, index| {
            group << 8 | u32::from(chunk.get(index).copied().unwrap_or(0))
        });
        for index in 0..4 {
            text.push(if index <= chunk.len() {
                char::from(DIGITS[(group >> (18 - 6 * index) & 63) as usize])
            } else {
                '='
            });
        }
    }
    text
}

/// An Ogg file carries a picture as a FLAC picture block in a comment.
fn ogg_with_picture(setup: &Setup, name: &str, codec: &str, picture: &Path) -> PathBuf {
    let data = fs::read(picture).unwrap();
    let mut block = 3u32.to_be_bytes().to_vec();
    block.extend(9u32.to_be_bytes());
    block.extend(b"image/png");
    block.extend([0; 20]);
    block.extend(u32::try_from(data.len()).unwrap().to_be_bytes());
    block.extend(data);
    let metadata = setup.path("picture.txt");
    let value = base64(&block).replace('=', "\\=");
    fs::write(
        &metadata,
        format!(";FFMETADATA1\nMETADATA_BLOCK_PICTURE={value}\n"),
    )
    .unwrap();
    let path = setup.path(name);
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=duration=3",
        "-i",
        metadata.to_str().unwrap(),
        "-map",
        "0:a",
        "-map_metadata",
        "1",
        "-map_metadata:s:a",
        "1:g",
        "-c:a",
        codec,
        path.to_str().unwrap(),
    ]);
    path
}

#[test]
fn every_container_hands_out_its_picture_and_keeps_its_audio() {
    let Some(setup) = setup() else { return };
    let picture = halves(&setup, "cover.png", [300, 200], ["red", "blue"]);
    let expected = fs::read(&picture).unwrap();
    let front: &[(&Path, &str)] = &[(&picture, "Cover (front)")];
    for (name, codec) in [
        ("plain.mp3", "libmp3lame"),
        ("plain.flac", "flac"),
        ("plain.m4a", "aac"),
    ] {
        let tone = setup.tone(name, 3, &["-c:a", codec]);
        let tagged = with_pictures(&setup, &format!("tagged-{name}"), &tone, front);
        let [without, with] = [&tone, &tagged].map(|source| ingest(&setup, source));
        assert_eq!(without.picture(), None, "{name}");
        assert_eq!(fs::read(with.picture().unwrap()).unwrap(), expected);
        let audio = |file: &Ingested| fs::read(file.path()).unwrap();
        assert!(audio(&with) == audio(&without), "{name}: the audio differs");
    }

    let matroska = setup.path("tagged.mka");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=duration=3",
        "-attach",
        picture.to_str().unwrap(),
        "-metadata:s:t",
        "mimetype=image/png",
        "-metadata:s:t",
        "filename=cover.png",
        "-c:a",
        "libvorbis",
        matroska.to_str().unwrap(),
    ]);
    let vorbis = ogg_with_picture(&setup, "tagged.ogg", "libvorbis", &picture);
    let opus = ogg_with_picture(&setup, "tagged.opus", "libopus", &picture);
    for (source, container) in [
        (matroska, AudioContainer::Ogg),
        (vorbis, AudioContainer::Ogg),
        (opus, AudioContainer::Mp3),
    ] {
        let ingested = ingest(&setup, &source);
        let name = source.display();
        assert_eq!(ingested.audio.container, container, "{name}");
        let handed_out = fs::read(ingested.picture().unwrap()).unwrap();
        assert!(handed_out == expected, "{name}: another picture");
    }
}

#[test]
fn the_front_cover_is_taken_before_other_pictures_and_else_the_first() {
    let Some(setup) = setup() else { return };
    let tone = setup.tone("tone.mp3", 3, &["-c:a", "libmp3lame"]);
    let [one, two] = [("one.png", 32), ("two.png", 48)].map(|(name, side)| {
        let path = plain(&setup, name, [side, side]);
        (fs::read(&path).unwrap(), path)
    });
    for (kinds, expected) in [
        (["Cover (back)", "Cover (front)"], &two.0),
        (["Cover (front)", "Cover (front)"], &one.0),
        (["Cover (back)", "Artist/performer"], &one.0),
    ] {
        let pictures = [(&*one.1, kinds[0]), (&*two.1, kinds[1])];
        let source = with_pictures(&setup, "two.mp3", &tone, &pictures);
        let ingested = ingest(&setup, &source);
        let handed_out = fs::read(ingested.picture().unwrap()).unwrap();
        assert!(handed_out == *expected, "{kinds:?}");
    }
}

#[test]
fn a_cover_is_the_square_in_the_middle_in_two_sizes() {
    let Some(setup) = setup() else { return };
    let halved = |name: &str, size| halves(&setup, name, size, ["red", "blue"]);
    for (picture, full, small) in [
        (halved("wide.png", [2000, 1000]), 640, 128),
        (halved("tall.png", [900, 1600]), 640, 128),
        (halved("jpeg.jpg", [700, 700]), 640, 128),
        (halved("still.webp", [800, 800]), 640, 128),
        (halved("middle.png", [300, 200]), 200, 128),
        (halved("tiny.png", [8, 6]), 6, 6),
    ] {
        let name = picture.display().to_string();
        let cover = cover(&setup, &picture).unwrap_or_else(|error| panic!("{name}: {error}"));
        for (path, expected) in [(cover.full(), full), (cover.small(), small)] {
            assert_eq!(side(&setup, path), [expected; 2], "{name}");
            assert_colour(colour(&setup, path, [0, 2]), RED, &name);
            assert_colour(colour(&setup, path, [3, 2]), BLUE, &name);
        }
    }
    for size in [[1, 1], [10_000, 10], [10, 10_000]] {
        let picture = plain(&setup, "extreme.png", size);
        let cover = cover(&setup, &picture).unwrap_or_else(|error| panic!("{size:?}: {error}"));
        let short = size[0].min(size[1]);
        assert_eq!(side(&setup, cover.full()), [short; 2]);
        assert_eq!(side(&setup, cover.small()), [short; 2]);
    }
    assert!(setup.leftovers().is_empty());
}

#[test]
fn transparent_parts_become_white_and_metadata_does_not_reach_the_cover() {
    let Some(setup) = setup() else { return };
    let clear = halves(&setup, "clear.png", [400, 400], ["red", "blue@0.0"]);
    let cover = |picture: &Path| cover(&setup, picture).unwrap();
    let made = cover(&clear);
    assert_colour(colour(&setup, made.full(), [0, 2]), RED, "opaque");
    assert_colour(colour(&setup, made.full(), [3, 2]), WHITE, "transparent");

    // A JPEG with a comment segment right after its start.
    let noted = halves(&setup, "noted.jpg", [400, 400], ["red", "blue"]);
    let mut source = fs::read(&noted).unwrap();
    let comment = b"\xFF\xFE\x00\x0FSECRET-MARKER";
    source.splice(2..2, comment.iter().copied());
    fs::write(&noted, source).unwrap();
    let made = [cover(&noted), cover(&noted)];
    let [first, second] = made
        .each_ref()
        .map(|cover| [cover.full(), cover.small()].map(|path| fs::read(path).unwrap()));
    assert!(first == second, "the same picture gives the same bytes");
    assert!(!common::contains(&first[0], b"SECRET-MARKER"));
}

#[test]
fn a_picture_that_cannot_be_read_gives_no_cover() {
    let Some(setup) = setup() else { return };
    let png = halves(&setup, "good.png", [600, 600], ["red", "blue"]);
    let animated = setup.path("animated.webp");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=s=64x64:d=1:r=4",
        "-c:v",
        "libwebp_anim",
        animated.to_str().unwrap(),
    ]);
    let huge = plain(&setup, "huge.png", [6000, 5000]);
    let written = |name: &str, bytes: &[u8]| {
        let path = setup.path(name);
        fs::write(&path, bytes).unwrap();
        path
    };
    let good = fs::read(&png).unwrap();
    let cut = written("cut.png", &good[..good.len() / 2]);
    let head = written("head.png", &good[..8]);
    for picture in [animated, huge, cut, head] {
        let result = cover(&setup, &picture);
        assert!(
            matches!(result, Err(IngestError::Rejected(Rejection::Unreadable))),
            "{}: {result:?}",
            picture.display()
        );
    }
    let playlist = b"#EXTM3U\n#EXTINF:1,\nfile:///C:/Windows/win.ini\n";
    for (name, bytes) in [
        ("empty.png", &b""[..]),
        ("page.png", b"<html><img src=x></html>"),
        ("list.jpg", playlist),
        ("drawing.svg", b"<svg xmlns='http://www.w3.org/2000/svg'/>"),
    ] {
        let result = cover(&setup, &written(name, bytes));
        assert!(
            matches!(result, Err(IngestError::Rejected(Rejection::UnknownFormat))),
            "{name}: {result:?}"
        );
    }
    assert!(setup.leftovers().is_empty());
}

#[test]
fn a_damaged_or_oversized_picture_does_not_refuse_the_file_it_is_in() {
    let limits = Limits {
        max_picture_bytes: 20_000,
        ..Limits::default()
    };
    let Some(setup) = setup_with(limits) else {
        return;
    };
    let tone = setup.tone("tone.mp3", 3, &["-c:a", "libmp3lame"]);
    let large = setup.path("large.png");
    setup.ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "color=c=gray:s=300x300,noise=alls=100",
        "-frames:v",
        "1",
        large.to_str().unwrap(),
    ]);
    assert!(fs::metadata(&large).unwrap().len() > 20_000);
    let source = with_pictures(&setup, "large.mp3", &tone, &[(&large, "Cover (front)")]);
    assert_eq!(ingest(&setup, &source).picture(), None);
    assert!(matches!(
        setup.ingest.picture(&large, &Cancel::new()),
        Err(IngestError::Rejected(Rejection::TooLarge))
    ));

    let small = halves(&setup, "small.png", [200, 200], ["red", "blue"]);
    let source = with_pictures(&setup, "damaged.mp3", &tone, &[(&small, "Cover (front)")]);
    let mut bytes = fs::read(&source).unwrap();
    let data = bytes
        .windows(4)
        .position(|window| window == b"IDAT")
        .unwrap();
    bytes[data + 4..data + 24].fill(0xAA);
    fs::write(&source, bytes).unwrap();
    let ingested = ingest(&setup, &source);
    let result = setup
        .ingest
        .cover(ingested.picture().unwrap(), &Cancel::new());
    assert!(
        matches!(result, Err(IngestError::Rejected(Rejection::Unreadable))),
        "{result:?}"
    );
}

#[test]
fn a_cancelled_cover_leaves_nothing_behind() {
    let Some(setup) = setup() else { return };
    let source = plain(&setup, "cover.png", [100, 100]);
    let picture = setup.ingest.picture(&source, &Cancel::new()).unwrap();
    let cancelled = Cancel::new();
    cancelled.cancel();
    assert!(matches!(
        setup.ingest.picture(&source, &cancelled),
        Err(IngestError::Cancelled)
    ));
    assert!(matches!(
        setup.ingest.cover(picture.path(), &cancelled),
        Err(IngestError::Cancelled)
    ));
    drop(picture);
    assert!(setup.leftovers().is_empty());
}

#[test]
fn every_kind_of_pixel_and_the_orientation_of_a_photo_come_out_right() {
    let Some(setup) = setup() else { return };
    let source = halves(&setup, "source.png", [200, 100], ["red", "blue"]);
    let grey = halves(&setup, "light.png", [200, 100], ["white", "black"]);
    let halves_of = |picture: &Path, places: [[u32; 2]; 2]| {
        let cover = cover(&setup, picture).unwrap();
        assert_eq!(side(&setup, cover.full()), [100, 100]);
        places.map(|place| colour(&setup, cover.full(), place))
    };
    for (format, picture, expected) in [
        ("rgb48be", &source, [RED, BLUE]),
        ("pal8", &source, [RED, BLUE]),
        ("gray", &grey, [WHITE, [0; 3]]),
        ("gray16be", &grey, [WHITE, [0; 3]]),
    ] {
        let path = setup.path(&format!("{format}.png"));
        let [from, to] = [picture, &path].map(|path| path.to_str().unwrap());
        setup.ffmpeg(&["-i", from, "-pix_fmt", format, to]);
        let halves = halves_of(&path, [[1, 2], [3, 2]]);
        for (actual, expected) in halves.into_iter().zip(expected) {
            assert_colour(actual, expected, format);
        }
    }

    // A photo taken with the camera on its side: what is stored on the left belongs on top.
    let photo = halves(&setup, "photo.jpg", [200, 100], ["red", "blue"]);
    let mut exif = b"\xFF\xE1\0\x22Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
    exif.extend(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0");
    let mut bytes = fs::read(&photo).unwrap();
    bytes.splice(2..2, exif);
    fs::write(&photo, bytes).unwrap();
    let [top, bottom] = halves_of(&photo, [[2, 1], [2, 3]]);
    assert_colour(top, RED, "top");
    assert_colour(bottom, BLUE, "bottom");
}

#[test]
fn a_picture_has_at_most_25_megapixels_whatever_its_shape() {
    let Some(setup) = setup() else { return };
    for (size, fits) in [
        ([5000, 5000], true),
        ([6250, 4000], true),
        ([4000, 6250], true),
        ([500, 50_000], true),
        ([5000, 5001], false),
        ([4992, 5009], false),
    ] {
        let picture = plain(&setup, "large.png", size);
        match cover(&setup, &picture) {
            Ok(_) => assert!(fits, "{size:?}"),
            Err(IngestError::Rejected(Rejection::Unreadable)) => assert!(!fits, "{size:?}"),
            Err(error) => panic!("{size:?}: {error}"),
        }
    }
}
