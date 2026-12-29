// SPDX-License-Identifier: GPL-3.0-or-later
//! What the interface reads of the library, a page at a time.
use spotless_core::{AlbumId, ArtistId, TrackId};
use spotless_storage::Library;

use crate::app::App;
use crate::journal;
use crate::view::{
    self, AlbumItem, ArtistItem, CommandError, Group, Groups, TrackDetails, TrackSummary,
};

impl App {
    pub fn tracks(&self, limit: u32, offset: u32) -> Result<Vec<TrackSummary>, CommandError> {
        let limit = view::page(limit)?;
        let tracks = self
            .library()?
            .tracks(limit, offset)
            .map_err(journal::unanswered)?;
        Ok(tracks.iter().map(view::track_summary).collect())
    }

    pub fn tracks_by_id(&self, track_ids: &[String]) -> Result<Vec<TrackSummary>, CommandError> {
        tracks_by_id(self.library()?, track_ids)
    }

    pub fn albums(&self, limit: u32, offset: u32) -> Result<Vec<AlbumItem>, CommandError> {
        let albums = self
            .library()?
            .albums(view::page(limit)?, offset)
            .map_err(journal::unanswered)?;
        Ok(albums.iter().map(view::album_item).collect())
    }

    pub fn artists(&self, limit: u32, offset: u32) -> Result<Vec<ArtistItem>, CommandError> {
        let artists = self
            .library()?
            .artists(view::page(limit)?, offset)
            .map_err(journal::unanswered)?;
        Ok(artists.iter().map(view::artist_item).collect())
    }

    pub fn album_tracks(
        &self,
        album: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<TrackSummary>, CommandError> {
        let album: AlbumId = album.parse().map_err(|_| CommandError::InvalidInput)?;
        let tracks = self
            .library()?
            .album_tracks(album, view::page(limit)?, offset)
            .map_err(journal::unanswered)?;
        Ok(tracks.iter().map(view::track_summary).collect())
    }

    pub fn artist_tracks(
        &self,
        artist: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<TrackSummary>, CommandError> {
        let artist: ArtistId = artist.parse().map_err(|_| CommandError::InvalidInput)?;
        let tracks = self
            .library()?
            .artist_tracks(artist, view::page(limit)?, offset)
            .map_err(journal::unanswered)?;
        Ok(tracks.iter().map(view::track_summary).collect())
    }

    pub fn groups(&self) -> Result<Groups, CommandError> {
        let tracks = self
            .library()?
            .ungrouped_tracks()
            .map_err(journal::unanswered)?;
        Ok(tracks.into())
    }

    pub fn group_tracks(
        &self,
        group: Group,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<TrackSummary>, CommandError> {
        let limit = view::page(limit)?;
        let library = self.library()?;
        let tracks = match group {
            Group::NoAlbum => library.tracks_without_album(limit, offset),
            Group::NoArtist => library.tracks_without_artist(limit, offset),
        };
        let tracks = tracks.map_err(journal::unanswered)?;
        Ok(tracks.iter().map(view::track_summary).collect())
    }

    pub fn track_details(&self, track: &str) -> Result<TrackDetails, CommandError> {
        let track: TrackId = track.parse().map_err(|_| CommandError::InvalidInput)?;
        let track = self.library()?.track(track).map_err(journal::unanswered)?;
        track
            .as_ref()
            .map(view::track_details)
            .ok_or(CommandError::ListChanged)
    }
}

fn tracks_by_id(library: &Library, ids: &[String]) -> Result<Vec<TrackSummary>, CommandError> {
    let tracks = library
        .tracks_by_id(&view::page_of_ids(ids)?)
        .map_err(journal::unanswered)?;
    Ok(tracks.iter().map(view::track_summary).collect())
}

#[cfg(test)]
pub(crate) mod tests {
    use spotless_core::{AudioContainer, AudioProperties, NewTrack};

    use super::*;

    pub(crate) fn import(library: &Library, title: &str) -> TrackId {
        let track = NewTrack {
            title: title.into(),
            artists: Vec::new(),
            album: None,
            track_number: None,
            disc_number: None,
            duration_ms: None,
            cover: None,
            audio: AudioProperties {
                container: AudioContainer::Flac,
                codec: "flac".into(),
                bitrate_kbps: None,
                sample_rate_hz: None,
                channels: None,
                lossless: true,
            },
        };
        library
            .import(&mut title.as_bytes(), &track)
            .unwrap()
            .track_id
    }

    #[test]
    fn tracks_are_named_by_id_up_to_one_page_of_them() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();
        let [a, b] = ["A", "B"].map(|title| import(&library, title).to_string());
        let gone = TrackId::generate().to_string();
        let titles = |ids: &[String]| {
            tracks_by_id(&library, ids)
                .map(|tracks| tracks.into_iter().map(|track| track.title).collect())
        };

        assert_eq!(
            titles(&[b, gone.clone(), a]),
            Ok(vec!["B".to_owned(), "A".to_owned()])
        );
        assert_eq!(
            titles(&["../a".to_owned()]),
            Err(CommandError::InvalidInput)
        );
        let page = view::MAX_PAGE as usize;
        assert_eq!(titles(&vec![gone.clone(); page]), Ok(Vec::new()));
        assert_eq!(
            titles(&vec![gone; page + 1]),
            Err(CommandError::InvalidInput)
        );
    }
}
