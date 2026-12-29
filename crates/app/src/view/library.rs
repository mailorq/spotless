// SPDX-License-Identifier: GPL-3.0-or-later
//! Tracks, albums and artists as the interface shows them.
use serde::{Deserialize, Serialize};
use spotless_core::{AlbumSummary, ArtistSummary, ContentHash, Track, UngroupedTracks};

/// The name of a cover in an address of the `cover` scheme.
pub(super) fn cover_name(cover: Option<ContentHash>) -> Option<String> {
    cover.map(|cover| cover.to_hex())
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackSummary {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration_ms: Option<u64>,
    pub container: &'static str,
    pub codec: String,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate_hz: Option<u32>,
    pub lossless: bool,
    /// The cover to show, that of its album if the file has no picture.
    pub cover: Option<String>,
}

pub fn track_summary(track: &Track) -> TrackSummary {
    TrackSummary {
        id: track.id.to_string(),
        title: track.title.clone(),
        artists: track.artists.clone(),
        album: track.album.as_ref().map(|album| album.title.clone()),
        album_id: track.album.as_ref().map(|album| album.id.to_string()),
        track_number: track.track_number,
        disc_number: track.disc_number,
        duration_ms: track.duration_ms,
        container: track.audio.container.extension(),
        codec: track.audio.codec.clone(),
        bitrate_kbps: track.audio.bitrate_kbps,
        sample_rate_hz: track.audio.sample_rate_hz,
        lossless: track.audio.lossless,
        cover: cover_name(track.cover),
    }
}

/// What the details of a track show besides its row.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackDetails {
    pub track: TrackSummary,
    pub album_artist: Option<String>,
    pub year: Option<i32>,
    pub channels: Option<u8>,
    pub size_bytes: u64,
    pub added_at_ms: i64,
}

pub fn track_details(track: &Track) -> TrackDetails {
    let album = track.album.as_ref();
    TrackDetails {
        track: track_summary(track),
        album_artist: album.and_then(|album| album.artist.clone()),
        year: album.and_then(|album| album.year),
        channels: track.audio.channels,
        size_bytes: track.size_bytes,
        added_at_ms: track.added_at_ms,
    }
}

/// The tracks no album and no artist lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    NoAlbum,
    NoArtist,
}

/// How many tracks each group has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Groups {
    pub no_album: u32,
    pub no_artist: u32,
}

impl From<UngroupedTracks> for Groups {
    fn from(tracks: UngroupedTracks) -> Self {
        Self {
            no_album: tracks.no_album,
            no_artist: tracks.no_artist,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumItem {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    pub year: Option<i32>,
    pub track_count: u32,
    pub cover: Option<String>,
}

pub fn album_item(album: &AlbumSummary) -> AlbumItem {
    AlbumItem {
        id: album.id.to_string(),
        title: album.title.clone(),
        artist: album.artist.clone(),
        year: album.year,
        track_count: album.track_count,
        cover: cover_name(album.cover),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistItem {
    pub id: String,
    pub name: String,
    pub track_count: u32,
}

pub fn artist_item(artist: &ArtistSummary) -> ArtistItem {
    ArtistItem {
        id: artist.id.to_string(),
        name: artist.name.clone(),
        track_count: artist.track_count,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use spotless_core::{AlbumId, AlbumRef, AudioContainer, AudioProperties, TrackId};

    use super::*;

    #[test]
    fn a_track_crosses_with_its_details_and_the_name_of_its_cover() {
        let (id, album) = (TrackId::generate(), AlbumId::generate());
        let track = Track {
            id,
            title: "Song".into(),
            artists: vec!["One".into()],
            album: Some(AlbumRef {
                id: album,
                title: "Disc".into(),
                artist: Some("Band".into()),
                year: Some(2004),
            }),
            track_number: Some(2),
            disc_number: None,
            duration_ms: Some(1_000),
            cover: Some(ContentHash::from_bytes([0xab; 32])),
            audio: AudioProperties {
                container: AudioContainer::Flac,
                codec: "flac".into(),
                bitrate_kbps: Some(900),
                sample_rate_hz: Some(44_100),
                channels: Some(2),
                lossless: true,
            },
            content_hash: ContentHash::from_bytes([1; 32]),
            size_bytes: 4_096,
            added_at_ms: 1_700_000_000_000,
        };
        assert_eq!(
            serde_json::to_value(track_details(&track)).unwrap(),
            json!({
                "track": {
                    "id": id.to_string(),
                    "title": "Song",
                    "artists": ["One"],
                    "album": "Disc",
                    "albumId": album.to_string(),
                    "trackNumber": 2,
                    "discNumber": null,
                    "durationMs": 1_000,
                    "container": "flac",
                    "codec": "flac",
                    "bitrateKbps": 900,
                    "sampleRateHz": 44_100,
                    "lossless": true,
                    "cover": "ab".repeat(32),
                },
                "albumArtist": "Band",
                "year": 2004,
                "channels": 2,
                "sizeBytes": 4_096,
                "addedAtMs": 1_700_000_000_000_i64,
            })
        );
    }

    #[test]
    fn groups_are_named_and_counted() {
        let groups = Groups::from(UngroupedTracks {
            no_album: 3,
            no_artist: 0,
        });
        assert_eq!(
            serde_json::to_value(groups).unwrap(),
            json!({ "noAlbum": 3, "noArtist": 0 })
        );
        let group = |name| serde_json::from_value::<Group>(json!(name));
        assert_eq!(group("noAlbum").unwrap(), Group::NoAlbum);
        assert_eq!(group("noArtist").unwrap(), Group::NoArtist);
        assert!(group("noTitle").is_err());
    }
}
