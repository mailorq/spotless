// SPDX-License-Identifier: GPL-3.0-or-later
use std::f32::consts::FRAC_1_SQRT_2;

use symphonia::core::audio::{Channels, Position};

/// Turns frames with channels that the output cannot take into stereo or mono. The output library
/// drops the channels above its own count, which would lose the centre of a 5.1 file.
pub(crate) struct Mix {
    /// The weight of every input channel in the left and in the right side.
    sides: Vec<[f32; 2]>,
    mono: bool,
}

impl Mix {
    /// `None` when the output can take the channels of the file as they are.
    pub(crate) fn plan(layout: &Channels, input: usize, output: usize) -> Option<Self> {
        let positions = positions(layout, input);
        // A wider output plays the channels in the first of its own places, which is right for
        // mono, stereo and the layouts that fill those places without a gap.
        let fills_the_first_places = positions
            .iter()
            .enumerate()
            .all(|(place, position)| position.bits() == 1 << place);
        if input == output || (input < output && (input <= 2 || fills_the_first_places)) {
            return None;
        }
        let mut sides: Vec<[f32; 2]> = positions.into_iter().map(weights).collect();
        // Scaled so that full scale on every channel still fits, and both sides alike.
        let loudest = (0..2)
            .map(|side| sides.iter().map(|weight| weight[side]).sum::<f32>())
            .fold(1.0, f32::max);
        for weight in &mut sides {
            weight[0] /= loudest;
            weight[1] /= loudest;
        }
        Some(Self {
            sides,
            mono: output == 1,
        })
    }

    /// Channels of a mixed frame.
    pub(crate) fn channels(&self) -> usize {
        if self.mono { 1 } else { 2 }
    }

    /// Mixes the interleaved frames in place; a mixed frame is never longer than its source.
    pub(crate) fn apply(&self, samples: &mut Vec<f32>) {
        let (input, output) = (self.sides.len(), self.channels());
        let frames = samples.len() / input;
        for frame in 0..frames {
            let mut mixed = [0.0f32; 2];
            for (sample, weight) in samples[frame * input..].iter().zip(&self.sides) {
                mixed[0] += sample * weight[0];
                mixed[1] += sample * weight[1];
            }
            if self.mono {
                samples[frame] = (mixed[0] + mixed[1]) / 2.0;
            } else {
                samples[frame * 2..frame * 2 + 2].copy_from_slice(&mixed);
            }
        }
        samples.truncate(frames * output);
    }
}

/// The position of every channel, in the order in which the decoders deliver them. A file that
/// states none gets the default layout of its channel count.
fn positions(layout: &Channels, count: usize) -> Vec<Position> {
    if let Channels::Positioned(stated) = layout {
        return stated.iter().collect();
    }
    use Position as P;
    let front = [P::FRONT_LEFT, P::FRONT_RIGHT, P::FRONT_CENTER];
    let rear = [P::REAR_LEFT, P::REAR_RIGHT];
    let side = [P::SIDE_LEFT, P::SIDE_RIGHT];
    match count {
        0..=3 => front[..count].to_vec(),
        4 => [&front[..2], &rear].concat(),
        5 => [&front[..], &rear].concat(),
        6 => [&front[..], &[P::LFE1], &rear].concat(),
        7 => [&front[..], &[P::LFE1, P::REAR_CENTER], &side].concat(),
        _ => [&front[..], &[P::LFE1], &rear, &side].concat(),
    }
}

