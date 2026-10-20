// SPDX-License-Identifier: GPL-3.0-or-later
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};

use crate::control::PlaybackError;

/// Gain changes, pauses, starts and stops are faded over this long, which is short enough to
/// feel immediate and long enough to avoid clicks.
pub(crate) const RAMP: Duration = Duration::from_millis(10);

/// State shared between the playback source on the audio thread and the session that controls
/// it. Only atomics: the audio thread never waits for another thread.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    paused: AtomicBool,
    stopped: AtomicBool,
    /// Target linear gain as `f32` bits.
    gain: AtomicU32,
    /// Frames of the track that reached the output.
    frames_played: AtomicU64,
    /// The decode side has written every sample of the track.
    input_complete: AtomicBool,
    /// The source has ended: drained after the last sample, or faded out after a stop.
    finished: AtomicBool,
    /// Times the buffer ran empty before the track ended.
    underruns: AtomicU64,
    /// Why the decode side gave up, as `failure_code`; 0 while it has not.
    failure: AtomicU8,
}

impl Shared {
    pub(crate) fn new(gain: f32, paused: bool) -> Arc<Self> {
        let shared = Self::default();
        shared.gain.store(gain.to_bits(), Ordering::Relaxed);
        shared.paused.store(paused, Ordering::Relaxed);
        Arc::new(shared)
    }

    pub(crate) fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub(crate) fn set_gain(&self, gain: f32) {
        self.gain.store(gain.to_bits(), Ordering::Relaxed);
    }

    /// Fades out and ends the source.
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    /// Records why the track cannot be played and fades it out.
    pub(crate) fn fail(&self, error: PlaybackError) {
        self.failure.store(failure_code(error), Ordering::Release);
        self.stop();
    }

    pub(crate) fn failure(&self) -> Option<PlaybackError> {
        match self.failure.load(Ordering::Acquire) {
            1 => Some(PlaybackError::FileMissing),
            2 => Some(PlaybackError::UnsupportedFormat),
            3 => Some(PlaybackError::DecodeFailed),
            4 => Some(PlaybackError::DeviceUnavailable),
            _ => None,
        }
    }

    pub(crate) fn complete_input(&self) {
        self.input_complete.store(true, Ordering::Release);
    }

    pub(crate) fn frames_played(&self) -> u64 {
        self.frames_played.load(Ordering::Relaxed)
    }

    pub(crate) fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub(crate) fn underruns(&self) -> u64 {
        self.underruns.load(Ordering::Relaxed)
    }
}

/// Decoded samples may exceed full scale a little on loud lossy masters; values beyond this
/// headroom (+6 dB) only come from broken streams.
pub(crate) const HEADROOM: f32 = 2.0;

/// Limits a decoded sample to the headroom; values that are not numbers become silence.
pub(crate) fn sanitize(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-HEADROOM, HEADROOM)
    } else {
        0.0
    }
}

fn failure_code(error: PlaybackError) -> u8 {
    match error {
        PlaybackError::FileMissing => 1,
        PlaybackError::UnsupportedFormat => 2,
        PlaybackError::DecodeFailed => 3,
        PlaybackError::DeviceUnavailable => 4,
    }
}

/// Plays interleaved samples from a ring buffer filled by the decode thread. Runs on the audio
/// callback: it neither blocks nor allocates, and an empty buffer plays silence instead of
/// ending the track.
pub(crate) struct PlaybackSource {
    consumer: rtrb::Consumer<f32>,
    shared: Arc<Shared>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    gain: f32,
    gain_step: f32,
    /// Index of the next sample within the current frame.
    channel: u16,
    /// Whether the current frame comes from the buffer or is silence.
    frame_from_buffer: bool,
}

impl PlaybackSource {
    pub(crate) fn new(
        consumer: rtrb::Consumer<f32>,
        shared: Arc<Shared>,
        channels: ChannelCount,
        sample_rate: SampleRate,
    ) -> Self {
        let ramp_frames = (RAMP.as_secs_f64() * f64::from(sample_rate.get())).max(1.0);
        Self {
            consumer,
            shared,
            channels,
            sample_rate,
            gain: 0.0,
            gain_step: (1.0 / ramp_frames) as f32,
            channel: 0,
            frame_from_buffer: false,
        }
    }

