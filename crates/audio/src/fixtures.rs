// SPDX-License-Identifier: GPL-3.0-or-later
//! Test signals written as 16-bit PCM WAV files, generated on the fly.
use std::f64::consts::TAU;
use std::fs;
use std::path::Path;

pub(crate) const AMPLITUDE: f64 = 0.5;

/// The sample of a sine at `frequency` for frame `frame`, before 16-bit quantization.
pub(crate) fn sine(frame: u64, rate: u32, frequency: f64) -> f64 {
    AMPLITUDE * (TAU * frequency * frame as f64 / f64::from(rate)).sin()
}

/// Writes `frames` frames of a sine to every channel.
pub(crate) fn write_wav(path: &Path, rate: u32, channels: u16, frames: u64, frequency: f64) {
    let data_len = u32::try_from(frames * u64::from(channels) * 2).unwrap();
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
    bytes.extend_from_slice(&(channels * 2).to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for frame in 0..frames {
        let value = (sine(frame, rate, frequency) * f64::from(i16::MAX)).round() as i16;
        for _ in 0..channels {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    fs::write(path, bytes).unwrap();
}
