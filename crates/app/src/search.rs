// SPDX-License-Identifier: GPL-3.0-or-later
use crate::app::App;
use crate::journal;
use crate::view::{self, CommandError, SearchResults, TrackSummary};

impl App {
    /// The best `limit` albums, artists and playlists for the query and the number of tracks.
    pub fn search(&self, query: &str, limit: u32) -> Result<SearchResults, CommandError> {
        let query = view::search_query(query)?;
        let results = self
            .library()?
            .search(&query, view::page(limit)? as usize)
            .map_err(journal::unanswered)?;
        Ok(view::search_results(&results))
    }

    pub fn search_tracks(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<TrackSummary>, CommandError> {
        let query = view::search_query(query)?;
        let tracks = self
            .library()?
            .search_tracks(&query, view::page(limit)?, offset)
            .map_err(journal::unanswered)?;
        Ok(tracks.iter().map(view::track_summary).collect())
    }
}