    /// Decides at a frame boundary what the next frame is. Returns `false` when the source ends.
    fn start_frame(&mut self) -> bool {
        let stopped = self.shared.stopped.load(Ordering::Acquire);
        let paused = self.shared.paused.load(Ordering::Relaxed);
        let target = if stopped || paused {
            0.0
        } else {
            f32::from_bits(self.shared.gain.load(Ordering::Relaxed)).clamp(0.0, 1.0)
        };
        // Fading out always progresses. Fading in only advances on frames that reach the output,
        // so silence while the buffer fills does not use up the ramp and the first audible
        // sample still starts quietly.
        if self.gain > target {
            self.gain = (self.gain - self.gain_step).max(target);
        }
        if stopped && self.gain == 0.0 {
            self.shared.finished.store(true, Ordering::Release);
            return false;
        }
        if paused && self.gain == 0.0 {
            // Fully faded out: hold the position until resumed.
            self.frame_from_buffer = false;
            return true;
        }
        let channels = usize::from(self.channels.get());
        // Read in this order with acquire loads: once the decode side has left, its last
        // samples and the completion flag are visible; once the input is complete, every sample
        // is visible. A track that ended normally is then never taken for a failure.
        let abandoned = self.consumer.is_abandoned();
        let input_complete = self.shared.input_complete.load(Ordering::Acquire);
        if self.consumer.slots() >= channels {
            if self.gain < target {
                self.gain = (self.gain + self.gain_step).min(target);
            }
            self.frame_from_buffer = true;
            self.shared.frames_played.fetch_add(1, Ordering::Relaxed);
            return true;
        }
        if input_complete {
            self.shared.finished.store(true, Ordering::Release);
            return false;
        }
        if abandoned {
            // The decode side ended without completing the input, so no more samples come.
            self.shared.fail(PlaybackError::DecodeFailed);
            self.shared.finished.store(true, Ordering::Release);
            return false;
        }
        self.shared.underruns.fetch_add(1, Ordering::Relaxed);
        self.frame_from_buffer = false;
        true
    }
}

impl Iterator for PlaybackSource {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.shared.finished.load(Ordering::Acquire) {
            return None;
        }
        if self.channel == 0 && !self.start_frame() {
            return None;
        }
        self.channel = (self.channel + 1) % self.channels.get();
        if !self.frame_from_buffer {
            return Some(0.0);
        }
        let sample = self.consumer.pop().unwrap_or(0.0);
        // Limiting to the headroom before the gain keeps a broken stream within 6 dB of the
        // chosen volume while normal overs stay clean; the output never exceeds full scale.
        Some((sanitize(sample) * self.gain).clamp(-1.0, 1.0))
    }
}

