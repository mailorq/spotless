// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::Path;
use std::time::Duration;

use crate::AudioContainer;

/// What decoding a file showed about its audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodedAudio {
    /// The summed duration of the packets of the audio track: the length that plays, not the
    /// length a header claims.
    pub duration: Duration,
    pub sample_rate_hz: u32,
    pub channels: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AudioCheckError {
    #[error("the file is missing")]
    Missing,
    #[error("the format is not supported")]
    Unsupported,
    #[error("the audio does not decode")]
    Undecodable,
}

/// Decodes a file the way playback does, before the file enters the library.
pub trait AudioCheck: Send + Sync {
    fn check(
        &self,
        path: &Path,
        container: AudioContainer,
    ) -> Result<DecodedAudio, AudioCheckError>;
}
