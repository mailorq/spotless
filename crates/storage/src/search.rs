// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds tracks, albums, artists and playlists by their names.
use std::collections::HashMap;
use std::hash::Hash;
use std::str::FromStr;
use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::{Connection, Row};
use spotless_core::{
    AlbumId, AlbumSummary, ArtistId, ArtistSummary, DomainError, FoldedText, Playlist, PlaylistId,
    Relevance, SearchQuery, Track, TrackId, WordSet,
};

use crate::error::Result;
use crate::playlists;
use crate::store::{self, Store, parse_column};

/// The best matches of one kind and the number of all of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Matches<T> {
    pub items: Vec<T>,
    pub total: usize,
}

/// What a query finds besides the list of its tracks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchResults {
    pub tracks: usize,
    pub albums: Matches<AlbumSummary>,
    pub artists: Matches<ArtistSummary>,
    pub playlists: Matches<Playlist>,
}

/// The names of the library as they were read last. Reading and folding them takes most of the
/// time of a search, so they are read again only after a commit.
#[derive(Default)]
pub(crate) struct NameCache(Mutex<Option<(u32, Arc<Names>)>>);

impl NameCache {
    /// Must not be called from inside `Store::read`: whoever holds this lock waits for a reader,
    /// and a checkpoint lets no reader in until the current ones are done.
    pub(crate) fn get(&self, store: &Store) -> Result<Arc<Names>> {
        let mut cached = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Taken before the names are read, so a commit in between makes them outdated.
        let version = store.commits();
        if let Some((read_at, names)) = &*cached
            && *read_at == version
        {
            return Ok(Arc::clone(names));
        }
        let names = Arc::new(store.read(Names::load)?);
        *cached = Some((version, Arc::clone(&names)));
        Ok(names)
    }
}

struct TrackNames {
    id: TrackId,
    title: FoldedText,
    /// An index into `Names::albums`.
    album: Option<usize>,
}

struct AlbumNames {
    id: AlbumId,
    title: FoldedText,
    /// An index into `Names::artists`.
    artist: Option<usize>,
    has_tracks: bool,
}

struct ArtistNames {
    id: ArtistId,
    name: FoldedText,
    has_tracks: bool,
}

pub(crate) struct Names {
    /// In the order they were added.
    tracks: Vec<TrackNames>,
    /// Pairs of indexes into `tracks` and `artists`.
    credits: Vec<(usize, usize)>,
    albums: Vec<AlbumNames>,
    artists: Vec<ArtistNames>,
}

impl Names {
    fn load(connection: &Connection) -> Result<Self> {
        let mut artists = read(connection, "SELECT id, name FROM artists", |row| {
            Ok(ArtistNames {
                id: parse_column(row, 0)?,
                name: folded(row, 1)?,
                has_tracks: false,
            })
        })?;
        let artist_at = places(artists.iter().map(|artist| artist.id));
        let mut albums = read(
            connection,
            "SELECT id, title, album_artist_id FROM albums",
            |row| {
                let artist: Option<ArtistId> = parse_optional(row, 2)?;
                Ok(AlbumNames {
                    id: parse_column(row, 0)?,
                    title: folded(row, 1)?,
                    artist: artist.and_then(|id| artist_at.get(&id).copied()),
                    has_tracks: false,
                })
            },
        )?;
        let album_at = places(albums.iter().map(|album| album.id));
        let tracks = read(
            connection,
            "SELECT id, title, album_id FROM tracks ORDER BY added_at_ms, id",
            |row| {
                let album: Option<AlbumId> = parse_optional(row, 2)?;
                Ok(TrackNames {
                    id: parse_column(row, 0)?,
                    title: folded(row, 1)?,
                    album: album.and_then(|id| album_at.get(&id).copied()),
                })
            },
        )?;
        for album in tracks.iter().filter_map(|track| track.album) {
            albums[album].has_tracks = true;
        }
        let track_at = places(tracks.iter().map(|track| track.id));
        let credits: Vec<(usize, usize)> = read(
            connection,
            "SELECT track_id, artist_id FROM track_artists",
            |row| {
                let track: TrackId = parse_column(row, 0)?;
                let artist: ArtistId = parse_column(row, 1)?;
                Ok(track_at
                    .get(&track)
                    .copied()
                    .zip(artist_at.get(&artist).copied()))
            },
        )?
        .into_iter()
        .flatten()
        .collect();
        for (_, artist) in &credits {
            artists[*artist].has_tracks = true;
        }
        Ok(Self {
            tracks,
            credits,
            albums,
            artists,
        })
    }

