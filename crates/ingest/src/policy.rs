// SPDX-License-Identifier: GPL-3.0-or-later
use std::time::Duration;

use spotless_core::AudioContainer;

use crate::detect::SourceFormat;
use crate::error::Rejection;
use crate::probe::{Probe, StreamKind};

/// Bounds a file must stay within. The defaults leave room for long DJ sets and
/// high-resolution lossless files and refuse what no music file needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max_bytes: u64,
    pub min_duration: Duration,
    pub max_duration: Duration,
    pub min_kbps: u64,
    pub max_kbps: u64,
    /// Width times height of one embedded picture. ffmpeg and ffprobe refuse to decode a
    /// larger one, so a forged size never costs its memory.
    pub max_cover_pixels: u64,
    /// Embedded pictures besides the audio stream. ffprobe and ffmpeg decode every picture
    /// before the rules see them and keep them all in memory at once.
    pub max_covers: usize,
    /// The size of a picture a cover is made from.
    pub max_picture_bytes: u64,
    pub probe_timeout: Duration,
    /// Remuxing and transcoding get at least this long, and more for long files.
    pub min_process_timeout: Duration,
    /// Seconds of audio a conversion must at least handle per second; a slower process
    /// is stopped.
    pub min_speed: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bytes: 2 << 30,
            min_duration: Duration::from_millis(500),
            max_duration: Duration::from_secs(12 * 3600),
            min_kbps: 8,
            // Plain 64-bit samples in eight channels at 768 kHz, the most the other bounds
            // let through.
            max_kbps: 768 * 8 * 64,
            max_cover_pixels: 25_000_000,
            max_covers: 3,
            max_picture_bytes: 32 << 20,
            probe_timeout: Duration::from_secs(30),
            min_process_timeout: Duration::from_secs(60),
            min_speed: 5,
        }
    }
}

/// How accepted audio is stored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StorageMode {
    /// The original stream in a clean container; only streams the player cannot decode are
    /// converted.
    #[default]
    Original,
    /// Everything that is not MP3 is converted to MP3, at the user's request.
    Mp3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    pub(crate) stream: u32,
    pub(crate) codec: String,
    pub(crate) output: AudioContainer,
    pub(crate) transcode: bool,
    /// The length the input claims, when it states one.
    pub(crate) declared: Option<Duration>,
    /// The timestamp of the first sample of the stream.
    pub(crate) start: Duration,
    pub(crate) sample_rate: u32,
    pub(crate) channels: u32,
    pub(crate) bits: Option<u32>,
    /// The streams of the embedded pictures.
    pub(crate) pictures: Vec<u32>,
}

const PCM: [&str; 6] = [
    "pcm_s16le",
    "pcm_s24le",
    "pcm_s32le",
    "pcm_f32le",
    "pcm_f64le",
    "pcm_u8",
];
const COVER_CODECS: [&str; 2] = ["png", "mjpeg"];
const SAMPLE_RATES: std::ops::RangeInclusive<u32> = 8_000..=768_000;
/// ffmpeg encodes FLAC deeper than this only in an experimental mode, and the player's
/// decoding of such streams is not verified, so they are not stored.
const MAX_FLAC_BITS: u32 = 24;
/// The player's FLAC decoder takes no higher rate, the highest a FLAC frame header can state.
const MAX_FLAC_RATE: u32 = 655_350;
const MAX_CHANNELS: u32 = 8;

