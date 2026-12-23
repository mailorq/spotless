// SPDX-License-Identifier: GPL-3.0-or-later
mod cover;
mod detect;
mod error;
mod mp3;
mod ogg;
mod pipeline;
mod policy;
mod probe;
mod quarantine;

pub use cover::{Cover, Picture};
pub use detect::{Detected, SourceFormat, detect, detect_format};
pub use error::{IngestError, Rejection};
pub use pipeline::{Ingest, Ingested};
pub use policy::{Limits, StorageMode};
pub use quarantine::Quarantine;
