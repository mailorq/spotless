// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;
use spotless_sidecar::{Cancel, RunError, RunLimits, Tool, run};

use crate::detect::SourceFormat;
use crate::error::{IngestError, Rejection};
use crate::policy::Limits;

/// Decoders ffmpeg and ffprobe may open while they read a file: the audio codecs the library
/// accepts and the image codecs of cover art. Every other decoder is out of reach of a
/// hostile file.
pub(crate) const DECODERS: &str = "mp3float,mp3,flac,vorbis,opus,aac,alac,pcm_s16le,pcm_s24le,\
pcm_s32le,pcm_f32le,pcm_f64le,pcm_u8,png,mjpeg";
/// The largest single block ffmpeg and ffprobe may allocate; a forged picture or frame size
/// cannot make them reserve more.
pub(crate) const MAX_ALLOC: &str = "268435456";
/// Only the fields the acceptance rules need, and of the tags only those a track keeps, so
/// comments, lyrics and pictures stay out of the output.
const ENTRIES: &str = "stream=index,codec_type,codec_name,profile,sample_rate,channels,bit_rate,\
bits_per_raw_sample,start_time,duration,width,height:stream_disposition=attached_pic:format=duration,\
bit_rate";
/// Tag values are free text of the file's choosing; a file whose kept tags exceed this is
/// refused like any other output overflow.
const MAX_OUTPUT: usize = 4 << 20;
const MAX_ERRORS: usize = 64 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StreamKind {
    Audio,
    Video,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stream {
    pub(crate) index: u32,
    pub(crate) kind: StreamKind,
    pub(crate) codec: String,
    pub(crate) profile: Option<String>,
    pub(crate) sample_rate: Option<u32>,
    pub(crate) channels: Option<u32>,
    /// Significant bits per sample, where the codec states them.
    pub(crate) bits: Option<u32>,
    /// The timestamp of the first sample, where it is positive.
    pub(crate) start: Option<Duration>,
    pub(crate) duration: Option<Duration>,
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) attached_picture: bool,
    pub(crate) tags: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Probe {
    pub(crate) streams: Vec<Stream>,
    pub(crate) duration: Option<Duration>,
    pub(crate) bit_rate: Option<u64>,
    pub(crate) tags: Vec<(String, String)>,
}

/// The ffmpeg input options shared by probing and remuxing: the demuxer is forced, only
/// local files can be opened, only the listed decoders run, allocations are bounded, and a
/// picture larger than the limit or more pictures than allowed stop the read before
/// anything is decoded.
pub(crate) fn input_args(path: &Path, format: SourceFormat, limits: &Limits) -> Vec<OsString> {
    let demuxer = format.demuxer();
    let max_pixels = limits.max_cover_pixels.to_string();
    let max_streams = (limits.max_covers + 1).to_string();
    let mut args: Vec<OsString> = [
        "-max_alloc",
        MAX_ALLOC,
        "-max_pixels",
        &max_pixels,
        "-max_streams",
        &max_streams,
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        demuxer,
        "-codec_whitelist",
        DECODERS,
        "-f",
        demuxer,
        "-i",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    args.push(file_url(path));
    args
}

/// A path for ffmpeg's `file` protocol. Without the prefix ffmpeg would read a name that
/// contains a colon as a protocol of its own.
pub(crate) fn file_url(path: &Path) -> OsString {
    let mut url = OsString::from("file:");
    url.push(path.as_os_str());
    url
}

pub(crate) fn probe(
    ffprobe: &Tool,
    path: &Path,
    format: SourceFormat,
    temp: &Path,
    limits: &Limits,
    cancel: &Cancel,
) -> Result<Probe, IngestError> {
    let tag_keys = spotless_metadata::TAG_KEYS.join(",");
    let entries = format!("{ENTRIES}:format_tags={tag_keys}:stream_tags={tag_keys}");
    let options = ["-show_entries", &entries];
    show(ffprobe, path, format, &options, temp, limits, cancel)
}

/// The stream of the picture the file marks as its front cover. ffmpeg gives the kind of a
/// picture as the tag `comment`; asked for the audio as well, that could be a long text.
pub(crate) fn front_cover(
    ffprobe: &Tool,
    path: &Path,
    format: SourceFormat,
    temp: &Path,
    limits: &Limits,
    cancel: &Cancel,
) -> Result<Option<u32>, IngestError> {
    let options = [
        "-select_streams",
        "v",
        "-show_entries",
        "stream=index:stream_tags=comment",
    ];
    let pictures = show(ffprobe, path, format, &options, temp, limits, cancel)?;
    Ok(front_cover_of(&pictures))
}

fn front_cover_of(pictures: &Probe) -> Option<u32> {
    let front = |(key, value): &(String, String)| {
        key.eq_ignore_ascii_case("comment") && value == "Cover (front)"
    };
    pictures
        .streams
        .iter()
        .find(|stream| stream.tags.iter().any(front))
        .map(|stream| stream.index)
}

fn show(
    ffprobe: &Tool,
    path: &Path,
    format: SourceFormat,
    options: &[&str],
    temp: &Path,
    limits: &Limits,
    cancel: &Cancel,
) -> Result<Probe, IngestError> {
    let mut args: Vec<OsString> = ["-hide_banner", "-loglevel", "error"]
        .iter()
        .map(OsString::from)
        .collect();
    args.extend(input_args(path, format, limits));
    args.extend(["-of", "json"].iter().chain(options).map(OsString::from));
    let args: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let run_limits = RunLimits {
        timeout: limits.probe_timeout,
        max_stdout: MAX_OUTPUT,
        max_stderr: MAX_ERRORS,
    };
    let output = run(ffprobe, &args, temp, &run_limits, cancel).map_err(run_error)?;
    if !output.status.success() {
        return Err(Rejection::Unreadable.into());
    }
    parse(&output.stdout).ok_or(IngestError::Rejected(Rejection::Unreadable))
}

/// Maps a failed run: running out of time or output is the file's doing, the rest is not.
pub(crate) fn run_error(error: RunError) -> IngestError {
    match error {
        RunError::TimedOut => Rejection::TimedOut.into(),
        RunError::OutputTooLarge => Rejection::Unreadable.into(),
        RunError::Cancelled => IngestError::Cancelled,
        other => IngestError::Tool(other),
    }
}

#[derive(Deserialize)]
struct ProbeJson {
    #[serde(default)]
    streams: Vec<StreamJson>,
    format: Option<FormatJson>,
}

#[derive(Deserialize)]
struct StreamJson {
    index: u32,
    codec_type: Option<String>,
    codec_name: Option<String>,
    profile: Option<String>,
    sample_rate: Option<String>,
    channels: Option<u32>,
    bits_per_raw_sample: Option<String>,
    start_time: Option<String>,
    duration: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    disposition: Option<DispositionJson>,
    #[serde(default)]
    tags: HashMap<String, String>,
}

#[derive(Deserialize)]
struct DispositionJson {
    #[serde(default)]
    attached_pic: u8,
}

#[derive(Deserialize)]
struct FormatJson {
    duration: Option<String>,
    bit_rate: Option<String>,
    #[serde(default)]
    tags: HashMap<String, String>,
}

pub(crate) fn parse(json: &[u8]) -> Option<Probe> {
    let probe: ProbeJson = serde_json::from_slice(json).ok()?;
    let streams = probe
        .streams
        .into_iter()
        .map(|stream| Stream {
            index: stream.index,
            kind: match stream.codec_type.as_deref() {
                Some("audio") => StreamKind::Audio,
                Some("video") => StreamKind::Video,
                _ => StreamKind::Other,
            },
            codec: stream.codec_name.unwrap_or_default(),
            profile: stream.profile,
            sample_rate: stream.sample_rate.and_then(|value| value.parse().ok()),
            channels: stream.channels,
            bits: stream
                .bits_per_raw_sample
                .and_then(|value| value.parse().ok()),
            start: stream.start_time.as_deref().and_then(seconds),
            duration: stream.duration.as_deref().and_then(seconds),
            width: stream.width,
            height: stream.height,
            attached_picture: stream
                .disposition
                .is_some_and(|disposition| disposition.attached_pic == 1),
            tags: stream.tags.into_iter().collect(),
        })
        .collect();
    let mut format = probe.format;
    let tags = format
        .as_mut()
        .map(|format| std::mem::take(&mut format.tags).into_iter().collect())
        .unwrap_or_default();
    Some(Probe {
        streams,
        tags,
        duration: format
            .as_ref()
            .and_then(|format| format.duration.as_deref())
            .and_then(seconds),
        bit_rate: format
            .and_then(|format| format.bit_rate)
            .and_then(|value| value.parse().ok()),
    })
}

/// Seconds as ffprobe prints them; negative, infinite and absurd values count as unknown.
fn seconds(value: &str) -> Option<Duration> {
    let seconds: f64 = value.parse().ok()?;
    (seconds.is_finite() && (0.0..1e9).contains(&seconds)).then(|| Duration::from_secs_f64(seconds))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "programs": [],
        "stream_groups": [],
        "streams": [
            {"index": 0, "codec_name": "mp3", "codec_type": "audio", "sample_rate": "44100",
             "channels": 2, "bit_rate": "192000", "duration": "61.5", "bits_per_raw_sample": "24",
             "start_time": "0.025057",
             "disposition": {"attached_pic": 0}, "tags": {"TITLE": "From the stream"}},
            {"index": 1, "codec_name": "png", "codec_type": "video", "width": 600,
             "height": 600, "disposition": {"attached_pic": 1}}
        ],
        "format": {"duration": "61.512", "bit_rate": "195000", "tags": {"artist": "One;Two"}}
    }"#;

    #[test]
    fn streams_and_format_are_read() {
        let probe = parse(SAMPLE.as_bytes()).unwrap();
        assert_eq!(probe.streams.len(), 2);
        let audio = &probe.streams[0];
        assert_eq!(audio.kind, StreamKind::Audio);
        assert_eq!(audio.codec, "mp3");
        assert_eq!(audio.sample_rate, Some(44_100));
        assert_eq!(audio.channels, Some(2));
        assert_eq!(audio.bits, Some(24));
        assert_eq!(audio.duration, Some(Duration::from_millis(61_500)));
        assert_eq!(audio.start, Some(Duration::from_micros(25_057)));
        let cover = &probe.streams[1];
        assert_eq!(cover.kind, StreamKind::Video);
        assert!(cover.attached_picture);
        assert_eq!((cover.width, cover.height), (Some(600), Some(600)));
        assert_eq!(probe.duration, Some(Duration::from_millis(61_512)));
        assert_eq!(probe.bit_rate, Some(195_000));
        assert_eq!(probe.tags, [("artist".to_owned(), "One;Two".to_owned())]);
        assert_eq!(
            audio.tags,
            [("TITLE".to_owned(), "From the stream".to_owned())]
        );
        assert!(cover.tags.is_empty());
    }

    #[test]
    fn missing_and_unusable_values_are_unknown() {
        let probe = parse(
            br#"{"streams": [{"index": 0, "codec_type": "data", "duration": "-3",
                "start_time": "-0.0065",
                "sample_rate": "N/A"}],
                "format": {"duration": "inf", "bit_rate": "N/A"}}"#,
        )
        .unwrap();
        let stream = &probe.streams[0];
        assert_eq!(stream.kind, StreamKind::Other);
        assert_eq!(stream.codec, "");
        assert_eq!((stream.duration, stream.sample_rate), (None, None));
        assert_eq!(stream.start, None);
        assert!(!stream.attached_picture);
        assert_eq!((probe.duration, probe.bit_rate), (None, None));
        assert_eq!(parse(b"{}").unwrap().streams, Vec::new());
    }

    #[test]
    fn the_front_cover_is_known_by_its_kind() {
        let front = |json: &str| front_cover_of(&parse(json.as_bytes()).unwrap());
        assert_eq!(
            front(
                r#"{"streams": [{"index": 1, "tags": {"comment": "Cover (back)"}}, {"index": 2},
                    {"index": 3, "tags": {"comment": "Cover (front)"}}]}"#
            ),
            Some(3)
        );
        assert_eq!(
            front(r#"{"streams": [{"index": 1, "tags": {"title": "Cover (front)"}}]}"#),
            None
        );
        assert_eq!(front("{}"), None);
    }

    #[test]
    fn output_that_is_not_json_is_refused() {
        for bad in [&b""[..], b"[]", b"{\"streams\": 3}", b"<html>"] {
            assert!(parse(bad).is_none(), "{}", String::from_utf8_lossy(bad));
        }
    }

    #[test]
    fn input_paths_go_through_the_file_protocol_with_a_forced_demuxer() {
        let limits = Limits {
            max_cover_pixels: 1234,
            max_covers: 2,
            ..Limits::default()
        };
        let args = input_args(Path::new("concat:a|b"), SourceFormat::Mp4, &limits);
        let text: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(text.last().unwrap(), "file:concat:a|b");
        let position = |flag: &str| text.iter().position(|arg| arg == flag).unwrap();
        assert_eq!(text[position("-f") + 1], "mov");
        assert_eq!(text[position("-format_whitelist") + 1], "mov");
        assert_eq!(text[position("-protocol_whitelist") + 1], "file");
        assert_eq!(text[position("-max_alloc") + 1], MAX_ALLOC);
        assert_eq!(text[position("-max_pixels") + 1], "1234");
        assert_eq!(text[position("-max_streams") + 1], "3");
        assert!(position("-max_streams") < position("-i"));
        assert!(position("-f") < position("-i"));
    }
}