    /// The tracks whose title, artists and album together hold every word. Titles that fit
    /// better come first, equal ones in the order they were added.
    pub(crate) fn tracks(&self, query: &SearchQuery) -> Vec<TrackId> {
        let artists: Vec<WordSet> = self
            .artists
            .iter()
            .map(|artist| query.words_in(&artist.name))
            .collect();
        let albums: Vec<WordSet> = self
            .albums
            .iter()
            .map(|album| query.words_in(&album.title))
            .collect();
        let mut related: Vec<WordSet> = self
            .tracks
            .iter()
            .map(|track| track.album.map(|album| albums[album]).unwrap_or_default())
            .collect();
        for (track, artist) in &self.credits {
            related[*track] = related[*track].union(artists[*artist]);
        }
        let mut found: Vec<(Relevance, TrackId)> = self
            .tracks
            .iter()
            .zip(related)
            .filter_map(|(track, related)| {
                Some((query.relevance(&track.title, related)?, track.id))
            })
            .collect();
        found.sort_by_key(|(relevance, _)| *relevance);
        found.into_iter().map(|(_, id)| id).collect()
    }
}

/// An album or an artist without tracks is left out, as in the lists of the library.
pub(crate) fn search(
    connection: &Connection,
    names: &Names,
    query: &SearchQuery,
    limit: usize,
) -> Result<SearchResults> {
    let albums = names.albums.iter().filter(|album| album.has_tracks);
    let albums = albums.filter_map(|album| {
        let artist = album.artist.map(|artist| &names.artists[artist].name);
        let related = artist.map(|name| query.words_in(name)).unwrap_or_default();
        Some((
            query.relevance(&album.title, related)?,
            &album.title,
            album.id,
        ))
    });
    let artists = names.artists.iter().filter(|artist| artist.has_tracks);
    let artists = artists.filter_map(|artist| {
        let relevance = query.relevance(&artist.name, WordSet::default())?;
        Some((relevance, &artist.name, artist.id))
    });
    let playlists: Vec<(PlaylistId, FoldedText)> =
        read(connection, "SELECT id, name FROM playlists", |row| {
            Ok((parse_column(row, 0)?, folded(row, 1)?))
        })?;
    let playlists = playlists
        .iter()
        .filter_map(|(id, name)| Some((query.relevance(name, WordSet::default())?, name, *id)));
    Ok(SearchResults {
        tracks: names.tracks(query).len(),
        albums: best(albums, limit, |id| store::get_album(connection, id))?,
        artists: best(artists, limit, |id| store::get_artist(connection, id))?,
        playlists: best(playlists, limit, |id| playlists::get(connection, id))?,
    })
}

/// Better matches first, equal ones by name. One deleted since the names were read is left out.
fn best<'a, I: Copy + Ord, T>(
    found: impl Iterator<Item = (Relevance, &'a FoldedText, I)>,
    limit: usize,
    get: impl Fn(I) -> Result<Option<T>>,
) -> Result<Matches<T>> {
    let mut found: Vec<_> = found.collect();
    found.sort_unstable();
    let items = found
        .iter()
        .take(limit)
        .filter_map(|(_, _, id)| get(*id).transpose())
        .collect::<Result<_>>()?;
    Ok(Matches {
        items,
        total: found.len(),
    })
}

/// A track deleted since the names were read is left out.
pub(crate) fn tracks(
    connection: &Connection,
    names: &Names,
    query: &SearchQuery,
    limit: u32,
    offset: u32,
) -> Result<Vec<Track>> {
    names
        .tracks(query)
        .into_iter()
        .skip(offset as usize)
        .take(limit as usize)
        .filter_map(|id| store::get_track(connection, id).transpose())
        .collect()
}

fn read<T>(
    connection: &Connection,
    sql: &str,
    from_row: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut statement = connection.prepare_cached(sql)?;
    let rows = statement
        .query_map([], from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn places<I: Eq + Hash>(ids: impl Iterator<Item = I>) -> HashMap<I, usize> {
    ids.enumerate().map(|(place, id)| (id, place)).collect()
}

fn folded(row: &Row<'_>, index: usize) -> rusqlite::Result<FoldedText> {
    Ok(FoldedText::new(row.get_ref(index)?.as_str()?))
}

fn parse_optional<T: FromStr<Err = DomainError>>(
    row: &Row<'_>,
    index: usize,
) -> rusqlite::Result<Option<T>> {
    match row.get_ref(index)? {
        rusqlite::types::ValueRef::Null => Ok(None),
        _ => parse_column(row, index).map(Some),
    }
}
