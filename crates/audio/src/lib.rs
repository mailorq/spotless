// SPDX-License-Identifier: GPL-3.0-or-later
mod control;
mod decode;
#[cfg(test)]
mod fixtures;
mod queue;
mod resample;
#[cfg_attr(not(test), expect(dead_code, reason = "used by the playback engine"))]
mod session;
#[cfg_attr(not(test), expect(dead_code, reason = "used by the playback engine"))]
mod source;

pub use control::{Controller, Effect, PlaybackError, RESTART_THRESHOLD, Snapshot};
pub use queue::{EntryId, MAX_QUEUE_LEN, Queue, QueueEntry};
