// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use spotless_core::{
    AddedTracks, ContentHash, Duplicates, Playlist, PlaylistId, PlaylistItem, PlaylistItemId,
    PlaylistTrack, TrackId,
};

use crate::covers;
use crate::db;
use crate::error::{Result, StorageError};
use crate::store::{self, parse_column, parse_optional_column, sql_index};

/// The most entries one playlist holds.
pub const MAX_PLAYLIST_ITEMS: usize = 100_000;

const PLAYLIST_SELECT: &str = "SELECT p.id, p.name, p.created_at_ms, p.updated_at_ms, \
     (SELECT count(*) FROM playlist_items i WHERE i.playlist_id = p.id), p.cover_hash \
     FROM playlists p";

/// The cover is the one the user chose only.
fn playlist_from_row(row: &Row<'_>) -> rusqlite::Result<Playlist> {
    let cover: Option<ContentHash> = parse_optional_column(row, 5)?;
    Ok(Playlist {
        id: parse_column(row, 0)?,
        name: row.get(1)?,
        created_at_ms: row.get(2)?,
        updated_at_ms: row.get(3)?,
        item_count: row.get(4)?,
        cover,
        own_cover: cover.is_some(),
    })
}

fn with_cover(connection: &Connection, playlist: Playlist) -> Result<Playlist> {
    if playlist.own_cover {
        return Ok(playlist);
    }
    let cover = covers::of_first_track(connection, &playlist.id.to_string())?;
    Ok(Playlist { cover, ..playlist })
}

pub(crate) fn create(
    transaction: &Transaction<'_>,
    name: &str,
    tracks: &[TrackId],
) -> Result<Playlist> {
    let id = PlaylistId::generate();
    transaction.execute(
        "INSERT INTO playlists (id, name, created_at_ms, updated_at_ms) VALUES (?1, ?2, ?3, ?3)",
        params![id.to_string(), name, db::now_ms()],
    )?;
    append(transaction, &id.to_string(), 0, tracks)?;
    get(transaction, id)?.ok_or(StorageError::NotFound("playlist"))
}

/// Returns the playlist under its new name.
pub(crate) fn rename(
    transaction: &Transaction<'_>,
    id: PlaylistId,
    name: &str,
) -> Result<Playlist> {
    transaction.execute(
        "UPDATE playlists SET name = ?2, updated_at_ms = ?3 WHERE id = ?1",
        params![id.to_string(), name, db::now_ms()],
    )?;
    get(transaction, id)?.ok_or(StorageError::NotFound("playlist"))
}

/// Returns the cover the user had chosen for it.
pub(crate) fn delete(transaction: &Transaction<'_>, id: PlaylistId) -> Result<Option<ContentHash>> {
    let cover = chosen_cover(transaction, id)?;
    transaction.execute("DELETE FROM playlists WHERE id = ?1", [id.to_string()])?;
    Ok(cover)
}

fn chosen_cover(connection: &Connection, id: PlaylistId) -> Result<Option<ContentHash>> {
    connection
        .query_row(
            "SELECT cover_hash FROM playlists WHERE id = ?1",
            [id.to_string()],
            |row| parse_optional_column(row, 0),
        )
        .optional()?
        .ok_or(StorageError::NotFound("playlist"))
}

/// Sets the cover the user chose, or takes it away; returns the one it had before.
pub(crate) fn set_cover(
    transaction: &Transaction<'_>,
    id: PlaylistId,
    cover: Option<&ContentHash>,
) -> Result<Option<ContentHash>> {
    let before = chosen_cover(transaction, id)?;
    transaction.execute(
        "UPDATE playlists SET cover_hash = ?2, updated_at_ms = ?3 WHERE id = ?1",
        params![id.to_string(), cover.map(ContentHash::to_hex), db::now_ms()],
    )?;
    Ok(before)
}

pub(crate) fn get(connection: &Connection, id: PlaylistId) -> Result<Option<Playlist>> {
    let playlist = connection
        .query_row(
            &format!("{PLAYLIST_SELECT} WHERE p.id = ?1"),
            [id.to_string()],
            playlist_from_row,
        )
        .optional()?;
    playlist
        .map(|playlist| with_cover(connection, playlist))
        .transpose()
}

