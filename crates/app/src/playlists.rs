// SPDX-License-Identifier: GPL-3.0-or-later
use spotless_core::{PlaylistId, PlaylistItemId};

use crate::app::App;
use crate::view::{self, AddOutcome, CommandError, OnDuplicates, PlaylistCard, PlaylistEntry};

pub(crate) fn playlist_id(id: &str) -> Result<PlaylistId, CommandError> {
    id.parse().map_err(|_| CommandError::InvalidInput)
}

impl App {
    pub fn playlists(&self, limit: u32, offset: u32) -> Result<Vec<PlaylistCard>, CommandError> {
        let playlists = self
            .library()?
            .playlists(view::page(limit)?, offset)
            .map_err(|error| view::playlist_error(&error))?;
        Ok(playlists.iter().map(view::playlist_card).collect())
    }

    pub fn playlist_tracks(
        &self,
        playlist: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<PlaylistEntry>, CommandError> {
        let entries = self
            .library()?
            .playlist_tracks(playlist_id(playlist)?, view::page(limit)?, offset)
            .map_err(|error| view::playlist_error(&error))?;
        Ok(entries.iter().map(view::playlist_entry).collect())
    }

    pub fn create_playlist(
        &self,
        name: &str,
        track_ids: &[String],
    ) -> Result<PlaylistCard, CommandError> {
        let playlist = self
            .library()?
            .create_playlist(name, &view::tracks_to_add(track_ids)?)
            .map_err(|error| view::playlist_error(&error))?;
        Ok(view::playlist_card(&playlist))
    }

    pub fn rename_playlist(
        &self,
        playlist: &str,
        name: &str,
    ) -> Result<PlaylistCard, CommandError> {
        let playlist = self
            .library()?
            .rename_playlist(playlist_id(playlist)?, name)
            .map_err(|error| view::playlist_error(&error))?;
        Ok(view::playlist_card(&playlist))
    }

    pub fn delete_playlist(&self, playlist: &str) -> Result<(), CommandError> {
        self.library()?
            .delete_playlist(playlist_id(playlist)?)
            .map_err(|error| view::playlist_error(&error))
    }

    pub fn add_to_playlist(
        &self,
        playlist: &str,
        track_ids: &[String],
        duplicates: OnDuplicates,
    ) -> Result<AddOutcome, CommandError> {
        let added = self
            .library()?
            .add_to_playlist(
                playlist_id(playlist)?,
                &view::tracks_to_add(track_ids)?,
                duplicates.into(),
            )
            .map_err(|error| view::playlist_error(&error))?;
        Ok(view::add_outcome(&added))
    }

    pub fn remove_from_playlist(&self, playlist: &str, items: &[i64]) -> Result<(), CommandError> {
        self.library()?
            .remove_from_playlist(playlist_id(playlist)?, &view::playlist_items(items)?)
            .map_err(|error| view::playlist_error(&error))
    }

    pub fn move_in_playlist(
        &self,
        playlist: &str,
        items: &[i64],
        before: Option<i64>,
    ) -> Result<(), CommandError> {
        self.library()?
            .move_in_playlist(
                playlist_id(playlist)?,
                &view::playlist_items(items)?,
                before.map(PlaylistItemId),
            )
            .map_err(|error| view::playlist_error(&error))
    }
}