impl Source for PlaybackSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }

    /// Seeking starts a new playback session instead.
    fn try_seek(&mut self, _: Duration) -> Result<(), SeekError> {
        Err(SeekError::NotSupported {
            underlying_source: std::any::type_name::<Self>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZero;

    use super::*;

    const RATE: u32 = 1_000;

    fn source(
        channels: u16,
        samples: &[f32],
        gain: f32,
    ) -> (PlaybackSource, Arc<Shared>, rtrb::Producer<f32>) {
        let (mut producer, consumer) = rtrb::RingBuffer::new(4_096);
        for sample in samples {
            producer.push(*sample).unwrap();
        }
        let shared = Shared::new(gain, false);
        let source = PlaybackSource::new(
            consumer,
            Arc::clone(&shared),
            NonZero::new(channels).unwrap(),
            NonZero::new(RATE).unwrap(),
        );
        (source, shared, producer)
    }

    fn ramp_frames() -> usize {
        (RAMP.as_secs_f64() * f64::from(RATE)) as usize
    }

    #[test]
    fn playback_fades_in_to_the_target_gain() {
        let (mut source, _shared, _producer) = source(1, &[1.0; 100], 0.5);
        let output: Vec<f32> = source.by_ref().take(40).collect();
        assert!(output[0] > 0.0 && output[0] < 0.2, "{}", output[0]);
        assert!(output.windows(2).all(|pair| pair[1] >= pair[0]));
        assert_eq!(output[ramp_frames() + 1], 0.5);
    }

    #[test]
    fn the_end_of_the_input_ends_the_source_after_the_last_sample() {
        let (mut source, shared, _producer) = source(2, &[0.25; 40], 1.0);
        shared.complete_input();
        let output: Vec<f32> = source.by_ref().collect();
        assert_eq!(output.len(), 40);
        assert!(shared.is_finished());
        assert_eq!(shared.frames_played(), 20);
        assert_eq!(source.next(), None);
    }

    #[test]
    fn an_empty_buffer_plays_silence_until_the_input_is_complete() {
        let (mut source, shared, mut producer) = source(2, &[], 1.0);
        assert_eq!(source.by_ref().take(10).collect::<Vec<_>>(), vec![0.0; 10]);
        assert_eq!(shared.underruns(), 5);
        assert_eq!(shared.frames_played(), 0);
        producer.push(0.5).unwrap();
        producer.push(0.5).unwrap();
        shared.complete_input();
        assert_eq!(source.by_ref().count(), 2);
    }

    #[test]
    fn a_half_written_frame_is_not_played() {
        let (mut source, shared, _producer) = source(2, &[0.5], 1.0);
        assert_eq!(source.by_ref().take(4).collect::<Vec<_>>(), vec![0.0; 4]);
        shared.complete_input();
        assert_eq!(source.next(), None);
    }

    #[test]
    fn pausing_fades_out_and_holds_the_position() {
        let (mut source, shared, _producer) = source(1, &[1.0; 400], 1.0);
        source.by_ref().take(50).for_each(drop);
        shared.set_paused(true);
        let fading: Vec<f32> = source.by_ref().take(ramp_frames() + 1).collect();
        assert!(fading.windows(2).all(|pair| pair[1] <= pair[0]));
        assert_eq!(*fading.last().unwrap(), 0.0);
        let held = shared.frames_played();
        assert_eq!(
            source.by_ref().take(100).collect::<Vec<_>>(),
            vec![0.0; 100]
        );
        assert_eq!(shared.frames_played(), held);
        shared.set_paused(false);
        let resumed: Vec<f32> = source.by_ref().take(ramp_frames() + 2).collect();
        assert_eq!(*resumed.last().unwrap(), 1.0);
        assert_eq!(shared.frames_played(), held + ramp_frames() as u64 + 2);
    }

    #[test]
    fn stopping_fades_out_and_ends() {
        let (mut source, shared, _producer) = source(1, &[1.0; 400], 1.0);
        source.by_ref().take(50).for_each(drop);
        shared.stop();
        let rest: Vec<f32> = source.by_ref().collect();
        assert!(rest.len() <= ramp_frames() + 1, "{}", rest.len());
        assert!(rest.windows(2).all(|pair| pair[1] <= pair[0]));
        assert!(shared.is_finished());
    }

    #[test]
    fn gain_changes_are_gradual() {
        let (mut source, shared, _producer) = source(1, &[1.0; 400], 1.0);
        source.by_ref().take(50).for_each(drop);
        shared.set_gain(0.0);
        let step = 1.0 / ramp_frames() as f32 + 1e-6;
        let mut previous = 1.0;
        for sample in source.by_ref().take(ramp_frames() + 5) {
            assert!(previous - sample <= step, "{previous} -> {sample}");
            previous = sample;
        }
        assert_eq!(previous, 0.0);
    }

    #[test]
    fn invalid_or_overloud_samples_never_reach_the_output() {
        let samples = [f32::NAN, f32::INFINITY, 8.0, -8.0, f32::NEG_INFINITY];
        let (mut source, shared, _producer) = source(1, &samples, 1.0);
        source.gain = 1.0;
        shared.complete_input();
        let output: Vec<f32> = source.collect();
        assert_eq!(output, vec![0.0, 0.0, 1.0, -1.0, 0.0]);
    }

    /// The decode side completes the input and leaves while the callback reads; a normal end
    /// must never be reported as a failure. The window is a few nanoseconds wide, so this runs
    /// many rounds with varying timing: about 20 s in a release build, where the earlier read
    /// order failed about once per thousand rounds.
    /// `cargo test -p spotless-audio --release -- --ignored a_normal_end`
    #[test]
    #[ignore = "stress test of a narrow race, run manually in release"]
    fn a_normal_end_is_never_taken_for_a_failure() {
        for round in 0..200_000 {
            let (mut producer, consumer) = rtrb::RingBuffer::new(16);
            let shared = Shared::new(1.0, false);
            let mut source = PlaybackSource::new(
                consumer,
                Arc::clone(&shared),
                NonZero::new(1).unwrap(),
                NonZero::new(RATE).unwrap(),
            );
            let decode_side = Arc::clone(&shared);
            let writer = std::thread::spawn(move || {
                for _ in 0..round % 50 {
                    std::hint::spin_loop();
                }
                for _ in 0..4 {
                    producer.push(0.5).unwrap();
                }
                decode_side.complete_input();
            });
            while source.next().is_some() {}
            writer.join().unwrap();
            assert_eq!(shared.failure(), None, "round {round}");
        }
    }

    #[test]
    fn a_decode_side_that_disappears_fails_the_track() {
        let (mut source, shared, producer) = source(1, &[0.5; 10], 1.0);
        drop(producer);
        let played = source.by_ref().take(1_000).count();
        assert_eq!(played, 10, "plays what is buffered, then ends");
        assert!(shared.is_finished());
        assert_eq!(shared.failure(), Some(PlaybackError::DecodeFailed));
    }

    #[test]
    fn the_fade_in_waits_for_the_first_samples() {
        let (mut source, _shared, mut producer) = source(1, &[], 0.8);
        // Silence while the decode side has not filled the buffer yet, longer than the ramp.
        assert!(
            source
                .by_ref()
                .take(ramp_frames() * 3)
                .all(|sample| sample == 0.0)
        );
        for _ in 0..100 {
            producer.push(1.0).unwrap();
        }
        let first = source.next().unwrap();
        assert!(first > 0.0 && first < 0.2, "{first}");
    }

    #[test]
    fn out_of_range_samples_stay_within_the_headroom_of_the_chosen_volume() {
        let samples = [1_000.0, -1_000.0, 8.0, f32::MAX];
        let (mut source, shared, _producer) = source(1, &samples, 0.1);
        source.gain = 0.1;
        shared.complete_input();
        let output: Vec<f32> = source.collect();
        assert_eq!(output.len(), 4);
        assert!(
            output
                .iter()
                .all(|sample| sample.abs() <= 0.1 * HEADROOM + f32::EPSILON),
            "{output:?}"
        );
    }

    #[test]
    fn small_overs_pass_unclipped_below_full_volume() {
        let (mut half, shared, _producer) = source(1, &[1.2, -1.5, 0.5], 0.5);
        half.gain = 0.5;
        shared.complete_input();
        assert_eq!(half.collect::<Vec<_>>(), vec![0.6, -0.75, 0.25]);
        let (mut full, shared, _producer) = source(1, &[1.5], 1.0);
        full.gain = 1.0;
        shared.complete_input();
        assert_eq!(
            full.collect::<Vec<_>>(),
            vec![1.0],
            "never above full scale"
        );
    }

    #[test]
    fn a_failure_is_recorded_and_stops_playback() {
        let shared = Shared::new(1.0, false);
        assert_eq!(shared.failure(), None);
        for error in [
            PlaybackError::FileMissing,
            PlaybackError::UnsupportedFormat,
            PlaybackError::DecodeFailed,
            PlaybackError::DeviceUnavailable,
        ] {
            shared.fail(error);
            assert_eq!(shared.failure(), Some(error));
        }
        assert!(shared.is_stopped());
    }
}
