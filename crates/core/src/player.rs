// SPDX-License-Identifier: GPL-3.0-or-later
use crate::DomainError;

/// Volume as the position of a volume control, from 0 (silent) to 1 (full scale).
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Volume(f32);

impl Volume {
    pub const MUTED: Self = Self(0.0);
    pub const MAX: Self = Self(1.0);

    pub fn new(level: f32) -> Result<Self, DomainError> {
        if level.is_finite() && (0.0..=1.0).contains(&level) {
            Ok(Self(level))
        } else {
            Err(DomainError::field("volume", "must be between 0 and 1"))
        }
    }

    pub const fn level(self) -> f32 {
        self.0
    }

    /// Linear amplitude factor. A cubic curve follows perceived loudness closely enough that
    /// equal control steps sound like equal changes, and keeps low levels quiet.
    pub fn gain(self) -> f32 {
        self.0 * self.0 * self.0
    }
}

/// A moderate level, so the first track after installation does not start loud.
impl Default for Volume {
    fn default() -> Self {
        Self(0.5)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RepeatMode {
    #[default]
    Off,
    /// Repeats the current track.
    One,
    /// Starts the queue again after its last track.
    All,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PlaybackStatus {
    #[default]
    Stopped,
    Playing,
    Paused,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_accepts_only_finite_levels_between_zero_and_one() {
        for level in [0.0, 0.25, 1.0] {
            assert_eq!(Volume::new(level).map(Volume::level), Ok(level));
        }
        for level in [-0.01, 1.01, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(Volume::new(level).is_err(), "{level}");
        }
    }

    #[test]
    fn gain_is_monotonic_and_spans_silence_to_full_scale() {
        assert_eq!(Volume::MUTED.gain(), 0.0);
        assert_eq!(Volume::MAX.gain(), 1.0);
        let gains: Vec<f32> = (0..=100)
            .map(|step| Volume::new(step as f32 / 100.0).unwrap().gain())
            .collect();
        assert!(gains.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn default_volume_is_moderate() {
        let gain = Volume::default().gain();
        assert!(gain > 0.0 && gain <= 0.25, "{gain}");
    }
}
