// SPDX-License-Identifier: GPL-3.0-or-later
use crate::view::{ImportFinished, ImportProgress, Position, Queue, State, ToolsProgress};

/// Something the interface shows changed.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    State(State),
    Queue(Queue),
    Position(Position),
    ImportProgress(ImportProgress),
    ImportFinished(ImportFinished),
    LibraryChanged,
    ToolsProgress(ToolsProgress),
}

/// What shows the application.
pub trait Shell: Send + Sync {
    /// Called from any thread, also from that of the player, so it must return quickly.
    fn tell(&self, event: Event);
}