/// Where an accepted codec is stored and whether it has to be converted first: the player
/// decodes neither Opus nor AAC other than LC in at most two channels.
fn target(
    format: SourceFormat,
    codec: &str,
    profile: Option<&str>,
    channels: Option<u32>,
) -> Option<(AudioContainer, bool)> {
    use SourceFormat::{Flac, Matroska, Mp3, Mp4, Ogg, Wav};
    Some(match (format, codec) {
        (Mp3, "mp3") => (AudioContainer::Mp3, false),
        (Flac | Ogg | Matroska, "flac") => (AudioContainer::Flac, false),
        (Ogg | Matroska, "vorbis") => (AudioContainer::Ogg, false),
        (Ogg | Matroska, "opus") => (AudioContainer::Mp3, true),
        (Mp4 | Matroska, "aac") => match profile {
            Some("LC") if channels.is_some_and(|channels| channels <= 2) => {
                (AudioContainer::M4a, false)
            }
            _ => (AudioContainer::Mp3, true),
        },
        (Mp4, "alac") => (AudioContainer::M4a, false),
        (Wav, codec) if PCM.contains(&codec) => (AudioContainer::Wav, false),
        _ => return None,
    })
}

/// Decides whether a probed file is accepted and how it is stored.
pub(crate) fn plan(
    format: SourceFormat,
    probe: &Probe,
    limits: &Limits,
    mode: StorageMode,
) -> Result<Plan, Rejection> {
    let mut audio = probe
        .streams
        .iter()
        .filter(|stream| stream.kind == StreamKind::Audio);
    let stream = audio.next().ok_or(Rejection::NoAudio)?;
    if audio.next().is_some() {
        return Err(Rejection::MultipleAudioStreams);
    }
    let others: Vec<_> = probe
        .streams
        .iter()
        .filter(|stream| stream.kind != StreamKind::Audio)
        .collect();
    if others.len() > limits.max_covers {
        return Err(Rejection::ExtraStreams);
    }
    for other in &others {
        let cover = other.kind == StreamKind::Video
            && other.attached_picture
            && COVER_CODECS.contains(&other.codec.as_str());
        if !cover {
            return Err(Rejection::ExtraStreams);
        }
        // ffmpeg reports a picture whose stated size it refuses as 0 x 0.
        let pixels = other
            .width
            .zip(other.height)
            .map(|(width, height)| u64::from(width) * u64::from(height))
            .unwrap_or(0);
        if pixels == 0 || pixels > limits.max_cover_pixels {
            return Err(Rejection::CoverTooLarge);
        }
    }

    let (output, transcode) = target(
        format,
        &stream.codec,
        stream.profile.as_deref(),
        stream.channels,
    )
    .ok_or(Rejection::UnsupportedCodec)?;
    let (output, transcode) = match mode {
        StorageMode::Mp3 if output != AudioContainer::Mp3 => (AudioContainer::Mp3, true),
        _ => (output, transcode),
    };
    let sample_rate = stream.sample_rate.ok_or(Rejection::UnsupportedAudio)?;
    let channels = stream.channels.ok_or(Rejection::UnsupportedAudio)?;
    if !SAMPLE_RATES.contains(&sample_rate) || !(1..=MAX_CHANNELS).contains(&channels) {
        return Err(Rejection::UnsupportedAudio);
    }
    if output == AudioContainer::Flac
        && (stream.bits.is_some_and(|bits| bits > MAX_FLAC_BITS) || sample_rate > MAX_FLAC_RATE)
    {
        return Err(Rejection::UnsupportedAudio);
    }

    // A length only the container states (the Matroska segment duration) counts from
    // timestamp zero, not from the first sample.
    let start = stream.start.unwrap_or_default();
    let declared = stream.duration.or(probe
        .duration
        .map(|duration| duration.saturating_sub(start)));
    if let Some(duration) = declared {
        if duration < limits.min_duration {
            return Err(Rejection::TooShort);
        }
        if duration > limits.max_duration {
            return Err(Rejection::TooLong);
        }
    }
    if let Some(bit_rate) = probe.bit_rate
        && !(limits.min_kbps..=limits.max_kbps).contains(&(bit_rate / 1000))
    {
        return Err(Rejection::BitrateOutOfRange);
    }
    Ok(Plan {
        stream: stream.index,
        codec: stream.codec.clone(),
        output,
        transcode,
        declared,
        start,
        sample_rate,
        channels,
        bits: stream.bits,
        pictures: others.iter().map(|picture| picture.index).collect(),
    })
}

