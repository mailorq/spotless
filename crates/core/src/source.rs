// SPDX-License-Identifier: GPL-3.0-or-later
use std::path::Path;
use std::time::Duration;

use crate::Cancel;

/// One recording a source offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceItem {
    /// Names the item to the source that listed it; the application does not read it.
    pub id: String,
    /// For choosing among items. Tags of a fetched file are read from the file itself.
    pub title: String,
    pub duration: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    #[error("the reference names nothing")]
    NotFound,
    #[error("the source does not allow this")]
    Refused,
    #[error("the file is larger than allowed")]
    TooLarge,
    #[error("the source could not be reached")]
    Unavailable,
    #[error("the work was cancelled")]
    Cancelled,
}

/// Brings audio from somewhere other than a folder of the user. The application ships no
/// implementation; the rules for one are in `docs/extending.md`.
pub trait TrackSource: Send + Sync {
    /// Lists what `reference` names without fetching any audio.
    fn list(&self, reference: &str, cancel: &Cancel) -> Result<Vec<SourceItem>, SourceError>;

    /// Writes the audio of `item` as new files inside the existing directory `dir`, at most
    /// `max_bytes` in total, and nothing outside it. The caller scans `dir` and imports what
    /// it finds like a folder of the user, so no result of a source is trusted as it is.
    fn fetch(
        &self,
        item: &SourceItem,
        dir: &Path,
        max_bytes: u64,
        cancel: &Cancel,
    ) -> Result<(), SourceError>;
}
