// SPDX-License-Identifier: GPL-3.0-or-later
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::time::Duration;

use spotless_core::{AudioCheck, AudioCheckError, AudioContainer, DecodedAudio};

use crate::control::PlaybackError;
use crate::decode::Decoder;

/// Audio decoded at the start, in the middle and at the end of a file. The whole stream is
/// demuxed to measure it; decoding all of it would take minutes for long recordings.
const WINDOW: Duration = Duration::from_secs(5);

/// Checks files with the decoder that plays them.
#[derive(Clone, Copy, Debug, Default)]
pub struct DecodeCheck;

impl AudioCheck for DecodeCheck {
    fn check(
        &self,
        path: &Path,
        container: AudioContainer,
    ) -> Result<DecodedAudio, AudioCheckError> {
        // A decoder bug triggered by a hostile file rejects that file instead of ending the
        // import.
        panic::catch_unwind(AssertUnwindSafe(|| check(path, container)))
            .unwrap_or(Err(AudioCheckError::Undecodable))
    }
}

fn check(path: &Path, container: AudioContainer) -> Result<DecodedAudio, AudioCheckError> {
    // The MP4 reader does not seek once it has read to the end of the stream, so the
    // measurement and every window get a reader of their own.
    let open = || Decoder::open(path, container).map_err(error);
    let duration = open()?.measure().map_err(error)?;
    if duration.is_zero() {
        return Err(AudioCheckError::Undecodable);
    }
    let mut format = None;
    let mut samples = Vec::new();
    for start in [
        Duration::ZERO,
        duration / 2,
        duration.saturating_sub(WINDOW),
    ] {
        let mut decoder = open()?;
        if !start.is_zero() {
            decoder.seek(start).map_err(error)?;
        }
        let channels = decoder.channels();
        let wanted = (WINDOW.as_secs_f64() * f64::from(decoder.sample_rate())) as usize;
        let mut frames = 0;
        while frames < wanted && decoder.decode_next(&mut samples).map_err(error)? {
            frames += samples.len() / channels;
        }
        if frames == 0 {
            return Err(AudioCheckError::Undecodable);
        }
        format = Some((decoder.sample_rate(), channels));
    }
    let (sample_rate_hz, channels) = format.ok_or(AudioCheckError::Undecodable)?;
    Ok(DecodedAudio {
        duration,
        sample_rate_hz,
        channels: u8::try_from(channels).map_err(|_| AudioCheckError::Unsupported)?,
    })
}

fn error(error: PlaybackError) -> AudioCheckError {
    match error {
        PlaybackError::FileMissing => AudioCheckError::Missing,
        PlaybackError::UnsupportedFormat => AudioCheckError::Unsupported,
        PlaybackError::DecodeFailed | PlaybackError::DeviceUnavailable => {
            AudioCheckError::Undecodable
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::fixtures::{encode_sine, encode_tone, write_wav};

    const RATE: u32 = 44_100;

    fn assert_close(actual: Duration, expected: Duration, tolerance: Duration) {
        let difference = actual.abs_diff(expected);
        assert!(
            difference <= tolerance,
            "{actual:?} is not within {tolerance:?} of {expected:?}"
        );
    }

    #[test]
    fn a_wav_file_is_measured_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, RATE, 2, u64::from(RATE) * 7, 440.0);
        let decoded = DecodeCheck.check(&path, AudioContainer::Wav).unwrap();
        assert_eq!(decoded.duration, Duration::from_secs(7));
        assert_eq!((decoded.sample_rate_hz, decoded.channels), (RATE, 2));
    }

    #[test]
    fn a_cut_file_is_measured_by_what_is_left_not_by_its_header() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, RATE, 1, u64::from(RATE) * 10, 440.0);
        let bytes = fs::read(&path).unwrap();
        // The header still claims ten seconds; three are left.
        fs::write(&path, &bytes[..44 + RATE as usize * 2 * 3]).unwrap();
        let decoded = DecodeCheck.check(&path, AudioContainer::Wav).unwrap();
        assert_close(
            decoded.duration,
            Duration::from_secs(3),
            Duration::from_millis(50),
        );
    }

    #[test]
    fn encoded_files_are_measured_and_decoded() {
        let dir = tempfile::tempdir().unwrap();
        let cases: [(&str, &[&str], AudioContainer); 5] = [
            ("tone.flac", &["-c:a", "flac"], AudioContainer::Flac),
            (
                "tone.mp3",
                &["-c:a", "libmp3lame", "-b:a", "128k"],
                AudioContainer::Mp3,
            ),
            ("tone.ogg", &["-c:a", "libvorbis"], AudioContainer::Ogg),
            (
                "tone.m4a",
                &["-c:a", "aac", "-b:a", "128k"],
                AudioContainer::M4a,
            ),
            ("tone-alac.m4a", &["-c:a", "alac"], AudioContainer::M4a),
        ];
        for (name, args, container) in cases {
            let Some(path) = encode_sine(dir.path(), name, args) else {
                return;
            };
            let decoded = DecodeCheck
                .check(&path, container)
                .unwrap_or_else(|error| panic!("{name}: {error:?}"));
            assert_close(
                decoded.duration,
                Duration::from_secs(2),
                Duration::from_millis(100),
            );
            assert_eq!(decoded.channels, 2, "{name}");
        }
    }

    #[test]
    fn long_files_are_decoded_in_the_middle_and_at_the_end() {
        let dir = tempfile::tempdir().unwrap();
        let cases: [(&str, &[&str], AudioContainer); 3] = [
            (
                "long.m4a",
                &["-c:a", "aac", "-b:a", "128k"],
                AudioContainer::M4a,
            ),
            ("long.mp3", &["-c:a", "libmp3lame"], AudioContainer::Mp3),
            ("long.flac", &["-c:a", "flac"], AudioContainer::Flac),
        ];
        for (name, args, container) in cases {
            let Some(path) = encode_tone(dir.path(), name, 30, args) else {
                return;
            };
            let decoded = DecodeCheck
                .check(&path, container)
                .unwrap_or_else(|error| panic!("{name}: {error:?}"));
            assert_close(
                decoded.duration,
                Duration::from_secs(30),
                Duration::from_millis(100),
            );
        }
    }

    #[test]
    fn files_that_are_missing_or_not_audio_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            DecodeCheck.check(&dir.path().join("absent.flac"), AudioContainer::Flac),
            Err(AudioCheckError::Missing)
        );
        let fake = dir.path().join("fake.mp3");
        fs::write(&fake, b"<html><body>not audio</body></html>".repeat(500)).unwrap();
        assert!(DecodeCheck.check(&fake, AudioContainer::Mp3).is_err());
    }

    #[test]
    fn a_header_without_audio_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.wav");
        write_wav(&path, RATE, 2, 0, 440.0);
        assert!(DecodeCheck.check(&path, AudioContainer::Wav).is_err());
    }
}