/// Playlists in the order they were created.
pub(crate) fn list(connection: &Connection, limit: u32, offset: u32) -> Result<Vec<Playlist>> {
    let mut statement = connection.prepare_cached(&format!(
        "{PLAYLIST_SELECT} ORDER BY p.created_at_ms, p.id LIMIT ?1 OFFSET ?2"
    ))?;
    let playlists: Vec<Playlist> = statement
        .query_map([limit, offset], playlist_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    playlists
        .into_iter()
        .map(|playlist| with_cover(connection, playlist))
        .collect()
}

fn ensure_playlist(connection: &Connection, id: &str) -> Result<()> {
    let exists: Option<i64> = connection
        .query_row("SELECT 1 FROM playlists WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()?;
    exists.map(|_| ()).ok_or(StorageError::NotFound("playlist"))
}

pub(crate) fn items(connection: &Connection, id: PlaylistId) -> Result<Vec<PlaylistItem>> {
    let key = id.to_string();
    ensure_playlist(connection, &key)?;
    let mut statement = connection.prepare_cached(
        "SELECT id, track_id, position, added_at_ms FROM playlist_items \
         WHERE playlist_id = ?1 ORDER BY position, id",
    )?;
    let items = statement
        .query_map([key], |row| {
            Ok(PlaylistItem {
                id: PlaylistItemId(row.get(0)?),
                track_id: parse_column(row, 1)?,
                position: row.get(2)?,
                added_at_ms: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(items)
}

/// A page of the playlist with the tracks of its items.
pub(crate) fn tracks(
    connection: &Connection,
    id: PlaylistId,
    limit: u32,
    offset: u32,
) -> Result<Vec<PlaylistTrack>> {
    let key = id.to_string();
    ensure_playlist(connection, &key)?;
    let mut statement = connection.prepare_cached(
        "SELECT id, track_id FROM playlist_items WHERE playlist_id = ?1 \
         ORDER BY position, id LIMIT ?2 OFFSET ?3",
    )?;
    let page: Vec<(PlaylistItemId, TrackId)> = statement
        .query_map(params![key, limit, offset], |row| {
            Ok((PlaylistItemId(row.get(0)?), parse_column(row, 1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    page.into_iter()
        .map(|(item, track)| {
            let track = store::get_track(connection, track)?
                .ok_or(StorageError::CorruptValue("playlist_items.track_id"))?;
            Ok(PlaylistTrack { item, track })
        })
        .collect()
}

/// The track of every item, in playlist order.
pub(crate) fn track_ids(connection: &Connection, id: PlaylistId) -> Result<Vec<TrackId>> {
    let key = id.to_string();
    ensure_playlist(connection, &key)?;
    let mut statement = connection.prepare_cached(
        "SELECT track_id FROM playlist_items WHERE playlist_id = ?1 ORDER BY position, id",
    )?;
    let ids = statement
        .query_map([key], |row| parse_column(row, 0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// Appends the tracks. The check for duplicates and the insert are one transaction, so the
/// answer of `Duplicates::Refuse` and what `Duplicates::Skip` leaves out are never outdated.
pub(crate) fn add(
    transaction: &Transaction<'_>,
    playlist: PlaylistId,
    tracks: &[TrackId],
    on_duplicates: Duplicates,
) -> Result<AddedTracks> {
    let present = track_ids(transaction, playlist)?;
    let len = present.len();
    let mut held: HashSet<TrackId> = present.into_iter().collect();
    let duplicates = tracks.iter().filter(|track| held.contains(track)).count();
    let wanted: Vec<TrackId> = match on_duplicates {
        Duplicates::Refuse if duplicates > 0 => Vec::new(),
        Duplicates::Refuse | Duplicates::Add => tracks.to_vec(),
        Duplicates::Skip => tracks
            .iter()
            .copied()
            .filter(|track| held.insert(*track))
            .collect(),
    };
    let key = playlist.to_string();
    let items = append(transaction, &key, len, &wanted)?;
    if !items.is_empty() {
        touch_playlist(transaction, &key, db::now_ms())?;
    }
    Ok(AddedTracks { items, duplicates })
}

/// Adds the tracks after the `len` items the playlist has.
fn append(
    transaction: &Transaction<'_>,
    playlist: &str,
    len: usize,
    tracks: &[TrackId],
) -> Result<Vec<PlaylistItemId>> {
    if len.saturating_add(tracks.len()) > MAX_PLAYLIST_ITEMS {
        return Err(StorageError::PlaylistTooLarge(MAX_PLAYLIST_ITEMS));
    }
    let now = db::now_ms();
    let mut track_exists = transaction.prepare_cached("SELECT 1 FROM tracks WHERE id = ?1")?;
    let mut insert = transaction.prepare_cached(
        "INSERT INTO playlist_items (playlist_id, track_id, position, added_at_ms) \
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    let mut added = Vec::with_capacity(tracks.len());
    for (offset, track) in tracks.iter().enumerate() {
        let track = track.to_string();
        if !track_exists.exists([&track])? {
            return Err(StorageError::NotFound("track"));
        }
        insert.execute(params![playlist, track, sql_index(len + offset)?, now])?;
        added.push(PlaylistItemId(transaction.last_insert_rowid()));
    }
    Ok(added)
}

pub(crate) fn remove(
    transaction: &Transaction<'_>,
    playlist: PlaylistId,
    items: &[PlaylistItemId],
) -> Result<()> {
    let key = playlist.to_string();
    ensure_playlist(transaction, &key)?;
    let order = ordered_item_ids(transaction, &key)?;
    let present: HashSet<i64> = order.iter().copied().collect();
    let requested: HashSet<i64> = items.iter().map(|item| item.0).collect();
    if !requested.is_subset(&present) {
        return Err(StorageError::NotFound("playlist item"));
    }
    if requested.is_empty() {
        return Ok(());
    }
    let mut delete = transaction.prepare_cached("DELETE FROM playlist_items WHERE id = ?1")?;
    for item in &requested {
        delete.execute([item])?;
    }
    let remaining: Vec<i64> = order
        .into_iter()
        .filter(|item| !requested.contains(item))
        .collect();
    write_positions(transaction, &remaining)?;
    touch_playlist(transaction, &key, db::now_ms())
}

/// Puts the items, in the order they have in the playlist, right before the item `before`, or
/// at the end. When `before` is one of the moved items, they gather at its place.
pub(crate) fn move_items(
    transaction: &Transaction<'_>,
    playlist: PlaylistId,
    items: &[PlaylistItemId],
    before: Option<PlaylistItemId>,
) -> Result<()> {
    let key = playlist.to_string();
    ensure_playlist(transaction, &key)?;
    let order = ordered_item_ids(transaction, &key)?;
    let requested: HashSet<i64> = items.iter().map(|item| item.0).collect();
    let target = match before {
        Some(before) => order
            .iter()
            .position(|item| *item == before.0)
            .ok_or(StorageError::NotFound("playlist item"))?,
        None => order.len(),
    };
    let moves = |item: &i64| requested.contains(item);
    let moved: Vec<i64> = order.iter().copied().filter(moves).collect();
    if moved.len() != requested.len() {
        return Err(StorageError::NotFound("playlist item"));
    }
    let (ahead, behind) = order.split_at(target);
    let stay =
        |part: &[i64]| -> Vec<i64> { part.iter().copied().filter(|item| !moves(item)).collect() };
    let reordered = [stay(ahead), moved, stay(behind)].concat();
    if reordered == order {
        return Ok(());
    }
    write_positions(transaction, &reordered)?;
    touch_playlist(transaction, &key, db::now_ms())
}

fn ordered_item_ids(connection: &Connection, playlist: &str) -> Result<Vec<i64>> {
    let mut statement = connection.prepare_cached(
        "SELECT id FROM playlist_items WHERE playlist_id = ?1 ORDER BY position, id",
    )?;
    let ids = statement
        .query_map([playlist], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// Renumbers the items after some of them went with their track.
pub(crate) fn close_gaps(transaction: &Transaction<'_>, playlist: &str, now: i64) -> Result<()> {
    let order = ordered_item_ids(transaction, playlist)?;
    write_positions(transaction, &order)?;
    touch_playlist(transaction, playlist, now)
}

fn write_positions(transaction: &Transaction<'_>, order: &[i64]) -> Result<()> {
    let mut update = transaction.prepare_cached(
        "UPDATE playlist_items SET position = ?1 WHERE id = ?2 AND position <> ?1",
    )?;
    for (position, id) in order.iter().enumerate() {
        update.execute(params![sql_index(position)?, id])?;
    }
    Ok(())
}

fn touch_playlist(transaction: &Transaction<'_>, playlist: &str, now: i64) -> Result<()> {
    transaction.execute(
        "UPDATE playlists SET updated_at_ms = ?2 WHERE id = ?1",
        params![playlist, now],
    )?;
    Ok(())
}
