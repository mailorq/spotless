// SPDX-License-Identifier: GPL-3.0-or-later
//! What the application does, whatever shows it. Operations take and give plain values and block
//! the thread they run on; whoever calls them picks one that may wait.
// A release has no terminal, so what goes wrong is told to the journal.
#![deny(clippy::print_stderr, clippy::print_stdout)]

pub mod journal;
pub mod listening;
pub mod location;
pub mod slot;
pub mod view;
