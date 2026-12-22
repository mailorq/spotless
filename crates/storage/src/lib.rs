// SPDX-License-Identifier: GPL-3.0-or-later
mod db;
mod error;
mod jobs;
mod library;
mod lock;
mod playlists;
mod pool;
mod search;
mod store;

pub use error::StorageError;
pub use jobs::{Enqueued, RecoveredJobs};
pub use library::{
    DeleteOutcome, FolderState, GcOutcome, GcReport, ImportOutcome, Library, OpenReport,
};
pub use playlists::MAX_PLAYLIST_ITEMS;
pub use search::{Matches, SearchResults};
