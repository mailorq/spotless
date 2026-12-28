// SPDX-License-Identifier: GPL-3.0-or-later
use std::num::NonZero;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use spotless_core::AudioContainer;

use crate::control::PlaybackError;
use crate::decode::Decoder;
use crate::mix::Mix;
use crate::resample::Resampler;
use crate::source::{PlaybackSource, Shared, sanitize};

/// Decoded audio kept ahead of the output, enough to ride out a slow disk.
const BUFFER: Duration = Duration::from_secs(1);
/// How long the decode thread sleeps while the buffer is full.
const FULL_BUFFER_WAIT: Duration = Duration::from_millis(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionStatus {
    Running,
    /// The track played to its end.
    Ended,
    Failed(PlaybackError),
}

/// One track playing from a start position: a decode thread fills a ring buffer that the
/// returned source plays. Seeking or changing tracks starts a new session.
pub(crate) struct Session {
    shared: Arc<Shared>,
    start: Duration,
    output_rate: NonZero<u32>,
    duration: Option<Duration>,
}

impl Session {
    /// Opens the file on the calling thread, so a missing or unsupported file is reported at
    /// once, and decodes the rest on a new thread.
    pub(crate) fn start(
        path: &Path,
        container: AudioContainer,
        start: Duration,
        output_rate: NonZero<u32>,
        output_channels: NonZero<u16>,
        gain: f32,
        paused: bool,
    ) -> Result<(Self, PlaybackSource), PlaybackError> {
        let (decoder, start) = guarded(|| open_at(path, container, start))?;
        let mix = Mix::plan(
            decoder.layout(),
            decoder.channels(),
            usize::from(output_channels.get()),
        );
        let channels = mix.as_ref().map_or(decoder.channels(), Mix::channels);
        let channel_count = u16::try_from(channels)
            .ok()
            .and_then(NonZero::new)
            .ok_or(PlaybackError::UnsupportedFormat)?;
        let resampler = Resampler::new(decoder.sample_rate(), output_rate.get(), channels)?;
        let capacity = (BUFFER.as_secs_f64() * f64::from(output_rate.get())) as usize * channels;
        let (producer, consumer) = rtrb::RingBuffer::new(capacity);
        let shared = Shared::new(gain, paused);
        let duration = decoder.duration();
        let decode_shared = Arc::clone(&shared);
        thread::Builder::new()
            .name("spotless-decode".into())
            .spawn(move || {
                if guarded(|| {
                    decode_loop(decoder, mix, resampler, producer, &decode_shared);
                    Ok(())
                })
                .is_err()
                {
                    decode_shared.fail(PlaybackError::DecodeFailed);
                }
            })
            .map_err(|_| PlaybackError::DecodeFailed)?;
        let source = PlaybackSource::new(consumer, Arc::clone(&shared), channel_count, output_rate);
        Ok((
            Self {
                shared,
                start,
                output_rate,
                duration,
            },
            source,
        ))
    }

    pub(crate) fn position(&self) -> Duration {
        let played = self.shared.frames_played() as f64 / f64::from(self.output_rate.get());
        let position = self.start + Duration::from_secs_f64(played);
        match self.duration {
            Some(duration) => position.min(duration),
            None => position,
        }
    }

    pub(crate) fn duration(&self) -> Option<Duration> {
        self.duration
    }

    pub(crate) fn set_paused(&self, paused: bool) {
        self.shared.set_paused(paused);
    }

    pub(crate) fn set_gain(&self, gain: f32) {
        self.shared.set_gain(gain);
    }

    pub(crate) fn status(&self) -> SessionStatus {
        if let Some(error) = self.shared.failure() {
            SessionStatus::Failed(error)
        } else if self.shared.is_finished() && !self.shared.is_stopped() {
            SessionStatus::Ended
        } else {
            SessionStatus::Running
        }
    }
}

/// Dropping a session fades its source out; the decode thread notices and exits.
impl Drop for Session {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

fn open_at(
    path: &Path,
    container: AudioContainer,
    start: Duration,
) -> Result<(Decoder, Duration), PlaybackError> {
    let mut decoder = Decoder::open(path, container)?;
    let start = match decoder.duration() {
        Some(duration) => start.min(duration),
        None => start,
    };
    if !start.is_zero() {
        decoder.seek(start)?;
    }
    Ok((decoder, start))
}

/// Runs decoding work and turns a panic in it, for example in a decoder library meeting a
/// hostile file, into a failed track instead of a stuck or dead player.
fn guarded<T>(work: impl FnOnce() -> Result<T, PlaybackError>) -> Result<T, PlaybackError> {
    panic::catch_unwind(AssertUnwindSafe(work)).unwrap_or(Err(PlaybackError::DecodeFailed))
}

fn decode_loop(
    mut decoder: Decoder,
    mix: Option<Mix>,
    mut resampler: Resampler,
    mut producer: rtrb::Producer<f32>,
    shared: &Shared,
) {
    let (mut decoded, mut converted) = (Vec::new(), Vec::new());
    loop {
        if shared.is_stopped() {
            return;
        }
        converted.clear();
        let more = match decoder.decode_next(&mut decoded) {
            Ok(true) => {
                // Out-of-range values would also spread through the resampler's filter.
                decoded
                    .iter_mut()
                    .for_each(|sample| *sample = sanitize(*sample));
                if let Some(mix) = &mix {
                    mix.apply(&mut decoded);
                }
                resampler.process(&decoded, &mut converted).map(|()| true)
            }
            Ok(false) => resampler.finish(&mut converted).map(|()| false),
            Err(error) => Err(error),
        };
        let more = match more {
            Ok(more) => more,
            Err(error) => {
                shared.fail(error);
                return;
            }
        };
        if !push_all(&mut producer, &converted, shared) {
            return;
        }
        if !more {
            shared.complete_input();
            return;
        }
    }
}

/// Writes every sample, waiting while the buffer is full. Returns `false` when stopped.
fn push_all(producer: &mut rtrb::Producer<f32>, mut samples: &[f32], shared: &Shared) -> bool {
    loop {
        let (_, rest) = producer.push_partial_slice(samples);
        if rest.is_empty() {
            return true;
        }
        samples = rest;
        if shared.is_stopped() || producer.is_abandoned() {
            return false;
        }
        thread::sleep(FULL_BUFFER_WAIT);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::fixtures::{write_float_wav, write_wav};
    use crate::source::HEADROOM;

    const STEREO: NonZero<u16> = NonZero::new(2).unwrap();

    fn rate(value: u32) -> NonZero<u32> {
        NonZero::new(value).unwrap()
    }

    /// Pulls samples like the audio callback does, until the source ends or time runs out.
    fn drain(source: &mut PlaybackSource) -> Vec<f32> {
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut samples = Vec::new();
        while Instant::now() < deadline {
            match source.next() {
                Some(sample) => samples.push(sample),
                None => return samples,
            }
        }
        panic!("the source did not end");
    }

    #[test]
    fn a_session_plays_the_whole_track_at_the_output_rate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, 44_100, 2, 44_100, 440.0);
        let (session, mut source) = Session::start(
            &path,
            AudioContainer::Wav,
            Duration::ZERO,
            rate(48_000),
            STEREO,
            1.0,
            false,
        )
        .unwrap();
        let samples = drain(&mut source);
        let frames = samples.iter().filter(|s| **s != 0.0).count() / 2;
        assert!((47_000..=48_000).contains(&frames), "{frames}");
        assert_eq!(session.status(), SessionStatus::Ended);
        let position = session.position().as_secs_f64();
        assert!((position - 1.0).abs() < 0.01, "{position}");
    }

    #[test]
    fn a_surround_file_reaches_a_stereo_output_with_its_centre() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("centre.wav");
        // Only the third of six channels, the centre, carries a signal.
        let samples: Vec<f32> = (0..4_800 * 6)
            .map(|index| if index % 6 == 2 { 0.5 } else { 0.0 })
            .collect();
        write_float_wav(&path, 48_000, 6, &samples);
        let (_session, mut source) = Session::start(
            &path,
            AudioContainer::Wav,
            Duration::ZERO,
            rate(48_000),
            STEREO,
            1.0,
            false,
        )
        .unwrap();
        assert_eq!(rodio::Source::channels(&source), STEREO);
        let heard: Vec<f32> = drain(&mut source)
            .into_iter()
            .filter(|sample| *sample != 0.0)
            .collect();
        assert_eq!(heard.len(), 4_800 * 2, "both sides of every frame");
        let peak = heard.iter().fold(0.0f32, |peak, sample| peak.max(*sample));
        assert!((peak - 0.146).abs() < 0.001, "{peak}");
    }

    #[test]
    fn a_session_starts_at_the_requested_position() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, 48_000, 1, 96_000, 440.0);
        let start = Duration::from_millis(1_500);
        let (session, mut source) = Session::start(
            &path,
            AudioContainer::Wav,
            start,
            rate(48_000),
            STEREO,
            1.0,
            false,
        )
        .unwrap();
        assert_eq!(session.position(), start);
        drain(&mut source);
        assert_eq!(session.position(), Duration::from_secs(2));
        assert_eq!(session.duration(), Some(Duration::from_secs(2)));
    }

    #[test]
    fn a_start_past_the_end_ends_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, 48_000, 1, 4_800, 440.0);
        let (session, mut source) = Session::start(
            &path,
            AudioContainer::Wav,
            Duration::from_secs(60),
            rate(48_000),
            STEREO,
            1.0,
            false,
        )
        .unwrap();
        assert!(drain(&mut source).iter().all(|sample| *sample == 0.0));
        assert_eq!(session.status(), SessionStatus::Ended);
        assert_eq!(session.position(), Duration::from_millis(100));
    }

    #[test]
    fn pausing_and_gain_reach_the_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, 48_000, 1, 48_000, 440.0);
        let (session, mut source) = Session::start(
            &path,
            AudioContainer::Wav,
            Duration::ZERO,
            rate(48_000),
            STEREO,
            1.0,
            true,
        )
        .unwrap();
        assert!(source.by_ref().take(2_000).all(|sample| sample == 0.0));
        assert_eq!(session.position(), Duration::ZERO);
        session.set_gain(0.0);
        session.set_paused(false);
        assert!(source.by_ref().take(2_000).all(|sample| sample == 0.0));
        session.set_gain(1.0);
        let deadline = Instant::now() + Duration::from_secs(20);
        // Pull on every pass: the position only moves while samples are taken.
        loop {
            let sample = source.next();
            if !session.position().is_zero() && sample.is_some_and(|sample| sample != 0.0) {
                break;
            }
            assert!(Instant::now() < deadline, "playback did not resume");
        }
        assert_eq!(session.status(), SessionStatus::Running);
    }

    #[test]
    fn a_file_with_out_of_range_values_stays_within_the_headroom_of_the_volume() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.wav");
        let samples: Vec<f32> = (0..44_100 * 2)
            .map(|index| if index % 3 == 0 { 1_000.0 } else { -1_000.0 })
            .collect();
        write_float_wav(&path, 44_100, 2, &samples);
        let gain = 0.001;
        let (_session, mut source) = Session::start(
            &path,
            AudioContainer::Wav,
            Duration::ZERO,
            rate(48_000),
            STEREO,
            gain,
            false,
        )
        .unwrap();
        let output = drain(&mut source);
        let peak = output
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(
            peak > 0.0 && peak <= gain * HEADROOM * 1.5,
            "peak {peak} at gain {gain}"
        );
    }

    #[test]
    fn dropping_a_session_ends_its_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.wav");
        write_wav(&path, 48_000, 2, 480_000, 440.0);
        let (session, mut source) = Session::start(
            &path,
            AudioContainer::Wav,
            Duration::ZERO,
            rate(48_000),
            STEREO,
            1.0,
            false,
        )
        .unwrap();
        source.by_ref().take(1_000).for_each(drop);
        drop(session);
        let rest = drain(&mut source);
        assert!(rest.len() < 2_000, "{}", rest.len());
    }

    #[test]
    fn a_panic_while_decoding_becomes_a_failure() {
        let result: Result<(), PlaybackError> = guarded(|| panic!("decoder bug"));
        assert_eq!(result, Err(PlaybackError::DecodeFailed));
        assert_eq!(guarded(|| Ok(7)), Ok(7));
        assert_eq!(
            guarded::<()>(|| Err(PlaybackError::FileMissing)),
            Err(PlaybackError::FileMissing)
        );
    }

    #[test]
    fn opening_failures_are_reported_before_any_thread_starts() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.flac");
        assert_eq!(
            Session::start(
                &missing,
                AudioContainer::Flac,
                Duration::ZERO,
                rate(48_000),
                STEREO,
                1.0,
                false
            )
            .err()
            .map(|_| ()),
            Some(())
        );
    }
}
