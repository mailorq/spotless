# 0009 Audio playback stack

Date verified: 2026-10-20 (crates.io index through `cargo info`, crates.io API, crate sources of the listed versions)

## Finding

- symphonia 0.6.1 (MPL-2.0, rust-version 1.85), cpal 0.18.2 (Apache-2.0, rust-version 1.85), rodio 0.23.0 (MIT OR Apache-2.0, rust-version 1.87), rtrb 0.4.0 (MIT OR Apache-2.0, rust-version 1.38) and rubato 5.0.1 (MIT OR Apache-2.0, rust-version 1.87) are the latest stable releases.
- rodio 0.23.0 decodes through symphonia 0.5.5 (`symphonia-*` features, all optional). With `default-features = false` and only the `playback` feature it depends on cpal 0.18.2, `dasp_sample`, `num-rational` and `thiserror`, and pulls no symphonia.
- rodio `Player` wraps every source in a `periodic_access` closure that locks several `Mutex`es inside the audio callback every 5 ms. `MixerDeviceSink` alone feeds a `Mixer` from the cpal callback; `Mixer::add` passes sources through a `std::sync::mpsc` channel that the callback drains with `try_iter`, and an empty mixer outputs silence.
- rodio converts sample rates with linear interpolation (`conversions/sample_rate.rs`), which aliases audibly when converting 44.1 kHz material to a 48 kHz device.
- `DeviceSinkBuilder::with_error_callback` receives `cpal::Error`; its kinds include `DeviceNotAvailable` (device disconnected), `StreamInvalidated` (the stream must be rebuilt), `DeviceChanged` (stream rerouted, no rebuild needed), `Xrun` and `DeviceBusy`. The WASAPI backend of cpal 0.18.2 never reports `DeviceChanged`: when the device in use disappears it reports `DeviceNotAvailable` if no other device exists and `StreamInvalidated` if one can replace it (`src/host/wasapi/stream.rs`).
- cpal on Linux depends on the `alsa` crate, which links ALSA through `alsa-sys`; building needs the ALSA development package (`libasound2-dev` on Ubuntu).

## Decision

- Decoding uses symphonia 0.6.1 directly (features as in decision 0001) on a dedicated decode thread per playback session. rodio 0.23.0 is used with `default-features = false, features = ["playback"]` for device output and mixing only; rodio's own decoders and `Player` are not used.
- The decode thread resamples to the output device rate with rubato 5.0.1 and writes interleaved `f32` samples into an rtrb 0.4.0 ring buffer. The playback source added to the mixer only pops from that buffer and reads atomics: pause, volume with a short ramp, position as a frame counter, and stop. It never blocks or allocates; an empty buffer yields silence, not the end of the track.
- Seeking and changing tracks start a new session (new decode thread and source) and stop the previous one; gapless playback and crossfade are revisited in stage S10.
- A decoder error mutes output (ramp to zero) and reports an error state instead of emitting noise.
- The device error callback forwards `DeviceNotAvailable`, `HostUnavailable` and `StreamInvalidated` to the engine, which reopens the default device and resumes the session from the current position. A device lost again within one second of reopening stops playback with an error instead of being reopened in a loop. `DeviceChanged` and `Xrun` need no reaction.
- The CI Linux jobs install `libasound2-dev`.

## Sources

- https://crates.io/api/v1/crates/rodio, https://crates.io/api/v1/crates/rubato, https://crates.io/api/v1/crates/cpal, https://crates.io/api/v1/crates/symphonia, https://crates.io/api/v1/crates/rtrb
- rodio 0.23.0 sources: `Cargo.toml`, `src/player.rs`, `src/mixer.rs`, `src/stream.rs`, `src/conversions/sample_rate.rs`
- cpal 0.18.2 sources: `Cargo.toml`, `src/error.rs`
