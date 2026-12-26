// SPDX-License-Identifier: GPL-3.0-or-later
use std::io;
use std::path::PathBuf;

/// Why a file was refused. Each value is a stable code the interface translates; nothing an
/// external tool printed reaches the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum Rejection {
    #[error("the file is larger than allowed")]
    TooLarge,
    #[error("the file is not in a recognized audio container")]
    UnknownFormat,
    #[error("the content does not match the declared type")]
    FormatMismatch,
    #[error("the file could not be read as audio")]
    Unreadable,
    #[error("the file has no audio stream")]
    NoAudio,
    #[error("the file has more than one audio stream")]
    MultipleAudioStreams,
    #[error("the file has streams other than audio and cover art")]
    ExtraStreams,
    #[error("the audio codec is not supported")]
    UnsupportedCodec,
    #[error("the sample rate or channel count is not supported")]
    UnsupportedAudio,
    /// Also used for cover art whose stated size ffmpeg refuses to read.
    #[error("the cover art is larger than allowed")]
    CoverTooLarge,
    #[error("the audio is shorter than allowed")]
    TooShort,
    #[error("the audio is longer than allowed")]
    TooLong,
    #[error("the bit rate is outside the allowed range")]
    BitrateOutOfRange,
    #[error("the file is shorter than its header says")]
    Truncated,
    #[error("the audio does not decode")]
    Undecodable,
    #[error("checking the file took too long")]
    TimedOut,
    /// Another program holds the file open for writing, or it changed while it was copied.
    #[error("the file is still being written")]
    StillWriting,
}

#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    #[error("the file was refused: {0}")]
    Rejected(#[from] Rejection),
    #[error("the import was cancelled")]
    Cancelled,
    #[error("there is not enough free space for the import")]
    NoSpace,
    #[error("{0}")]
    Tool(#[source] spotless_sidecar::RunError),
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// A full volume stops an import rather than failing one file, so it has its own error.
pub(crate) fn io_error(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> IngestError {
    let path = path.into();
    move |source| {
        if source.kind() == io::ErrorKind::StorageFull {
            IngestError::NoSpace
        } else {
            IngestError::Io { path, source }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_volume_is_its_own_error() {
        let full = io_error("x")(io::ErrorKind::StorageFull.into());
        assert!(matches!(full, IngestError::NoSpace));
        let other = io_error("x")(io::ErrorKind::PermissionDenied.into());
        assert!(matches!(other, IngestError::Io { .. }));
    }
}
