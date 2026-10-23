// SPDX-License-Identifier: GPL-3.0-or-later
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler as _};

use crate::control::PlaybackError;

const CHUNK_FRAMES: usize = 1024;

/// The FFT resampler works on blocks of `rate / gcd(from, to)` frames, so its memory, its
/// start-up delay and the padding needed to flush the tail grow with that number. Every
/// standard rate against a standard device rate stays below 2 600; rates that need more are
/// refused instead of producing a silent or truncated track.
const MAX_RATIO_TERM: u32 = 4_096;

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Converts interleaved `f32` audio from the file's sample rate to the output device rate. The
/// ratio is fixed for a whole track, so the synchronous FFT resampler is used; equal rates pass
/// through unchanged.
pub(crate) struct Resampler {
    fft: Option<Fft<f32>>,
    channels: usize,
    ratio: f64,
    /// Input frames waiting for a full chunk.
    pending: Vec<f32>,
    scratch: Vec<f32>,
    /// Output frames of the resampler's start-up delay that are still to be dropped.
    delay: usize,
    input_frames: u64,
    output_frames: u64,
}

impl Resampler {
    pub(crate) fn new(from: u32, to: u32, channels: usize) -> Result<Self, PlaybackError> {
        let fft = if from == to {
            None
        } else {
            let divisor = gcd(from, to);
            if from / divisor > MAX_RATIO_TERM || to / divisor > MAX_RATIO_TERM {
                return Err(PlaybackError::UnsupportedFormat);
            }
            let fft = Fft::<f32>::new(
                usize::try_from(from).map_err(|_| PlaybackError::UnsupportedFormat)?,
                usize::try_from(to).map_err(|_| PlaybackError::UnsupportedFormat)?,
                CHUNK_FRAMES,
                channels,
                FixedSync::Input,
            )
            .map_err(|_| PlaybackError::UnsupportedFormat)?;
            Some(fft)
        };
        let (scratch_len, delay) = fft.as_ref().map_or((0, 0), |fft| {
            (fft.output_frames_max() * channels, fft.output_delay())
        });
        Ok(Self {
            fft,
            channels,
            ratio: f64::from(to) / f64::from(from),
            pending: Vec::with_capacity(CHUNK_FRAMES * channels * 2),
            scratch: vec![0.0; scratch_len],
            delay,
            input_frames: 0,
            output_frames: 0,
        })
    }

    /// Converts `input` and appends the frames that are ready to `out`.
    pub(crate) fn process(
        &mut self,
        input: &[f32],
        out: &mut Vec<f32>,
    ) -> Result<(), PlaybackError> {
        if self.fft.is_none() {
            out.extend_from_slice(input);
            return Ok(());
        }
        self.input_frames += (input.len() / self.channels) as u64;
        self.pending.extend_from_slice(input);
        while let Some(needed) = self.fft.as_ref().map(|fft| fft.input_frames_next()) {
            if self.pending.len() < needed * self.channels {
                break;
            }
            self.run(needed, None, out)?;
        }
        Ok(())
    }

    /// Flushes the remaining input at the end of the stream, so the output has exactly the
    /// converted length of the input.
    pub(crate) fn finish(&mut self, out: &mut Vec<f32>) -> Result<(), PlaybackError> {
        if self.fft.is_none() {
            return Ok(());
        }
        let expected = (self.input_frames as f64 * self.ratio).round() as u64;
        let start = out.len();
        let mut produced_here = 0u64;
        // Each round consumes at least one chunk of padding, so the delay is flushed after a
        // few rounds; the bound only guards against a resampler that never produces output.
        for _ in 0..64 {
            if self.output_frames >= expected {
                break;
            }
            let needed = self.fft.as_ref().map_or(0, |fft| fft.input_frames_next());
            let available = (self.pending.len() / self.channels).min(needed);
            self.pending.resize(needed * self.channels, 0.0);
            let before = self.output_frames;
            self.run(needed, Some(available), out)?;
            produced_here += self.output_frames - before;
        }
        let excess = self.output_frames.saturating_sub(expected);
        let keep = produced_here.saturating_sub(excess);
        out.truncate(start + usize::try_from(keep).unwrap_or(usize::MAX) * self.channels);
        self.output_frames = expected;
        Ok(())
    }

