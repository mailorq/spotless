// SPDX-License-Identifier: GPL-3.0-or-later
mod backoff;
mod cancel;
mod check;
mod error;
mod ids;
mod job;
mod media;
mod model;
mod player;
mod search;
mod source;
mod url_policy;

pub use backoff::jittered_backoff;
pub use cancel::Cancel;
pub use check::{AudioCheck, AudioCheckError, DecodedAudio};
pub use error::DomainError;
pub use ids::{AlbumId, ArtistId, ContentHash, JobId, PlaylistId, PlaylistItemId, TrackId};
pub use job::{
    JOB_CODE_INTERRUPTED, JOB_CODE_PANICKED, Job, JobCounts, JobOutcome, JobState,
    MAX_JOB_ATTEMPTS, MAX_JOB_DELAY, MAX_JOB_DEPTH, MAX_JOB_KEY_BYTES, MAX_JOB_PAYLOAD_BYTES,
    NewJob, check_job_code,
};
pub use media::{AudioContainer, AudioProperties};
pub use model::{
    AddedTracks, AlbumRef, AlbumSummary, AlbumUpdate, ArtistSummary, Duplicates, MAX_TRACK_ARTISTS,
    NewAlbum, NewTrack, Playlist, PlaylistItem, PlaylistTrack, TagUpdate, TextKind, Track,
    TrackList, UngroupedTracks, normalize_playlist_name, storable_text,
};
pub use player::{PlaybackStatus, RepeatMode, Volume};
pub use search::{FoldedText, MAX_QUERY_CHARS, Relevance, SearchQuery, WordSet};
pub use source::{SourceError, SourceItem, TrackSource};
pub use url_policy::{MAX_URL_LEN, UrlError, check_url, is_public_address};
