// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use spotless_core::AudioContainer;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase};

use crate::control::PlaybackError;

/// Packets in a row that may fail to decode or decode to nothing before the stream counts as
/// broken; a damaged stream must not keep the decode thread spinning.
const MAX_BAD_PACKETS: u32 = 64;

/// Reads a pool file and decodes its default audio track to interleaved `f32` samples.
pub(crate) struct Decoder {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    sample_rate: u32,
    channels: usize,
    duration: Option<Duration>,
    /// Frames to drop after an accurate seek landed before the requested position.
    skip_frames: u64,
    /// A seek went past the end of the stream.
    ended: bool,
    bad_packets: u32,
    scratch: Vec<f32>,
    /// Frames decoded while opening, to learn the stream format, and not yet returned.
    pending: Vec<f32>,
}

impl Decoder {
    pub(crate) fn open(path: &Path, container: AudioContainer) -> Result<Self, PlaybackError> {
        let metadata = fs::symlink_metadata(path).map_err(|_| PlaybackError::FileMissing)?;
        if !metadata.is_file() {
            return Err(PlaybackError::FileMissing);
        }
        let file = File::open(path).map_err(|_| PlaybackError::FileMissing)?;
        let stream = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
        let mut hint = Hint::new();
        hint.with_extension(container.extension());
        let reader = symphonia::default::get_probe()
            .probe(
                &hint,
                stream,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|_| PlaybackError::UnsupportedFormat)?;
        let track = reader
            .default_track(TrackType::Audio)
            .ok_or(PlaybackError::UnsupportedFormat)?;
        let Some(CodecParameters::Audio(params)) = track.codec_params.as_ref() else {
            return Err(PlaybackError::UnsupportedFormat);
        };
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(|_| PlaybackError::UnsupportedFormat)?;
        let track_id = track.id;
        let time_base = track.time_base;
        let duration = match (track.num_frames, params.sample_rate) {
            (Some(frames), Some(rate)) if rate > 0 => {
                Some(Duration::from_secs_f64(frames as f64 / f64::from(rate)))
            }
            _ => time_base
                .zip(track.duration)
                .and_then(|(base, duration)| base.calc_duration(duration))
                .and_then(time_to_duration),
        };
        let mut decoder = Self {
            reader,
            decoder,
            track_id,
            time_base,
            sample_rate: 0,
            channels: 0,
            duration,
            skip_frames: 0,
            ended: false,
            bad_packets: 0,
            scratch: Vec::new(),
            pending: Vec::new(),
        };
        // Codec parameters may lack the rate or channel layout; the first decoded packet has both.
        let mut first = Vec::new();
        if !decoder.decode_packet(&mut first)? {
            return Err(PlaybackError::DecodeFailed);
        }
        decoder.pending = first;
        Ok(decoder)
    }

    pub(crate) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub(crate) fn channels(&self) -> usize {
        self.channels
    }

    pub(crate) fn duration(&self) -> Option<Duration> {
        self.duration
    }

    /// Moves to `position`; the next decoded frame is the one at `position`. Seeking past the
    /// end leaves the decoder at the end of the stream.
    pub(crate) fn seek(&mut self, position: Duration) -> Result<(), PlaybackError> {
        self.pending.clear();
        let time = Time::try_from_secs_f64(position.as_secs_f64()).unwrap_or(Time::MAX);
        let seeked = self.reader.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time,
                track_id: Some(self.track_id),
            },
        );
        self.decoder.reset();
        self.ended = false;
        self.skip_frames = 0;
        match seeked {
            Ok(seeked) => {
                let skipped = self.time_base.and_then(|base| {
                    let required = base.calc_time(seeked.required_ts)?;
                    let actual = base.calc_time(seeked.actual_ts)?;
                    Some((required.as_secs_f64() - actual.as_secs_f64()).max(0.0))
                });
                self.skip_frames = skipped.map_or(0, |seconds| {
                    (seconds * f64::from(self.sample_rate)).round() as u64
                });
                Ok(())
            }
            Err(Error::SeekError(_)) => {
                self.ended = true;
                Ok(())
            }
            Err(_) => Err(PlaybackError::DecodeFailed),
        }
    }

    /// Replaces `out` with the next decoded frames. Returns `false` at the end of the stream.
    pub(crate) fn decode_next(&mut self, out: &mut Vec<f32>) -> Result<bool, PlaybackError> {
        if !self.pending.is_empty() {
            std::mem::swap(out, &mut self.pending);
            self.pending.clear();
            return Ok(true);
        }
        loop {
            if self.ended || !self.decode_packet(out)? {
                return Ok(false);
            }
            let frames = (out.len() / self.channels) as u64;
            if self.skip_frames >= frames {
                self.skip_frames -= frames;
                continue;
            }
            if self.skip_frames > 0 {
                let skip = usize::try_from(self.skip_frames).unwrap_or(usize::MAX) * self.channels;
                out.drain(..skip.min(out.len()));
                self.skip_frames = 0;
            }
            return Ok(true);
        }
    }

    fn decode_packet(&mut self, out: &mut Vec<f32>) -> Result<bool, PlaybackError> {
        loop {
            let packet = match self.reader.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(false),
                Err(Error::IoError(error)) if error.kind() == ErrorKind::UnexpectedEof => {
                    return Ok(false);
                }
                Err(_) => return Err(PlaybackError::DecodeFailed),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(buffer) => buffer,
                Err(Error::DecodeError(_) | Error::IoError(_)) => {
                    self.count_bad_packet()?;
                    continue;
                }
                Err(Error::ResetRequired) => {
                    self.decoder.reset();
                    self.count_bad_packet()?;
                    continue;
                }
                Err(_) => return Err(PlaybackError::DecodeFailed),
            };
            let (rate, channels) = (decoded.spec().rate(), decoded.spec().channels().count());
            if decoded.frames() == 0 || rate == 0 || channels == 0 {
                self.count_bad_packet()?;
                continue;
            }
            if self.channels == 0 {
                self.sample_rate = rate;
                self.channels = channels;
            } else if (rate, channels) != (self.sample_rate, self.channels) {
                // A format change inside one file (chained streams) is not supported.
                return Err(PlaybackError::DecodeFailed);
            }
            decoded.copy_to_vec_interleaved(&mut self.scratch);
            std::mem::swap(out, &mut self.scratch);
            self.bad_packets = 0;
            return Ok(true);
        }
    }

    fn count_bad_packet(&mut self) -> Result<(), PlaybackError> {
        self.bad_packets += 1;
        if self.bad_packets > MAX_BAD_PACKETS {
            Err(PlaybackError::DecodeFailed)
        } else {
            Ok(())
        }
    }
}

