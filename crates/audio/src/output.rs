// SPDX-License-Identifier: GPL-3.0-or-later
use std::num::NonZero;

use rodio::cpal::ErrorKind;
use rodio::{DeviceSinkBuilder, MixerDeviceSink};

use crate::control::PlaybackError;
use crate::source::PlaybackSource;

/// Where playback sources are mixed and played. The engine owns it on its own thread.
pub(crate) trait Output {
    fn sample_rate(&self) -> NonZero<u32>;
    fn channels(&self) -> NonZero<u16>;
    fn play(&self, source: PlaybackSource);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeviceFault {
    /// The device or the whole audio host went away; the output has to be reopened.
    Unavailable,
    /// Any other stream error; playback may glitch but the stream stays usable.
    Other,
}

impl DeviceFault {
    /// `None` for errors that need no reaction: a stream that followed a new default device by
    /// itself, and short underruns, which some backends report on every glitch.
    fn classify(kind: ErrorKind) -> Option<Self> {
        match kind {
            ErrorKind::DeviceChanged | ErrorKind::Xrun => None,
            // WASAPI reports a removed device as `StreamInvalidated` when another device can
            // replace it; the stream never follows by itself and has to be rebuilt.
            ErrorKind::DeviceNotAvailable
            | ErrorKind::HostUnavailable
            | ErrorKind::StreamInvalidated => Some(Self::Unavailable),
            _ => Some(Self::Other),
        }
    }
}

/// The system default output device.
pub(crate) struct DeviceOutput {
    sink: MixerDeviceSink,
}

impl DeviceOutput {
    /// Opens the default device, falling back to its other configurations. Stream errors are
    /// reported through `on_fault` from the audio host's thread.
    pub(crate) fn open_default<F>(on_fault: F) -> Result<Self, PlaybackError>
    where
        F: Fn(DeviceFault) + Clone + Send + 'static,
    {
        let mut sink = DeviceSinkBuilder::from_default_device()
            .map_err(|_| PlaybackError::DeviceUnavailable)?
            .with_error_callback(move |error| {
                if let Some(fault) = DeviceFault::classify(error.kind()) {
                    on_fault(fault);
                }
            })
            .open_sink_or_fallback()
            .map_err(|_| PlaybackError::DeviceUnavailable)?;
        sink.log_on_drop(false);
        Ok(Self { sink })
    }
}

impl Output for DeviceOutput {
    fn sample_rate(&self) -> NonZero<u32> {
        self.sink.config().sample_rate()
    }

    fn channels(&self) -> NonZero<u16> {
        self.sink.config().channel_count()
    }

    fn play(&self, source: PlaybackSource) {
        self.sink.mixer().add(source);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_errors_are_classified() {
        assert_eq!(DeviceFault::classify(ErrorKind::DeviceChanged), None);
        assert_eq!(DeviceFault::classify(ErrorKind::Xrun), None);
        assert_eq!(
            DeviceFault::classify(ErrorKind::StreamInvalidated),
            Some(DeviceFault::Unavailable)
        );
        assert_eq!(
            DeviceFault::classify(ErrorKind::DeviceNotAvailable),
            Some(DeviceFault::Unavailable)
        );
        assert_eq!(
            DeviceFault::classify(ErrorKind::HostUnavailable),
            Some(DeviceFault::Unavailable)
        );
        assert_eq!(
            DeviceFault::classify(ErrorKind::DeviceBusy),
            Some(DeviceFault::Other)
        );
    }
}