/// The share of one channel in the left and the right side, after table 2 of ITU-R BS.775-4: the
/// centre and the surround channels enter at -3 dB, and the effects channel is left out. A single
/// rear channel counts as both surround channels.
fn weights(position: Position) -> [f32; 2] {
    use Position as P;
    const HALF_POWER: f32 = FRAC_1_SQRT_2;
    match position {
        P::FRONT_LEFT => [1.0, 0.0],
        P::FRONT_RIGHT => [0.0, 1.0],
        P::FRONT_CENTER => [HALF_POWER; 2],
        P::LFE1 | P::LFE2 => [0.0; 2],
        P::REAR_LEFT
        | P::SIDE_LEFT
        | P::FRONT_LEFT_CENTER
        | P::FRONT_LEFT_WIDE
        | P::TOP_FRONT_LEFT
        | P::TOP_REAR_LEFT
        | P::TOP_SIDE_LEFT
        | P::BOTTOM_FRONT_LEFT => [HALF_POWER, 0.0],
        P::REAR_RIGHT
        | P::SIDE_RIGHT
        | P::FRONT_RIGHT_CENTER
        | P::FRONT_RIGHT_WIDE
        | P::TOP_FRONT_RIGHT
        | P::TOP_REAR_RIGHT
        | P::TOP_SIDE_RIGHT
        | P::BOTTOM_FRONT_RIGHT => [0.0, HALF_POWER],
        // What stands in the middle, above or behind.
        _ => [0.5; 2],
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use spotless_core::AudioContainer;

    use super::*;
    use crate::decode::Decoder;
    use crate::fixtures::{SURROUND_AMPLITUDE, SURROUND_TONES, encode_surround};

    const SURROUND: [Position; 6] = [
        Position::FRONT_LEFT,
        Position::FRONT_RIGHT,
        Position::FRONT_CENTER,
        Position::LFE1,
        Position::REAR_LEFT,
        Position::REAR_RIGHT,
    ];

    fn layout(positions: &[Position]) -> Channels {
        Channels::Positioned(
            positions
                .iter()
                .fold(Position::empty(), |all, one| all | *one),
        )
    }

    /// The stereo frame that comes out when one input channel carries full scale.
    fn alone(mix: &Mix, channel: usize, count: usize) -> Vec<f32> {
        let mut frame = vec![0.0; count];
        frame[channel] = 1.0;
        mix.apply(&mut frame);
        frame
    }

    fn close(actual: &[f32], expected: &[f32]) -> bool {
        actual.len() == expected.len()
            && actual
                .iter()
                .zip(expected)
                .all(|(a, e)| (a - e).abs() < 1e-6)
    }

    #[test]
    fn a_surround_file_keeps_its_centre_and_rear_channels_in_stereo() {
        let mix = Mix::plan(&layout(&SURROUND), 6, 2).unwrap();
        let front = 1.0 / (1.0 + 2.0 * FRAC_1_SQRT_2);
        let other = front * FRAC_1_SQRT_2;
        for (channel, expected) in [
            [front, 0.0],
            [0.0, front],
            [other, other],
            [0.0, 0.0],
            [other, 0.0],
            [0.0, other],
        ]
        .into_iter()
        .enumerate()
        {
            let mixed = alone(&mix, channel, 6);
            assert!(close(&mixed, &expected), "channel {channel}: {mixed:?}");
        }
    }

    #[test]
    fn full_scale_on_every_channel_stays_within_full_scale() {
        for count in 3..=8 {
            for output in [1, 2] {
                let mix = Mix::plan(&Channels::Discrete(count as u16), count, output).unwrap();
                let mut frames = vec![1.0; count * 4];
                mix.apply(&mut frames);
                assert_eq!(frames.len(), mix.channels() * 4);
                assert!(
                    frames
                        .iter()
                        .all(|sample| *sample > 0.5 && *sample <= 1.0 + 1e-6),
                    "{count} -> {output}: {frames:?}"
                );
            }
        }
    }

    #[test]
    fn every_frame_is_mixed_on_its_own() {
        let mix = Mix::plan(&layout(&SURROUND[..2]), 2, 1).unwrap();
        let mut samples = vec![1.0, 0.0, 0.0, -0.5, 0.25, 0.25];
        mix.apply(&mut samples);
        assert!(close(&samples, &[0.5, -0.25, 0.25]), "{samples:?}");
    }

    #[test]
    fn channels_that_the_output_places_right_are_left_alone() {
        let quad = [
            Position::FRONT_LEFT,
            Position::FRONT_RIGHT,
            Position::REAR_LEFT,
            Position::REAR_RIGHT,
        ];
        for (positions, output) in [
            (&SURROUND[..1], 1),
            (&SURROUND[..1], 2),
            (&SURROUND[..2], 2),
            (&SURROUND[..2], 6),
            (&SURROUND[..], 6),
            (&SURROUND[..], 8),
            (&quad[..], 4),
        ] {
            let count = positions.len();
            assert!(
                Mix::plan(&layout(positions), count, output).is_none(),
                "{count} -> {output}"
            );
        }
        // The rear channels of a quad file would land on the centre and effects speakers.
        assert_eq!(Mix::plan(&layout(&quad), 4, 6).unwrap().channels(), 2);
    }

    /// Amplitude of a tone in one side of half a second of a stereo signal at 48 kHz.
    fn amplitude(stereo: &[f32], side: usize, tone: u32) -> f64 {
        let part = stereo.iter().skip(9_600 + side).step_by(2).take(24_000);
        let (sine, cosine) =
            part.enumerate()
                .fold((0.0, 0.0), |(sine, cosine), (frame, &sample)| {
                    let phase = TAU * f64::from(tone) * frame as f64 / 48_000.0;
                    (
                        sine + f64::from(sample) * phase.sin(),
                        cosine + f64::from(sample) * phase.cos(),
                    )
                });
        f64::hypot(sine, cosine) / 12_000.0
    }

    /// The codecs store the channels of a 5.1 file in orders of their own; each tone has to
    /// come out on the side it was recorded for.
    #[test]
    fn a_surround_file_of_every_codec_is_mixed_to_the_right_sides() {
        let dir = tempfile::tempdir().unwrap();
        let cases: [(&str, &[&str], AudioContainer); 4] = [
            ("surround.flac", &["-c:a", "flac"], AudioContainer::Flac),
            ("surround.wav", &["-c:a", "pcm_s16le"], AudioContainer::Wav),
            (
                "surround.ogg",
                &["-c:a", "libvorbis", "-q:a", "6"],
                AudioContainer::Ogg,
            ),
            ("surround.m4a", &["-c:a", "alac"], AudioContainer::M4a),
        ];
        let front = SURROUND_AMPLITUDE / (1.0 + 2.0 * f64::from(FRAC_1_SQRT_2));
        let other = front * f64::from(FRAC_1_SQRT_2);
        let expected = [
            [front, 0.0, other, 0.0, other, 0.0],
            [0.0, front, other, 0.0, 0.0, other],
        ];
        for (name, args, container) in cases {
            let Some(path) = encode_surround(dir.path(), name, args) else {
                return;
            };
            let mut decoder = Decoder::open(&path, container).unwrap();
            let mix = Mix::plan(decoder.layout(), decoder.channels(), 2).unwrap();
            let (mut stereo, mut chunk) = (Vec::new(), Vec::new());
            while decoder.decode_next(&mut chunk).unwrap() {
                mix.apply(&mut chunk);
                stereo.extend_from_slice(&chunk);
            }
            for (side, levels) in expected.iter().enumerate() {
                for (&tone, &level) in SURROUND_TONES.iter().zip(levels) {
                    let found = amplitude(&stereo, side, tone);
                    assert!(
                        (found - level).abs() < 0.005,
                        "{name}, side {side}, {tone} Hz: {found:.4}, expected {level:.4}"
                    );
                }
            }
        }
    }
}
