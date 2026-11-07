// SPDX-License-Identifier: GPL-3.0-or-later
mod error;
mod run;
mod tool;

pub use error::{RunError, ToolError};
pub use run::{Output, RunLimits, run};
pub use spotless_core::Cancel;
pub use tool::{PINS, Pin, Tool, ToolKind, Toolset};

/// The target triple this crate was built for.
pub const TARGET: &str = env!("SPOTLESS_TARGET");
