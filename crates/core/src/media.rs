// SPDX-License-Identifier: GPL-3.0-or-later
use crate::DomainError;

/// Containers accepted into the file pool. The extension is derived from this value,
/// never from a URL or a user-supplied file name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AudioContainer {
    Mp3,
    Flac,
    Ogg,
    Opus,
    M4a,
    Wav,
}

impl AudioContainer {
    pub const ALL: [Self; 6] = [
        Self::Mp3,
        Self::Flac,
        Self::Ogg,
        Self::Opus,
        Self::M4a,
        Self::Wav,
    ];

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Flac => "flac",
            Self::Ogg => "ogg",
            Self::Opus => "opus",
            Self::M4a => "m4a",
            Self::Wav => "wav",
        }
    }

    pub fn from_extension(value: &str) -> Result<Self, DomainError> {
        Self::ALL
            .into_iter()
            .find(|container| container.extension() == value)
            .ok_or(DomainError::UnsupportedContainer)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioProperties {
    pub container: AudioContainer,
    pub codec: String,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub channels: Option<u8>,
    pub lossless: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_round_trip_and_reject_unknown_values() {
        for container in AudioContainer::ALL {
            assert_eq!(
                AudioContainer::from_extension(container.extension()),
                Ok(container)
            );
        }
        for bad in ["MP3", "exe", "", "mp3.exe", "../mp3"] {
            assert!(AudioContainer::from_extension(bad).is_err(), "{bad}");
        }
    }
}
