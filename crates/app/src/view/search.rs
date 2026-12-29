// SPDX-License-Identifier: GPL-3.0-or-later
//! What the interface searches for and what it gets back.
use serde::Serialize;
use spotless_core::{MAX_QUERY_CHARS, SearchQuery};
use spotless_storage::Matches;

use super::{
    AlbumItem, ArtistItem, CommandError, PlaylistCard, album_item, artist_item, playlist_card,
};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found<T> {
    /// The best ones, at most as many as were asked for.
    pub items: Vec<T>,
    pub total: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    /// How many tracks `library_search_tracks` has to give.
    pub track_count: usize,
    pub albums: Found<AlbumItem>,
    pub artists: Found<ArtistItem>,
    pub playlists: Found<PlaylistCard>,
}

fn found<T, U>(matches: &Matches<T>, to_item: impl Fn(&T) -> U) -> Found<U> {
    Found {
        items: matches.items.iter().map(to_item).collect(),
        total: matches.total,
    }
}

pub fn search_results(results: &spotless_storage::SearchResults) -> SearchResults {
    SearchResults {
        track_count: results.tracks,
        albums: found(&results.albums, album_item),
        artists: found(&results.artists, artist_item),
        playlists: found(&results.playlists, playlist_card),
    }
}

/// Text without a word is a query that finds nothing, not an error: the user is still typing.
pub fn search_query(text: &str) -> Result<SearchQuery, CommandError> {
    if text.chars().nth(MAX_QUERY_CHARS).is_some() {
        return Err(CommandError::InvalidInput);
    }
    Ok(SearchQuery::new(text))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use spotless_core::{ArtistId, ArtistSummary, TrackList};

    use super::*;
    use crate::view::{ListSource, track_list};

    #[test]
    fn results_match_what_the_interface_expects() {
        let id = ArtistId::generate();
        let empty = json!({ "items": [], "total": 0 });
        let results = spotless_storage::SearchResults {
            tracks: 7,
            albums: Matches {
                items: Vec::new(),
                total: 0,
            },
            artists: Matches {
                items: vec![ArtistSummary {
                    id,
                    name: "Band".into(),
                    track_count: 7,
                }],
                total: 3,
            },
            playlists: Matches {
                items: Vec::new(),
                total: 0,
            },
        };
        assert_eq!(
            serde_json::to_value(search_results(&results)).unwrap(),
            json!({
                "trackCount": 7,
                "albums": empty,
                "artists": {
                    "items": [{ "id": id.to_string(), "name": "Band", "trackCount": 7 }],
                    "total": 3,
                },
                "playlists": empty,
            })
        );
    }

    #[test]
    fn a_query_is_limited_in_characters_and_may_be_blank() {
        let longest = "\u{1f3b5}".repeat(MAX_QUERY_CHARS);
        assert_eq!(search_query(&longest), Ok(SearchQuery::new(&longest)));
        assert_eq!(
            search_query(&format!("{longest}a")),
            Err(CommandError::InvalidInput)
        );
        assert!(search_query("  ").unwrap().is_empty());
        let source: ListSource =
            serde_json::from_value(json!({ "kind": "search", "query": "Love" })).unwrap();
        assert_eq!(
            track_list(&source),
            Ok(TrackList::Search(SearchQuery::new("love")))
        );
    }
}
