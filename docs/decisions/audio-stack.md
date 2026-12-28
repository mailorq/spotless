# Audio playback stack

Date verified: 2026-10-20 (crates.io index through `cargo info`, crates.io API, crate sources of the listed versions), the mix of channels 2026-12-28

## Finding

- symphonia 0.6.1 (MPL-2.0, rust-version 1.85), cpal 0.18.2 (Apache-2.0, rust-version 1.85), rodio 0.23.0 (MIT OR Apache-2.0, rust-version 1.87), rtrb 0.4.0 (MIT OR Apache-2.0, rust-version 1.38) and rubato 5.0.1 (MIT OR Apache-2.0, rust-version 1.87) are the latest stable releases.
- rodio 0.23.0 decodes through symphonia 0.5.5 (`symphonia-*` features, all optional). With `default-features = false` and only the `playback` feature it depends on cpal 0.18.2, `dasp_sample`, `num-rational` and `thiserror`, and pulls no symphonia.
- rodio `Player` wraps every source in a `periodic_access` closure that locks several `Mutex`es inside the audio callback every 5 ms. `MixerDeviceSink` alone feeds a `Mixer` from the cpal callback; `Mixer::add` passes sources through a `std::sync::mpsc` channel that the callback drains with `try_iter`, and an empty mixer outputs silence.
- rodio converts sample rates with linear interpolation (`conversions/sample_rate.rs`), which aliases audibly when converting 44.1 kHz material to a 48 kHz device.
- `DeviceSinkBuilder::with_error_callback` receives `cpal::Error`; its kinds include `DeviceNotAvailable` (device disconnected), `StreamInvalidated` (the stream must be rebuilt), `DeviceChanged` (stream rerouted, no rebuild needed), `Xrun` and `DeviceBusy`. The WASAPI backend of cpal 0.18.2 never reports `DeviceChanged`: when the device in use disappears it reports `DeviceNotAvailable` if no other device exists and `StreamInvalidated` if one can replace it (`src/host/wasapi/stream.rs`).
- cpal on Linux depends on the `alsa` crate, which links ALSA through `alsa-sys`; building needs the ALSA development package (`libasound2-dev` on Ubuntu).

## Decision

- Decoding uses symphonia 0.6.1 directly (features as in [decoder support](codec-support.md)) on a dedicated decode thread per playback session. rodio 0.23.0 is used with `default-features = false, features = ["playback"]` for device output and mixing only; rodio's own decoders and `Player` are not used.
- The decode thread resamples to the output device rate with rubato 5.0.1 and writes interleaved `f32` samples into an rtrb 0.4.0 ring buffer. The playback source added to the mixer only pops from that buffer and reads atomics: pause, volume with a short ramp, position as a frame counter, and stop. It never blocks or allocates; an empty buffer yields silence, not the end of the track.
- Seeking and changing tracks start a new session (new decode thread and source) and stop the previous one; gapless playback and crossfade are not implemented.
- A file with channels that the output cannot take is mixed on the decode thread, before resampling: to stereo, or to mono on a mono device, because rodio 0.23 drops the channels above the count of the device. The weights follow table 2 of ITU-R BS.775-4: centre and surround channels at -3 dB, the effects channel left out. They are scaled so that full scale on every channel still fits, which lowers a 5.1 file by up to 7.7 dB. A device with more channels than the file takes mono, stereo and the layouts that fill its first places (5.1 on a 7.1 device) as they are.
- A decoder error mutes output (ramp to zero) and reports an error state instead of emitting noise.
- The device error callback forwards `DeviceNotAvailable`, `HostUnavailable` and `StreamInvalidated` to the engine, which reopens the default device and resumes the session from the current position. A device lost again within one second of reopening stops playback with an error instead of being reopened in a loop. `DeviceChanged` and `Xrun` need no reaction.
- Decoded formats outside 8 to 768 kHz or with more than 8 channels are refused, because the FFT resampler sizes its buffers from the ratio of the rates and from the channel count. A pair of rates whose ratio, reduced by the greatest common divisor, has a term above 4096 (96001 Hz to 48000 Hz) is refused too: the resampler's chunk sizes round such a conversion down to a different length than the one requested. Decoded samples are limited to a headroom of twice full scale (+6 dB) before resampling and before the gain, and the output to full scale after it: normal overs of loud lossy masters stay unclipped below full volume, and a damaged file never plays more than 6 dB above the chosen volume or above full scale.
- A panic while opening, seeking or decoding a file fails the track; a source whose decode side disappears without finishing ends with a failure.
- A track that cannot be played is skipped with its error shown. When every track of the queue, all of its remaining ones or 100 in a row fail, playback stops at the first of them: a disconnected drive then costs neither the place in the queue nor an attempt at each of 100,000 files.
- The output device is closed when playback stops and after a pause of one minute, because an open output stream can keep the system awake; resuming reopens it at the same position.
- The CI Linux jobs install `libasound2-dev`.

## Known limitations

- The rodio mixer drops a finished source on the audio callback thread; when the decode thread has already ended, this frees the ring buffer there.
- Overs and intersample peaks raised by resampling can take the output slightly above the chosen gain (measured about 1.27 times for a full-scale square wave, at most twice the gain for damaged input); the output never exceeds full scale. There is no ReplayGain or other gain staging.
- The declared container is only a hint to the probe, and the duration comes from the file header; the decoder trusts the files of the pool.
- A mixed file plays through the front pair only, also on a device that has some of its surround speakers.
- Only the system default output device is used.

## Sources

- https://crates.io/api/v1/crates/rodio, https://crates.io/api/v1/crates/rubato, https://crates.io/api/v1/crates/cpal, https://crates.io/api/v1/crates/symphonia, https://crates.io/api/v1/crates/rtrb
- rodio 0.23.0 sources: `Cargo.toml`, `src/player.rs`, `src/mixer.rs`, `src/stream.rs`, `src/conversions/sample_rate.rs`, `src/conversions/channels.rs`
- symphonia 0.6.1 sources for the order of channels: `symphonia-codec-vorbis/src/lib.rs`, `symphonia-codec-alac/src/lib.rs`, `symphonia-common/src/xiph/audio/flac/mod.rs`, `symphonia-format-riff/src/wave/chunks.rs`
- https://www.itu.int/rec/R-REC-BS.775
- cpal 0.18.2 sources: `Cargo.toml`, `src/error.rs`
