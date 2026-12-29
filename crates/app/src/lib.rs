// SPDX-License-Identifier: GPL-3.0-or-later
//! What the application does, whatever shows it. The operations of [`App`] take and give plain
//! values and block the thread they run on; whoever calls them picks one that may wait.
// A release has no terminal, so what goes wrong is told to the journal.
#![deny(clippy::print_stderr, clippy::print_stdout)]

mod app;
mod covers;
mod import;
pub mod journal;
mod library;
mod listening;
mod location;
pub mod media;
mod player;
mod playlists;
mod search;
mod shell;
mod slot;
mod tools;
pub mod view;

pub use app::{App, Update};
pub use shell::{Event, Shell};
pub use slot::cancelled;
pub use spotless_core::Cancel;
pub use tools::{GITHUB_HOSTS, Installation, Throttle};