/// The container a pool file is read back with.
pub(crate) fn source_format(container: AudioContainer) -> SourceFormat {
    match container {
        AudioContainer::Mp3 => SourceFormat::Mp3,
        AudioContainer::Flac => SourceFormat::Flac,
        AudioContainer::Ogg | AudioContainer::Opus => SourceFormat::Ogg,
        AudioContainer::M4a => SourceFormat::Mp4,
        AudioContainer::Wav => SourceFormat::Wav,
    }
}

pub(crate) fn lossless(codec: &str) -> bool {
    codec == "flac" || codec == "alac" || PCM.contains(&codec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::Stream;

    fn audio(codec: &str) -> Stream {
        Stream {
            index: 0,
            kind: StreamKind::Audio,
            codec: codec.into(),
            profile: None,
            sample_rate: Some(44_100),
            channels: Some(2),
            bits: None,
            start: None,
            duration: Some(Duration::from_secs(180)),
            width: None,
            height: None,
            attached_picture: false,
            tags: Vec::new(),
        }
    }

    fn cover(width: u32, height: u32) -> Stream {
        Stream {
            index: 1,
            kind: StreamKind::Video,
            codec: "mjpeg".into(),
            profile: None,
            sample_rate: None,
            channels: None,
            bits: None,
            start: None,
            duration: None,
            width: Some(width),
            height: Some(height),
            attached_picture: true,
            tags: Vec::new(),
        }
    }

    fn probe(streams: Vec<Stream>) -> Probe {
        Probe {
            streams,
            duration: Some(Duration::from_secs(180)),
            bit_rate: Some(256_000),
            tags: Vec::new(),
        }
    }

    fn decide(format: SourceFormat, streams: Vec<Stream>) -> Result<Plan, Rejection> {
        plan(
            format,
            &probe(streams),
            &Limits::default(),
            StorageMode::Original,
        )
    }

    #[test]
    fn supported_codecs_keep_their_stream_in_a_clean_container() {
        let mut aac = audio("aac");
        aac.profile = Some("LC".into());
        let cases = [
            (SourceFormat::Mp3, audio("mp3"), AudioContainer::Mp3),
            (SourceFormat::Flac, audio("flac"), AudioContainer::Flac),
            (SourceFormat::Ogg, audio("vorbis"), AudioContainer::Ogg),
            (SourceFormat::Matroska, audio("vorbis"), AudioContainer::Ogg),
            (SourceFormat::Mp4, aac.clone(), AudioContainer::M4a),
            (SourceFormat::Matroska, aac, AudioContainer::M4a),
            (SourceFormat::Mp4, audio("alac"), AudioContainer::M4a),
            (SourceFormat::Wav, audio("pcm_s24le"), AudioContainer::Wav),
        ];
        for (format, stream, container) in cases {
            let plan = decide(format, vec![stream]).unwrap();
            assert_eq!(
                (plan.output, plan.transcode),
                (container, false),
                "{format:?}"
            );
        }
    }

    #[test]
    fn streams_the_player_cannot_decode_are_converted_to_mp3() {
        let mut he_aac = audio("aac");
        he_aac.profile = Some("HE-AAC".into());
        let mut surround = audio("aac");
        surround.profile = Some("LC".into());
        surround.channels = Some(6);
        for (format, stream) in [
            (SourceFormat::Ogg, audio("opus")),
            (SourceFormat::Matroska, audio("opus")),
            (SourceFormat::Mp4, he_aac),
            (SourceFormat::Mp4, surround),
        ] {
            let plan = decide(format, vec![stream]).unwrap();
            assert_eq!((plan.output, plan.transcode), (AudioContainer::Mp3, true));
        }
    }

    #[test]
    fn mp3_mode_converts_everything_but_mp3() {
        let limits = Limits::default();
        let flac = plan(
            SourceFormat::Flac,
            &probe(vec![audio("flac")]),
            &limits,
            StorageMode::Mp3,
        )
        .unwrap();
        assert_eq!((flac.output, flac.transcode), (AudioContainer::Mp3, true));
        let mp3 = plan(
            SourceFormat::Mp3,
            &probe(vec![audio("mp3")]),
            &limits,
            StorageMode::Mp3,
        )
        .unwrap();
        assert!(!mp3.transcode);
    }

    #[test]
    fn a_codec_must_belong_to_its_container() {
        for (format, codec) in [
            (SourceFormat::Mp3, "flac"),
            (SourceFormat::Wav, "mp3"),
            (SourceFormat::Mp4, "opus"),
            (SourceFormat::Matroska, "pcm_s16le"),
            (SourceFormat::Ogg, "speex"),
            (SourceFormat::Mp4, "ac3"),
        ] {
            assert_eq!(
                decide(format, vec![audio(codec)]),
                Err(Rejection::UnsupportedCodec),
                "{format:?} {codec}"
            );
        }
    }

    #[test]
    fn exactly_one_audio_stream_and_only_cover_art_besides() {
        assert_eq!(decide(SourceFormat::Mp3, vec![]), Err(Rejection::NoAudio));
        assert_eq!(
            decide(SourceFormat::Mp3, vec![audio("mp3"), audio("mp3")]),
            Err(Rejection::MultipleAudioStreams)
        );
        let plan = decide(SourceFormat::Mp3, vec![audio("mp3"), cover(3000, 3000)]).unwrap();
        assert_eq!((plan.stream, plan.pictures), (0, vec![1]));

        let mut video = cover(1920, 1080);
        video.attached_picture = false;
        let mut subtitle = cover(0, 0);
        subtitle.kind = StreamKind::Other;
        let mut gif = cover(100, 100);
        gif.codec = "gif".into();
        for extra in [video, subtitle, gif] {
            assert_eq!(
                decide(SourceFormat::Mp3, vec![audio("mp3"), extra]),
                Err(Rejection::ExtraStreams)
            );
        }
    }

    #[test]
    fn flac_deeper_than_24_bits_is_refused_unless_it_is_converted() {
        let mut deep = audio("flac");
        deep.bits = Some(32);
        assert_eq!(
            decide(SourceFormat::Flac, vec![deep.clone()]),
            Err(Rejection::UnsupportedAudio)
        );
        let converted = plan(
            SourceFormat::Flac,
            &probe(vec![deep]),
            &Limits::default(),
            StorageMode::Mp3,
        )
        .unwrap();
        assert!(converted.transcode);
        let mut usual = audio("flac");
        usual.bits = Some(24);
        assert_eq!(
            decide(SourceFormat::Flac, vec![usual]).unwrap().bits,
            Some(24)
        );
    }

    #[test]
    fn more_pictures_than_allowed_are_refused() {
        let allowed = Limits::default().max_covers;
        let mut streams = vec![audio("mp3")];
        streams.extend((0..allowed).map(|_| cover(600, 600)));
        assert!(decide(SourceFormat::Mp3, streams.clone()).is_ok());
        streams.push(cover(600, 600));
        assert_eq!(
            decide(SourceFormat::Mp3, streams),
            Err(Rejection::ExtraStreams)
        );
    }

    #[test]
    fn huge_cover_art_and_cover_art_of_unknown_size_are_refused() {
        let mut no_size = cover(100, 100);
        no_size.width = None;
        for picture in [cover(65_535, 65_535), cover(0, 0), no_size] {
            assert_eq!(
                decide(SourceFormat::Mp3, vec![audio("mp3"), picture]),
                Err(Rejection::CoverTooLarge)
            );
        }
    }

    #[test]
    fn flac_above_the_highest_frame_header_rate_is_not_stored_as_flac() {
        let rate = |codec: &str, rate: u32| {
            let mut stream = audio(codec);
            stream.sample_rate = Some(rate);
            stream
        };
        assert!(decide(SourceFormat::Flac, vec![rate("flac", 655_350)]).is_ok());
        assert_eq!(
            decide(SourceFormat::Flac, vec![rate("flac", 705_600)]).unwrap_err(),
            Rejection::UnsupportedAudio
        );
        assert!(decide(SourceFormat::Wav, vec![rate("pcm_s24le", 768_000)]).is_ok());
        let converted = plan(
            SourceFormat::Flac,
            &probe(vec![rate("flac", 705_600)]),
            &Limits::default(),
            StorageMode::Mp3,
        )
        .unwrap();
        assert_eq!(
            (converted.output, converted.transcode),
            (AudioContainer::Mp3, true)
        );
    }

    #[test]
    fn sample_rate_channels_duration_and_bit_rate_are_bounded() {
        let mut fast = audio("flac");
        fast.sample_rate = Some(1_000_000);
        let mut many = audio("flac");
        many.channels = Some(12);
        let mut silent = audio("flac");
        silent.channels = Some(0);
        let mut unknown = audio("flac");
        unknown.sample_rate = None;
        for stream in [fast, many, silent, unknown] {
            assert_eq!(
                decide(SourceFormat::Flac, vec![stream]),
                Err(Rejection::UnsupportedAudio)
            );
        }

        let mut short = audio("flac");
        short.duration = Some(Duration::ZERO);
        assert_eq!(
            decide(SourceFormat::Flac, vec![short]),
            Err(Rejection::TooShort)
        );
        let mut long = audio("flac");
        long.duration = Some(Duration::from_secs(13 * 3600));
        assert_eq!(
            decide(SourceFormat::Flac, vec![long]),
            Err(Rejection::TooLong)
        );

        let mut slow = probe(vec![audio("mp3")]);
        slow.bit_rate = Some(1_000);
        assert_eq!(
            plan(
                SourceFormat::Mp3,
                &slow,
                &Limits::default(),
                StorageMode::Original
            ),
            Err(Rejection::BitrateOutOfRange)
        );

        let pcm = |bit_rate| {
            let mut stream = audio("pcm_f64le");
            stream.sample_rate = Some(768_000);
            stream.channels = Some(8);
            let mut probe = probe(vec![stream]);
            probe.bit_rate = Some(bit_rate);
            plan(
                SourceFormat::Wav,
                &probe,
                &Limits::default(),
                StorageMode::Original,
            )
        };
        assert!(pcm(768_000 * 8 * 64).is_ok());
        assert_eq!(
            pcm(768_000 * 8 * 64 + 1_000).unwrap_err(),
            Rejection::BitrateOutOfRange
        );
    }

    #[test]
    fn the_stream_duration_wins_over_the_container_duration() {
        let mut stream = audio("mp3");
        stream.duration = None;
        let from_format = decide(SourceFormat::Mp3, vec![stream]).unwrap();
        assert_eq!(from_format.declared, Some(Duration::from_secs(180)));
        let mut stream = audio("mp3");
        stream.duration = Some(Duration::from_secs(90));
        assert_eq!(
            decide(SourceFormat::Mp3, vec![stream]).unwrap().declared,
            Some(Duration::from_secs(90))
        );
    }

    #[test]
    fn a_container_length_is_counted_from_the_first_sample() {
        let mut late = audio("flac");
        late.duration = None;
        late.start = Some(Duration::from_secs(5));
        let plan = decide(SourceFormat::Matroska, vec![late.clone()]).unwrap();
        assert_eq!(plan.declared, Some(Duration::from_secs(175)));
        assert_eq!(plan.start, Duration::from_secs(5));
        late.duration = Some(Duration::from_secs(170));
        let plan = decide(SourceFormat::Matroska, vec![late]).unwrap();
        assert_eq!(plan.declared, Some(Duration::from_secs(170)));
    }
}