fn time_to_duration(time: Time) -> Option<Duration> {
    let seconds = time.as_secs_f64();
    (seconds.is_finite() && seconds >= 0.0).then(|| Duration::from_secs_f64(seconds))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{sine, write_wav};

    const RATE: u32 = 44_100;

    fn decode_all(decoder: &mut Decoder) -> Vec<f32> {
        let (mut all, mut chunk) = (Vec::new(), Vec::new());
        while decoder.decode_next(&mut chunk).unwrap() {
            all.extend_from_slice(&chunk);
        }
        all
    }

    #[test]
    fn decodes_every_frame_of_a_wav_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, RATE, 2, RATE as u64, 440.0);
        let mut decoder = Decoder::open(&path, AudioContainer::Wav).unwrap();
        assert_eq!((decoder.sample_rate(), decoder.channels()), (RATE, 2));
        let duration = decoder.duration().unwrap().as_secs_f64();
        assert!((duration - 1.0).abs() < 0.01, "{duration}");
        let samples = decode_all(&mut decoder);
        assert_eq!(samples.len(), RATE as usize * 2);
        for frame in [0u64, 100, 20_000] {
            let expected = sine(frame, RATE, 440.0) as f32;
            let actual = samples[frame as usize * 2];
            assert!(
                (actual - expected).abs() < 1e-3,
                "{frame}: {actual} vs {expected}"
            );
        }
    }

    #[test]
    fn seeking_continues_at_the_requested_frame() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, RATE, 1, RATE as u64 * 2, 300.0);
        let mut decoder = Decoder::open(&path, AudioContainer::Wav).unwrap();
        decoder.seek(Duration::from_millis(1500)).unwrap();
        let samples = decode_all(&mut decoder);
        let start = (RATE as u64 * 3) / 2;
        assert_eq!(samples.len() as u64, RATE as u64 * 2 - start);
        for offset in [0u64, 1, 50] {
            let expected = sine(start + offset, RATE, 300.0) as f32;
            assert!((samples[offset as usize] - expected).abs() < 1e-3);
        }
    }

    #[test]
    fn seeking_past_the_end_ends_the_stream() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, RATE, 1, RATE as u64 / 2, 300.0);
        let mut decoder = Decoder::open(&path, AudioContainer::Wav).unwrap();
        decoder.seek(Duration::from_secs(3600)).unwrap();
        assert!(decode_all(&mut decoder).is_empty());
    }

    #[test]
    fn missing_files_and_directories_are_reported_as_missing() {
        let dir = tempfile::tempdir().unwrap();
        for path in [dir.path().join("absent.flac"), dir.path().to_path_buf()] {
            assert_eq!(
                Decoder::open(&path, AudioContainer::Flac).err(),
                Some(PlaybackError::FileMissing)
            );
        }
    }

    #[test]
    fn files_that_are_not_audio_are_unsupported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fake.mp3");
        fs::write(&path, b"<html><body>not audio</body></html>".repeat(200)).unwrap();
        for container in [
            AudioContainer::Mp3,
            AudioContainer::Opus,
            AudioContainer::M4a,
        ] {
            assert!(Decoder::open(&path, container).is_err(), "{container:?}");
        }
        let empty = dir.path().join("empty.wav");
        fs::write(&empty, b"").unwrap();
        assert!(Decoder::open(&empty, AudioContainer::Wav).is_err());
    }

    #[test]
    fn a_truncated_file_plays_what_it_has_and_ends() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, RATE, 2, RATE as u64, 440.0);
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, &bytes[..bytes.len() / 3]).unwrap();
        let mut decoder = Decoder::open(&path, AudioContainer::Wav).unwrap();
        let samples = decode_all(&mut decoder);
        assert!(!samples.is_empty() && samples.len() < RATE as usize * 2);
    }
}
