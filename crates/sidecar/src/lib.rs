// SPDX-License-Identifier: GPL-3.0-or-later
mod builds;
mod error;
mod install;
mod run;
mod tool;

pub use builds::{BUILDS, Build, PinnedFile, build_for};
pub use error::{RunError, ToolError};
pub use install::{InstallError, install, remove_leftovers};
pub use run::{Output, RunLimits, run};
pub use spotless_core::Cancel;
pub use tool::{Tool, ToolKind, Toolset};

/// The target triple this crate was built for.
pub const TARGET: &str = env!("SPOTLESS_TARGET");
