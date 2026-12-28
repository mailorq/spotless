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

/// Writes interleaved 32-bit float samples as they are, including values outside full scale.
pub(crate) fn write_float_wav(path: &Path, rate: u32, channels: u16, samples: &[f32]) {
    let data_len = u32::try_from(samples.len() * 4).unwrap();
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&3u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * u32::from(channels) * 4).to_le_bytes());
    bytes.extend_from_slice(&(channels * 4).to_le_bytes());
    bytes.extend_from_slice(&32u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    fs::write(path, bytes).unwrap();
}

/// Encodes a two-second stereo 440 Hz sine with ffmpeg, which is a test tool here and not part
/// of the product. Returns `None` when ffmpeg is not installed, unless the environment variable
/// `SPOTLESS_REQUIRE_FFMPEG` is `1`, as on CI, where a missing ffmpeg fails the test.
pub(crate) fn encode_sine(
    dir: &Path,
    file_name: &str,
    codec_args: &[&str],
) -> Option<std::path::PathBuf> {
    encode_tone(dir, file_name, 2, codec_args)
}

/// Like `encode_sine`, for a tone of `seconds` seconds.
pub(crate) fn encode_tone(
    dir: &Path,
    file_name: &str,
    seconds: u32,
    codec_args: &[&str],
) -> Option<std::path::PathBuf> {
    let source = format!("sine=frequency=440:sample_rate=44100:duration={seconds}");
    let stereo = [&["-ac", "2"], codec_args].concat();
    encode(dir, file_name, &source, &stereo)
}

/// One tone per channel of a 5.1 file, in the order FL, FR, FC, LFE, BL, BR.
pub(crate) const SURROUND_TONES: [u32; 6] = [300, 400, 500, 60, 700, 800];
pub(crate) const SURROUND_AMPLITUDE: f64 = 0.2;

/// Like `encode_sine`, for one second of 5.1 audio with its own tone on every channel.
pub(crate) fn encode_surround(
    dir: &Path,
    file_name: &str,
    codec_args: &[&str],
) -> Option<std::path::PathBuf> {
    let channels = SURROUND_TONES.map(|tone| format!("{SURROUND_AMPLITUDE}*sin(2*PI*{tone}*t)"));
    let source = format!("aevalsrc={}:c=5.1:s=48000:d=1", channels.join("|"));
    encode(dir, file_name, &source, codec_args)
}

fn encode(
    dir: &Path,
    file_name: &str,
    source: &str,
    codec_args: &[&str],
) -> Option<std::path::PathBuf> {
    let output = dir.join(file_name);
    let result = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-n"])
        .args(["-f", "lavfi", "-i", source])
        .args(codec_args)
        .arg(&output)
        .output();
    match result {
        Ok(result) if result.status.success() => Some(output),
        Ok(result) => panic!(
            "ffmpeg failed for {file_name}: {}",
            String::from_utf8_lossy(&result.stderr)
        ),
        Err(error) => {
            assert!(
                std::env::var("SPOTLESS_REQUIRE_FFMPEG").as_deref() != Ok("1"),
                "ffmpeg is required but could not be started: {error}"
            );
            eprintln!("skipped: ffmpeg is not installed");
            None
        }
    }
}
