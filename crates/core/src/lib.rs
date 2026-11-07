// SPDX-License-Identifier: GPL-3.0-or-later
mod backoff;
mod cancel;
mod check;
mod error;
mod ids;
mod media;
mod model;
mod player;
mod url_policy;

pub use backoff::jittered_backoff;
pub use cancel::Cancel;
pub use check::{AudioCheck, AudioCheckError, DecodedAudio};
pub use error::DomainError;
pub use ids::{AlbumId, ArtistId, ContentHash, PlaylistId, PlaylistItemId, TrackId};
pub use media::{AudioContainer, AudioProperties};
pub use model::{
    AlbumRef, AlbumSummary, ArtistSummary, MAX_TRACK_ARTISTS, NewAlbum, NewTrack, Playlist,
    PlaylistItem, TextKind, Track, normalize_playlist_name, storable_text,
};
pub use player::{PlaybackStatus, RepeatMode, Volume};
pub use url_policy::{MAX_URL_LEN, UrlError, check_url, is_public_address};
