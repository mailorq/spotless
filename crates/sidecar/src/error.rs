// SPDX-License-Identifier: GPL-3.0-or-later
use std::io;
use std::path::PathBuf;

use crate::ToolKind;

#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("{} is missing", .0.name())]
    Missing(ToolKind),
    #[error("{0} is not a regular file")]
    NotAFile(PathBuf),
    #[error("{} does not match its pinned hash", .0.name())]
    HashMismatch(ToolKind),
    #[error("no pinned hash for {} on this target", .0.name())]
    NotPinned(ToolKind),
    #[error("{0} is missing or does not match its pinned hash")]
    Mismatch(PathBuf),
    #[error("{0} does not belong to the pinned build")]
    Foreign(PathBuf),
    #[error("{} changed after it was checked", .0.name())]
    Changed(ToolKind),
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    // Not transparent: the source has to name the error itself, not what caused it.
    #[error("{0}")]
    Tool(#[from] ToolError),
    #[error("the process could not be started: {0}")]
    Spawn(#[source] io::Error),
    #[error("waiting for the process failed: {0}")]
    Wait(#[source] io::Error),
    #[error("the process did not finish in time")]
    TimedOut,
    #[error("the process was cancelled")]
    Cancelled,
    #[error("the process wrote more output than allowed")]
    OutputTooLarge,
}