    fn run(
        &mut self,
        needed: usize,
        partial: Option<usize>,
        out: &mut Vec<f32>,
    ) -> Result<(), PlaybackError> {
        let channels = self.channels;
        let Some(fft) = self.fft.as_mut() else {
            return Ok(());
        };
        let frames_out = fft.output_frames_next();
        let input = InterleavedSlice::new(&self.pending[..needed * channels], channels, needed)
            .map_err(|_| PlaybackError::DecodeFailed)?;
        let mut output = InterleavedSlice::new_mut(
            &mut self.scratch[..frames_out * channels],
            channels,
            frames_out,
        )
        .map_err(|_| PlaybackError::DecodeFailed)?;
        let indexing = partial.map(|frames| Indexing::new().partial_len(frames));
        let (_, produced) = fft
            .process_into_buffer(&input, &mut output, indexing.as_ref())
            .map_err(|_| PlaybackError::DecodeFailed)?;
        // With a fixed input size every call consumes exactly `needed` frames; a partial last
        // chunk was padded to that length.
        self.pending.drain(..needed * channels);
        let dropped = self.delay.min(produced);
        self.delay -= dropped;
        out.extend_from_slice(&self.scratch[dropped * channels..produced * channels]);
        self.output_frames += (produced - dropped) as u64;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::sine;

    fn tone(rate: u32, channels: usize, frames: u64, frequency: f64) -> Vec<f32> {
        (0..frames)
            .flat_map(|frame| std::iter::repeat_n(sine(frame, rate, frequency) as f32, channels))
            .collect()
    }

    fn convert(from: u32, to: u32, channels: usize, input: &[f32], block: usize) -> Vec<f32> {
        let mut resampler = Resampler::new(from, to, channels).unwrap();
        let mut out = Vec::new();
        for chunk in input.chunks(block * channels) {
            resampler.process(chunk, &mut out).unwrap();
        }
        resampler.finish(&mut out).unwrap();
        out
    }

    fn zero_crossings(samples: &[f32], channels: usize) -> usize {
        let left: Vec<f32> = samples.iter().step_by(channels).copied().collect();
        left.windows(2)
            .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
            .count()
    }

    #[test]
    fn equal_rates_pass_through() {
        let input = tone(48_000, 2, 4_800, 440.0);
        assert_eq!(convert(48_000, 48_000, 2, &input, 333), input);
    }

    #[test]
    fn converting_keeps_length_pitch_and_level() {
        for (from, to) in [
            (44_100, 48_000),
            (48_000, 44_100),
            (96_000, 48_000),
            (22_050, 48_000),
        ] {
            let input = tone(from, 2, u64::from(from), 1_000.0);
            let output = convert(from, to, 2, &input, 4_096);
            assert_eq!(output.len(), to as usize * 2, "{from} -> {to}");
            let crossings = zero_crossings(&output, 2);
            assert!(
                (999..=1_001).contains(&crossings),
                "{from} -> {to}: {crossings}"
            );
            let middle = &output[output.len() / 4..output.len() * 3 / 4];
            let peak = middle
                .iter()
                .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
            assert!((peak - 0.5).abs() < 0.02, "{from} -> {to}: {peak}");
        }
    }

    #[test]
    fn small_and_uneven_blocks_give_the_same_length() {
        let input = tone(44_100, 1, 10_000, 500.0);
        let expected = (10_000f64 * 48_000.0 / 44_100.0).round() as usize;
        for block in [1, 17, 1_024, 10_000] {
            assert_eq!(
                convert(44_100, 48_000, 1, &input, block).len(),
                expected,
                "{block}"
            );
        }
    }

    #[test]
    fn rates_with_a_huge_ratio_are_refused_instead_of_truncated() {
        for (from, to) in [
            (96_001, 48_000),
            (44_056, 48_000),
            (767_999, 48_000),
            (8_000, 767_999),
        ] {
            assert_eq!(
                Resampler::new(from, to, 2).err(),
                Some(PlaybackError::UnsupportedFormat),
                "{from} -> {to}"
            );
        }
    }

    /// Every standard rate against the common device rates keeps the exact converted length,
    /// including the pairs with the largest ratio terms the resampler accepts.
    #[test]
    fn standard_rates_keep_the_converted_length_at_every_input_size() {
        let rates = [
            8_000, 11_025, 16_000, 22_050, 32_000, 44_100, 48_000, 88_200, 96_000, 176_400,
            192_000, 384_000, 768_000,
        ];
        let devices = [44_100, 48_000, 96_000, 192_000];
        for &from in &rates {
            for &to in &devices {
                if from == to {
                    continue;
                }
                for frames in [1u64, 100, 4_321, u64::from(from / 20)] {
                    let input = tone(from, 1, frames, 440.0);
                    let output = convert(from, to, 1, &input, 1_024);
                    let expected =
                        (frames as f64 * f64::from(to) / f64::from(from)).round() as usize;
                    assert_eq!(output.len(), expected, "{from} -> {to}, {frames} frames");
                }
            }
        }
    }

    #[test]
    fn an_empty_stream_produces_nothing() {
        assert!(convert(44_100, 48_000, 2, &[], 1).is_empty());
    }
}
