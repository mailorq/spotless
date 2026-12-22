// SPDX-License-Identifier: GPL-3.0-or-later
//! Tracks, albums and artists as the webview shows them.
use serde::Serialize;
use spotless_core::{AlbumSummary, ArtistSummary, Track};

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
}

pub fn album_item(album: &AlbumSummary) -> AlbumItem {
    AlbumItem {
        id: album.id.to_string(),
        title: album.title.clone(),
        artist: album.artist.clone(),
        year: album.year,
        track_count: album.track_count,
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
