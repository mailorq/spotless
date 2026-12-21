// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use spotless_core::{Playlist, PlaylistId, PlaylistItem, PlaylistItemId, TrackId};

use crate::db;
use crate::error::{Result, StorageError};
use crate::store::{parse_column, sql_index};

pub(crate) const MAX_PLAYLIST_ITEMS: usize = 100_000;

const PLAYLIST_SELECT: &str = "SELECT p.id, p.name, p.created_at_ms, p.updated_at_ms, \
     (SELECT count(*) FROM playlist_items i WHERE i.playlist_id = p.id) FROM playlists p";

fn playlist_from_row(row: &Row<'_>) -> rusqlite::Result<Playlist> {
    Ok(Playlist {
        id: parse_column(row, 0)?,
        name: row.get(1)?,
        created_at_ms: row.get(2)?,
        updated_at_ms: row.get(3)?,
        item_count: row.get(4)?,
    })
}

pub(crate) fn create(transaction: &Transaction<'_>, name: &str) -> Result<Playlist> {
    let id = PlaylistId::generate();
    let now = db::now_ms();
    transaction.execute(
        "INSERT INTO playlists (id, name, created_at_ms, updated_at_ms) VALUES (?1, ?2, ?3, ?3)",
        params![id.to_string(), name, now],
    )?;
    Ok(Playlist {
        id,
        name: name.to_owned(),
        created_at_ms: now,
        updated_at_ms: now,
        item_count: 0,
    })
}

pub(crate) fn rename(transaction: &Transaction<'_>, id: PlaylistId, name: &str) -> Result<()> {
    let changed = transaction.execute(
        "UPDATE playlists SET name = ?2, updated_at_ms = ?3 WHERE id = ?1",
        params![id.to_string(), name, db::now_ms()],
    )?;
    if changed == 0 {
        return Err(StorageError::NotFound("playlist"));
    }
    Ok(())
}

pub(crate) fn delete(transaction: &Transaction<'_>, id: PlaylistId) -> Result<()> {
    let changed = transaction.execute("DELETE FROM playlists WHERE id = ?1", [id.to_string()])?;
    if changed == 0 {
        return Err(StorageError::NotFound("playlist"));
    }
    Ok(())
}

pub(crate) fn get(connection: &Connection, id: PlaylistId) -> Result<Option<Playlist>> {
    Ok(connection
        .query_row(
            &format!("{PLAYLIST_SELECT} WHERE p.id = ?1"),
            [id.to_string()],
            playlist_from_row,
        )
        .optional()?)
}

pub(crate) fn list(connection: &Connection) -> Result<Vec<Playlist>> {
    let mut statement =
        connection.prepare_cached(&format!("{PLAYLIST_SELECT} ORDER BY p.created_at_ms, p.id"))?;
    let playlists = statement
        .query_map([], playlist_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(playlists)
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

pub(crate) fn add(
    transaction: &Transaction<'_>,
    playlist: PlaylistId,
    tracks: &[TrackId],
    at: Option<usize>,
) -> Result<Vec<PlaylistItemId>> {
    let key = playlist.to_string();
    ensure_playlist(transaction, &key)?;
    let mut order = ordered_item_ids(transaction, &key)?;
    let position = at.unwrap_or(order.len());
    if tracks.is_empty() && position <= order.len() {
        return Ok(Vec::new());
    }
    if position > order.len() {
        return Err(StorageError::PositionOutOfRange {
            position,
            len: order.len(),
        });
    }
    if order.len().saturating_add(tracks.len()) > MAX_PLAYLIST_ITEMS {
        return Err(StorageError::PlaylistTooLarge(MAX_PLAYLIST_ITEMS));
    }

    let now = db::now_ms();
    let mut added = Vec::with_capacity(tracks.len());
    let mut track_exists = transaction.prepare_cached("SELECT 1 FROM tracks WHERE id = ?1")?;
    let mut insert = transaction.prepare_cached(
        "INSERT INTO playlist_items (playlist_id, track_id, position, added_at_ms) \
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (offset, track) in tracks.iter().enumerate() {
        if !track_exists.exists([track.to_string()])? {
            return Err(StorageError::NotFound("track"));
        }
        insert.execute(params![
            key,
            track.to_string(),
            sql_index(order.len() + offset)?,
            now
        ])?;
        added.push(transaction.last_insert_rowid());
    }
    order.splice(position..position, added.iter().copied());
    write_positions(transaction, &order)?;
    touch_playlist(transaction, &key, now)?;
    Ok(added.into_iter().map(PlaylistItemId).collect())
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

pub(crate) fn move_item(
    transaction: &Transaction<'_>,
    playlist: PlaylistId,
    item: PlaylistItemId,
    to: usize,
) -> Result<()> {
    let key = playlist.to_string();
    ensure_playlist(transaction, &key)?;
    let mut order = ordered_item_ids(transaction, &key)?;
    let from = order
        .iter()
        .position(|candidate| *candidate == item.0)
        .ok_or(StorageError::NotFound("playlist item"))?;
    if to >= order.len() {
        return Err(StorageError::PositionOutOfRange {
            position: to,
            len: order.len(),
        });
    }
    if from == to {
        return Ok(());
    }
    let moved = order.remove(from);
    order.insert(to, moved);
    write_positions(transaction, &order)?;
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
