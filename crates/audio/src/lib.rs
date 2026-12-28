// SPDX-License-Identifier: GPL-3.0-or-later
mod check;
mod control;
mod decode;
mod engine;
#[cfg(test)]
mod fixtures;
mod mix;
mod output;
mod queue;
mod resample;
mod session;
mod source;
mod window;

pub use check::DecodeCheck;
pub use control::{Controller, Effect, PlaybackError, RESTART_THRESHOLD, Snapshot};
pub use engine::{
    Command, Event, OnEvent, POSITION_INTERVAL, Player, PlayerState, QUEUE_VIEW_LIMIT, QueueView,
    ResolveTrack,
};
pub use queue::{EntryId, MAX_QUEUE_LEN, Queue, QueueContents, QueueEntry};
pub use window::{nearest_position, queue_window};
