// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use spotless_core::{
    AlbumId, AlbumRef, AlbumSummary, AlbumUpdate, ArtistId, ArtistSummary, AudioContainer,
    AudioProperties, ContentHash, DomainError, NewAlbum, NewTrack, Playlist, PlaylistId,
    PlaylistItem, PlaylistItemId, TagUpdate, Track, TrackId,
};

use crate::db;
use crate::error::{Result, StorageError};

/// The pool file a new track row refers to.
pub(crate) struct PooledFile {
    pub(crate) hash: ContentHash,
    pub(crate) container: AudioContainer,
    pub(crate) size_bytes: u64,
}

/// The row that holds the content of a file, new or already there.
pub(crate) struct InsertedTrack {
    pub(crate) id: TrackId,
    pub(crate) created: bool,
    /// The container of the stored copy; differs from the file's when the content was already
    /// in the library under another container.
    pub(crate) container: AudioContainer,
}

pub(crate) const MAX_PLAYLIST_ITEMS: usize = 100_000;
const MAX_IDLE_READERS: usize = 4;
/// Commits between two looks at the size of the write-ahead log.
const WAL_CHECK_INTERVAL: u32 = 64;
/// A log larger than this is merged into the database and truncated.
const WAL_LIMIT_BYTES: u64 = 32 * 1024 * 1024;

/// Lets the writer close the database to new readers for a moment. A checkpoint restarts
/// the write-ahead log only when no reader uses it, and steady overlapping reads never leave
/// such a moment by themselves, so under constant imports and reads the log would grow
/// without bound. Every reader of the library runs in this process (the library lock keeps
/// others out), so passing through this gate covers all of them.
#[derive(Default)]
struct ReaderGate {
    state: Mutex<GateState>,
    changed: Condvar,
}

#[derive(Default)]
struct GateState {
    readers: usize,
    closed: bool,
}

struct ReaderPass<'a>(&'a ReaderGate);

struct ClosedGate<'a>(&'a ReaderGate);

impl ReaderGate {
    fn enter(&self) -> ReaderPass<'_> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        while state.closed {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        state.readers += 1;
        ReaderPass(self)
    }

    /// Blocks new readers and waits for the current ones to finish. Callers hold the writer
    /// lock, so only one closer exists at a time.
    fn close(&self) -> ClosedGate<'_> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.closed = true;
        while state.readers > 0 {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        ClosedGate(self)
    }
}

impl Drop for ReaderPass<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.readers -= 1;
        self.0.changed.notify_all();
    }
}

impl Drop for ClosedGate<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.closed = false;
        self.0.changed.notify_all();
    }
}

/// A lock handed out in the order it was asked for. A plain mutex may pass from one reader
/// to the next for as long as reads keep coming and leave a writer waiting all that time.
#[derive(Default)]
struct Turns {
    /// The next ticket to hand out and the ticket whose turn it is.
    state: Mutex<(u64, u64)>,
    changed: Condvar,
}

struct Turn<'a>(&'a Turns);

impl Turns {
    fn take(&self) -> Turn<'_> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let ticket = state.0;
        state.0 += 1;
        while state.1 != ticket {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        Turn(self)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.1 += 1;
        self.0.changed.notify_all();
    }
}

/// One serialized writer connection plus a small pool of read-only connections. SQLite in WAL
/// mode allows one writer and concurrent readers; `BEGIN IMMEDIATE` takes the write lock up
/// front so a transaction never fails half-way on lock upgrade.
pub(crate) struct Store {
    readers: Mutex<Vec<Connection>>,
    writer: Mutex<Connection>,
    path: PathBuf,
    commits: AtomicU32,
    gate: ReaderGate,
    /// Present when SQLite locks the shared memory through one handle per process
    /// (`db::runs_one_transaction_at_a_time`); every transaction then holds it.
    serial: Option<Turns>,
}

impl Drop for Store {
    /// Readers are closed first, so the writer is the last connection: when the last
    /// connection closes, SQLite checkpoints and deletes the WAL. A read-only connection cannot
    /// do that, and recent commits would otherwise live only in `library.db-wal`.
    fn drop(&mut self) {
        self.readers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }
}

impl Store {
    pub(crate) fn new(writer: Connection, path: PathBuf) -> Self {
        let serial = db::runs_one_transaction_at_a_time(&path).then(Turns::default);
        Self {
            readers: Mutex::new(Vec::new()),
            writer: Mutex::new(writer),
            path,
            commits: AtomicU32::new(0),
            gate: ReaderGate::default(),
            serial,
        }
    }

    /// Lock order: the writer connection, then this, then the reader gate.
    fn serialize(&self) -> Option<Turn<'_>> {
        self.serial.as_ref().map(Turns::take)
    }

    pub(crate) fn write<T>(
        &self,
        operation: impl FnOnce(&Transaction<'_>) -> Result<T>,
    ) -> Result<T> {
        // A panic inside `operation` drops the transaction, which rolls it back, so the
        // connection behind a poisoned mutex is still consistent.
        let mut connection = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let _serial = self.serialize();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let value = operation(&transaction)?;
        transaction.commit()?;
        let commits = self.commits.fetch_add(1, Ordering::Relaxed) + 1;
        if commits.is_multiple_of(WAL_CHECK_INTERVAL) && self.wal_len() > WAL_LIMIT_BYTES {
            let _closed = self.gate.close();
            // With no reader left the merge always completes; an I/O error leaves the log to
            // the next check.
            let _ = truncate_wal(&connection);
        }
        Ok(value)
    }

    fn wal_len(&self) -> u64 {
        let mut wal = self.path.clone().into_os_string();
        wal.push("-wal");
        std::fs::metadata(wal).map_or(0, |metadata| metadata.len())
    }

    /// Merges the write-ahead log into the database file and truncates it. Current readers
    /// finish first and new ones wait until it is done.
    pub(crate) fn checkpoint(&self) -> Result<()> {
        let connection = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let _serial = self.serialize();
        let _closed = self.gate.close();
        truncate_wal(&connection)
    }

    /// Runs read-only work inside a snapshot transaction, so multi-statement reads are
    /// consistent.
    pub(crate) fn read<T>(&self, operation: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.with_reader(|connection| {
            let snapshot = connection.unchecked_transaction()?;
            let result = operation(&snapshot);
            snapshot.finish()?;
            result
        })
    }

    /// Runs work that SQLite refuses inside a transaction, such as `VACUUM INTO`.
    pub(crate) fn read_without_transaction<T>(
        &self,
        operation: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        self.with_reader(operation)
    }

    fn with_reader<T>(&self, operation: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let _serial = self.serialize();
        let _pass = self.gate.enter();
        let pooled = self
            .readers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop();
        let connection = match pooled {
            Some(connection) => connection,
            None => db::open_reader(&self.path)?,
        };
        let result = operation(&connection);
        let mut idle = self.readers.lock().unwrap_or_else(PoisonError::into_inner);
        if idle.len() < MAX_IDLE_READERS && connection.is_autocommit() {
            idle.push(connection);
        }
        result
    }
}

pub(crate) fn conversion_error(index: usize, error: DomainError) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
}

pub(crate) fn parse_column<T: FromStr<Err = DomainError>>(
    row: &Row<'_>,
    index: usize,
) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    text.parse().map_err(|error| conversion_error(index, error))
}

fn container_column(row: &Row<'_>, index: usize) -> rusqlite::Result<AudioContainer> {
    let text: String = row.get(index)?;
    AudioContainer::from_extension(&text).map_err(|error| conversion_error(index, error))
}

fn unsigned_column(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<u64>> {
    row.get::<_, Option<i64>>(index)?
        .map(|value| {
            u64::try_from(value).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(index, value))
        })
        .transpose()
}

fn sql_index(value: usize) -> Result<i64> {
    i64::try_from(value).map_err(|_| StorageError::CorruptValue("index"))
}

fn to_sql_integer(value: u64, field: &'static str) -> Result<i64> {
    i64::try_from(value).map_err(|_| {
        StorageError::Invalid(DomainError::InvalidField {
            field,
            reason: "out of range",
        })
    })
}

const TRACK_SELECT: &str = "SELECT t.id, t.title, t.track_number, t.disc_number, t.duration_ms, \
     t.content_hash, t.container, t.codec, t.bitrate_kbps, t.sample_rate_hz, t.channels, \
     t.lossless, t.size_bytes, t.added_at_ms, al.id, al.title, al.year, aa.name \
     FROM tracks t \
     LEFT JOIN albums al ON al.id = t.album_id \
     LEFT JOIN artists aa ON aa.id = al.album_artist_id";

fn track_from_row(row: &Row<'_>) -> rusqlite::Result<Track> {
    let album = match row.get::<_, Option<String>>(14)? {
        Some(id) => Some(AlbumRef {
            id: id.parse().map_err(|error| conversion_error(14, error))?,
            title: row.get(15)?,
            year: row.get(16)?,
            artist: row.get(17)?,
        }),
        None => None,
    };
    Ok(Track {
        id: parse_column(row, 0)?,
        title: row.get(1)?,
        artists: Vec::new(),
        album,
        track_number: row.get(2)?,
        disc_number: row.get(3)?,
        duration_ms: unsigned_column(row, 4)?,
        content_hash: parse_column(row, 5)?,
        audio: AudioProperties {
            container: container_column(row, 6)?,
            codec: row.get(7)?,
            bitrate_kbps: row.get(8)?,
            sample_rate_hz: row.get(9)?,
            channels: row.get(10)?,
            lossless: row.get(11)?,
        },
        size_bytes: unsigned_column(row, 12)?.unwrap_or(0),
        added_at_ms: row.get(13)?,
    })
}

/// Merges the write-ahead log into the database file and truncates it to zero bytes.
fn truncate_wal(connection: &Connection) -> Result<()> {
    let busy: i64 =
        connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
    if busy == 0 {
        Ok(())
    } else {
        Err(StorageError::Pragma("wal_checkpoint"))
    }
}

pub(crate) fn insert_track(
    transaction: &Transaction<'_>,
    file: &PooledFile,
    track: &NewTrack,
) -> Result<InsertedTrack> {
    let hash = file.hash.to_hex();
    if let Some((id, container)) = find_track_by_hash(transaction, &file.hash)? {
        // A copy stored under another container stays recorded, so it remains collectable.
        if container == file.container {
            clear_pending(transaction, &file.hash, file.container)?;
        }
        return Ok(InsertedTrack {
            id,
            created: false,
            container,
        });
    }
    clear_pending(transaction, &file.hash, file.container)?;

    let album_id = track
        .album
        .as_ref()
        .map(|album| find_or_create_album(transaction, album))
        .transpose()?;
    let id = TrackId::generate();
    transaction.execute(
        "INSERT INTO tracks (id, title, album_id, track_number, disc_number, duration_ms, \
         content_hash, container, codec, bitrate_kbps, sample_rate_hz, channels, lossless, \
         size_bytes, added_at_ms) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            id.to_string(),
            track.title,
            album_id.map(|album| album.to_string()),
            track.track_number,
            track.disc_number,
            track
                .duration_ms
                .map(|value| to_sql_integer(value, "duration"))
                .transpose()?,
            hash,
            file.container.extension(),
            track.audio.codec,
            track.audio.bitrate_kbps,
            track.audio.sample_rate_hz,
            track.audio.channels,
            track.audio.lossless,
            to_sql_integer(file.size_bytes, "size")?,
            db::now_ms(),
        ],
    )?;
    for (position, name) in track.artists.iter().enumerate() {
        let artist = find_or_create_artist(transaction, name)?;
        transaction.execute(
            "INSERT INTO track_artists (track_id, artist_id, position) VALUES (?1, ?2, ?3)",
            params![id.to_string(), artist.to_string(), sql_index(position)?],
        )?;
    }
    Ok(InsertedTrack {
        id,
        created: true,
        container: file.container,
    })
}

fn find_or_create_artist(transaction: &Transaction<'_>, name: &str) -> Result<ArtistId> {
    let existing: Option<String> = transaction
        .query_row(
            "SELECT id FROM artists WHERE name = ?1 AND mbid IS NULL",
            [name],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return id
            .parse()
            .map_err(|_| StorageError::CorruptValue("artists.id"));
    }
    let id = ArtistId::generate();
    transaction.execute(
        "INSERT INTO artists (id, name) VALUES (?1, ?2)",
        params![id.to_string(), name],
    )?;
    Ok(id)
}

fn find_or_create_album(transaction: &Transaction<'_>, album: &NewAlbum) -> Result<AlbumId> {
    let artist = album
        .artist
        .as_deref()
        .map(|name| find_or_create_artist(transaction, name))
        .transpose()?
        .map(|id| id.to_string());
    let existing: Option<String> = transaction
        .query_row(
            "SELECT id FROM albums WHERE title = ?1 AND album_artist_id IS ?2 AND year IS ?3 \
             AND mbid IS NULL",
            params![album.title, artist, album.year],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return id
            .parse()
            .map_err(|_| StorageError::CorruptValue("albums.id"));
    }
    let id = AlbumId::generate();
    transaction.execute(
        "INSERT INTO albums (id, title, album_artist_id, year) VALUES (?1, ?2, ?3, ?4)",
        params![id.to_string(), album.title, artist, album.year],
    )?;
    Ok(id)
}

pub(crate) fn get_track(connection: &Connection, id: TrackId) -> Result<Option<Track>> {
    let track = connection
        .query_row(
            &format!("{TRACK_SELECT} WHERE t.id = ?1"),
            [id.to_string()],
            track_from_row,
        )
        .optional()?;
    let Some(mut track) = track else {
        return Ok(None);
    };
    let mut statement = connection.prepare_cached(
        "SELECT ar.name FROM track_artists ta JOIN artists ar ON ar.id = ta.artist_id \
         WHERE ta.track_id = ?1 ORDER BY ta.position",
    )?;
    track.artists = statement
        .query_map([id.to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(track))
}

pub(crate) fn list_tracks(connection: &Connection, limit: u32, offset: u32) -> Result<Vec<Track>> {
    let mut statement = connection.prepare_cached(&format!(
        "{TRACK_SELECT} ORDER BY t.added_at_ms, t.id LIMIT ?1 OFFSET ?2"
    ))?;
    let mut tracks: Vec<Track> = statement
        .query_map(params![limit, offset], track_from_row)?
        .collect::<rusqlite::Result<_>>()?;

    let mut statement = connection.prepare_cached(
        "SELECT ta.track_id, ar.name FROM track_artists ta JOIN artists ar ON ar.id = ta.artist_id \
         WHERE ta.track_id IN (SELECT id FROM tracks ORDER BY added_at_ms, id LIMIT ?1 OFFSET ?2) \
         ORDER BY ta.track_id, ta.position",
    )?;
    let mut artists: HashMap<String, Vec<String>> = HashMap::new();
    for row in statement.query_map(params![limit, offset], |row| Ok((row.get(0)?, row.get(1)?)))? {
        let (track_id, name): (String, String) = row?;
        artists.entry(track_id).or_default().push(name);
    }
    for track in &mut tracks {
        track.artists = artists.remove(&track.id.to_string()).unwrap_or_default();
    }
    Ok(tracks)
}

/// Tracks matching `filter` (a condition on `t`, with `?1` as its value) in `order`, a page at
/// a time, with their artists.
fn filtered_tracks(
    connection: &Connection,
    filter: &str,
    value: &str,
    order: &str,
    limit: u32,
    offset: u32,
) -> Result<Vec<Track>> {
    let mut statement = connection.prepare_cached(&format!(
        "{TRACK_SELECT} WHERE {filter} ORDER BY {order} LIMIT ?2 OFFSET ?3"
    ))?;
    let mut tracks: Vec<Track> = statement
        .query_map(params![value, limit, offset], track_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    let mut statement = connection.prepare_cached(
        "SELECT ar.name FROM track_artists ta JOIN artists ar ON ar.id = ta.artist_id \
         WHERE ta.track_id = ?1 ORDER BY ta.position",
    )?;
    for track in &mut tracks {
        track.artists = statement
            .query_map([track.id.to_string()], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
    }
    Ok(tracks)
}

/// The tracks of an album in disc and track order; tracks without a number come last.
pub(crate) fn album_tracks(
    connection: &Connection,
    album: AlbumId,
    limit: u32,
    offset: u32,
) -> Result<Vec<Track>> {
    filtered_tracks(
        connection,
        "t.album_id = ?1",
        &album.to_string(),
        "ifnull(t.disc_number, 1), t.track_number IS NULL, t.track_number, t.added_at_ms, t.id",
        limit,
        offset,
    )
}

/// The tracks an artist is credited on, in the order they were added.
pub(crate) fn artist_tracks(
    connection: &Connection,
    artist: ArtistId,
    limit: u32,
    offset: u32,
) -> Result<Vec<Track>> {
    filtered_tracks(
        connection,
        "t.id IN (SELECT track_id FROM track_artists WHERE artist_id = ?1)",
        &artist.to_string(),
        "t.added_at_ms, t.id",
        limit,
        offset,
    )
}

/// Albums with at least one track, in the order their first track was added.
pub(crate) fn list_albums(
    connection: &Connection,
    limit: u32,
    offset: u32,
) -> Result<Vec<AlbumSummary>> {
    let mut statement = connection.prepare_cached(
        "SELECT al.id, al.title, aa.name, al.year, count(t.id) FROM albums al \
         JOIN tracks t ON t.album_id = al.id \
         LEFT JOIN artists aa ON aa.id = al.album_artist_id \
         GROUP BY al.id ORDER BY min(t.added_at_ms), al.id LIMIT ?1 OFFSET ?2",
    )?;
    let albums = statement
        .query_map(params![limit, offset], |row| {
            Ok(AlbumSummary {
                id: parse_column(row, 0)?,
                title: row.get(1)?,
                artist: row.get(2)?,
                year: row.get(3)?,
                track_count: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(albums)
}

/// Artists credited on at least one track, in the order their first track was added.
pub(crate) fn list_artists(
    connection: &Connection,
    limit: u32,
    offset: u32,
) -> Result<Vec<ArtistSummary>> {
    let mut statement = connection.prepare_cached(
        "SELECT ar.id, ar.name, count(t.id) FROM artists ar \
         JOIN track_artists ta ON ta.artist_id = ar.id \
         JOIN tracks t ON t.id = ta.track_id \
         GROUP BY ar.id ORDER BY min(t.added_at_ms), ar.id LIMIT ?1 OFFSET ?2",
    )?;
    let artists = statement
        .query_map(params![limit, offset], |row| {
            Ok(ArtistSummary {
                id: parse_column(row, 0)?,
                name: row.get(1)?,
                track_count: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(artists)
}

pub(crate) struct TrackFile {
    pub(crate) id: TrackId,
    pub(crate) hash: ContentHash,
    pub(crate) container: AudioContainer,
    pub(crate) size_bytes: u64,
}

pub(crate) fn track_files(connection: &Connection) -> Result<Vec<TrackFile>> {
    let mut statement =
        connection.prepare("SELECT id, content_hash, container, size_bytes FROM tracks")?;
    let rows = statement
        .query_map([], |row| {
            Ok(TrackFile {
                id: parse_column(row, 0)?,
                hash: parse_column(row, 1)?,
                container: container_column(row, 2)?,
                size_bytes: unsigned_column(row, 3)?.unwrap_or(0),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub(crate) fn find_track_by_hash(
    connection: &Connection,
    hash: &ContentHash,
) -> Result<Option<(TrackId, AudioContainer)>> {
    Ok(connection
        .query_row(
            "SELECT id, container FROM tracks WHERE content_hash = ?1",
            [hash.to_hex()],
            |row| Ok((parse_column(row, 0)?, container_column(row, 1)?)),
        )
        .optional()?)
}

pub(crate) fn record_pending(
    transaction: &Transaction<'_>,
    hash: &ContentHash,
    container: AudioContainer,
) -> Result<()> {
    transaction.execute(
        "INSERT OR IGNORE INTO pending_files (content_hash, container, recorded_at_ms) \
         VALUES (?1, ?2, ?3)",
        params![hash.to_hex(), container.extension(), db::now_ms()],
    )?;
    Ok(())
}

pub(crate) fn clear_pending(
    transaction: &Transaction<'_>,
    hash: &ContentHash,
    container: AudioContainer,
) -> Result<()> {
    transaction.execute(
        "DELETE FROM pending_files WHERE content_hash = ?1 AND container = ?2",
        params![hash.to_hex(), container.extension()],
    )?;
    Ok(())
}

pub(crate) fn find_track_file(
    connection: &Connection,
    id: TrackId,
) -> Result<Option<(ContentHash, AudioContainer)>> {
    Ok(connection
        .query_row(
            "SELECT content_hash, container FROM tracks WHERE id = ?1",
            [id.to_string()],
            |row| Ok((parse_column(row, 0)?, container_column(row, 1)?)),
        )
        .optional()?)
}

pub(crate) fn pending_files(connection: &Connection) -> Result<Vec<(ContentHash, AudioContainer)>> {
    let mut statement = connection
        .prepare("SELECT content_hash, container FROM pending_files ORDER BY recorded_at_ms")?;
    let rows = statement
        .query_map([], |row| {
            Ok((parse_column(row, 0)?, container_column(row, 1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeletedFile {
    /// Recorded as pending; the caller removes it.
    Unused,
    /// Another row still references the file, which only a damaged unique index allows.
    InUse,
}

/// The album `update` means for `track`: stated fields as they are. For the same title the
/// year stays unless stated, and an album artist that only stood in for the track's artist
/// follows the artist. An album artist of its own, such as the one of a compilation, stays
/// together with its year when `update` names none: one file cannot tell the year of such an
/// album.
fn resolve_album(track: &Track, update: &TagUpdate, album: &AlbumUpdate) -> NewAlbum {
    let current = track
        .album
        .as_ref()
        .filter(|current| current.title == album.title);
    if album.artist.is_none()
        && let Some(current) = current
        && current.artist.as_ref() != track.artists.first()
    {
        return NewAlbum {
            title: album.title.clone(),
            artist: current.artist.clone(),
            year: current.year,
        };
    }
    let artist = album.artist.clone().or_else(|| {
        let artists = if update.artists.is_empty() {
            &track.artists
        } else {
            &update.artists
        };
        artists.first().cloned()
    });
    NewAlbum {
        title: album.title.clone(),
        artist,
        year: album
            .year
            .unwrap_or_else(|| current.and_then(|current| current.year)),
    }
}

/// Writes the fields `update` states over those of the track; returns whether any changed.
/// Albums and artists left without tracks stay, as after a deletion.
pub(crate) fn update_tags(
    transaction: &Transaction<'_>,
    id: TrackId,
    update: &TagUpdate,
) -> Result<bool> {
    let track = get_track(transaction, id)?.ok_or(StorageError::NotFound("track"))?;
    let old_album = track.album.as_ref().map(|album| album.id.to_string());
    let album = match &update.album {
        Some(album) => {
            let album = resolve_album(&track, update, album);
            Some(find_or_create_album(transaction, &album)?.to_string())
        }
        None => old_album.clone(),
    };
    let title = update.title.clone().unwrap_or_else(|| track.title.clone());
    let track_number = update.track_number.or(track.track_number);
    let disc_number = update.disc_number.or(track.disc_number);
    let artists_changed = !update.artists.is_empty() && update.artists != track.artists;
    if title == track.title
        && album == old_album
        && track_number == track.track_number
        && disc_number == track.disc_number
        && !artists_changed
    {
        return Ok(false);
    }
    let key = id.to_string();
    transaction.execute(
        "UPDATE tracks SET title = ?2, album_id = ?3, track_number = ?4, disc_number = ?5 \
         WHERE id = ?1",
        params![key, title, album, track_number, disc_number],
    )?;
    if artists_changed {
        transaction.execute("DELETE FROM track_artists WHERE track_id = ?1", [&key])?;
        for (position, name) in update.artists.iter().enumerate() {
            let artist = find_or_create_artist(transaction, name)?;
            transaction.execute(
                "INSERT INTO track_artists (track_id, artist_id, position) VALUES (?1, ?2, ?3)",
                params![key, artist.to_string(), sql_index(position)?],
            )?;
        }
    }
    Ok(true)
}

/// Deletes the database row and records its file as pending. The caller removes the file
/// afterwards: a crash in between leaves a pending file for garbage collection, never a row
/// without a file.
pub(crate) fn delete_track(
    transaction: &Transaction<'_>,
    id: TrackId,
) -> Result<Option<DeletedFile>> {
    let file: Option<(ContentHash, AudioContainer)> = transaction
        .query_row(
            "SELECT content_hash, container FROM tracks WHERE id = ?1",
            [id.to_string()],
            |row| Ok((parse_column(row, 0)?, container_column(row, 1)?)),
        )
        .optional()?;
    let Some(file) = file else {
        return Ok(None);
    };
    let mut statement = transaction
        .prepare("SELECT DISTINCT playlist_id FROM playlist_items WHERE track_id = ?1")?;
    let playlists: Vec<String> = statement
        .query_map([id.to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    transaction.execute("DELETE FROM tracks WHERE id = ?1", [id.to_string()])?;
    // `quick_check` does not compare index entries with table rows, so a damaged unique index
    // can let a second row reference the same file unnoticed; the table itself is scanned.
    let file_in_use: bool = transaction.query_row(
        "SELECT EXISTS (SELECT 1 FROM tracks NOT INDEXED \
         WHERE content_hash = ?1 AND container = ?2)",
        params![file.0.to_hex(), file.1.extension()],
        |row| row.get(0),
    )?;
    if !file_in_use {
        record_pending(transaction, &file.0, file.1)?;
    }
    let now = db::now_ms();
    for playlist in playlists {
        let order = ordered_item_ids(transaction, &playlist)?;
        write_positions(transaction, &order)?;
        touch_playlist(transaction, &playlist, now)?;
    }
    Ok(Some(if file_in_use {
        DeletedFile::InUse
    } else {
        DeletedFile::Unused
    }))
}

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

pub(crate) fn create_playlist(transaction: &Transaction<'_>, name: &str) -> Result<Playlist> {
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

pub(crate) fn rename_playlist(
    transaction: &Transaction<'_>,
    id: PlaylistId,
    name: &str,
) -> Result<()> {
    let changed = transaction.execute(
        "UPDATE playlists SET name = ?2, updated_at_ms = ?3 WHERE id = ?1",
        params![id.to_string(), name, db::now_ms()],
    )?;
    if changed == 0 {
        return Err(StorageError::NotFound("playlist"));
    }
    Ok(())
}

pub(crate) fn delete_playlist(transaction: &Transaction<'_>, id: PlaylistId) -> Result<()> {
    let changed = transaction.execute("DELETE FROM playlists WHERE id = ?1", [id.to_string()])?;
    if changed == 0 {
        return Err(StorageError::NotFound("playlist"));
    }
    Ok(())
}

pub(crate) fn get_playlist(connection: &Connection, id: PlaylistId) -> Result<Option<Playlist>> {
    Ok(connection
        .query_row(
            &format!("{PLAYLIST_SELECT} WHERE p.id = ?1"),
            [id.to_string()],
            playlist_from_row,
        )
        .optional()?)
}

pub(crate) fn list_playlists(connection: &Connection) -> Result<Vec<Playlist>> {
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

pub(crate) fn playlist_items(connection: &Connection, id: PlaylistId) -> Result<Vec<PlaylistItem>> {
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

pub(crate) fn add_to_playlist(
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

pub(crate) fn remove_from_playlist(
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

pub(crate) fn move_in_playlist(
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

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64};
    use std::thread;
    use std::time::Duration;

    use super::*;

    /// A store over a database with one scratch table, so writes grow the log quickly.
    fn store(dir: &Path) -> Arc<Store> {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join("library.db");
        let writer = db::create_writer(&path).unwrap();
        writer
            .execute_batch("CREATE TABLE scratch (data BLOB NOT NULL);")
            .unwrap();
        Arc::new(Store::new(writer, path))
    }

    fn insert(store: &Store, bytes: usize) {
        store
            .write(|transaction| {
                transaction.execute(
                    "INSERT INTO scratch (data) VALUES (zeroblob(?1))",
                    [i64::try_from(bytes).unwrap()],
                )?;
                Ok(())
            })
            .unwrap();
    }

    fn count(store: &Store) -> i64 {
        store
            .read(|connection| {
                Ok(connection.query_row("SELECT count(*) FROM scratch", [], |row| row.get(0))?)
            })
            .unwrap()
    }

    /// A read that keeps its snapshot for a few milliseconds, like a page of the library.
    fn slow_read(store: &Store) {
        store
            .read(|connection| {
                connection.query_row("SELECT count(*) FROM scratch", [], |row| {
                    row.get::<_, i64>(0)
                })?;
                thread::sleep(Duration::from_millis(3));
                Ok(())
            })
            .unwrap();
    }

    /// Writers and readers that overlap the whole time, as during an import with the library
    /// on screen.
    fn overlap(
        store: &Arc<Store>,
        writes: usize,
        bytes: usize,
        read: fn(&Store),
        mut sample: impl FnMut(),
    ) {
        let done = Arc::new(AtomicBool::new(false));
        let readers: Vec<_> = (0..4)
            .map(|_| {
                let (store, done) = (Arc::clone(store), Arc::clone(&done));
                thread::spawn(move || {
                    while !done.load(Ordering::SeqCst) {
                        read(&store);
                    }
                })
            })
            .collect();
        let writers: Vec<_> = (0..2)
            .map(|_| {
                let store = Arc::clone(store);
                thread::spawn(move || {
                    for _ in 0..writes {
                        insert(&store, bytes);
                    }
                })
            })
            .collect();
        while !writers.iter().all(|writer| writer.is_finished()) {
            sample();
            thread::sleep(Duration::from_millis(5));
        }
        for writer in writers {
            writer.join().unwrap();
        }
        done.store(true, Ordering::SeqCst);
        for reader in readers {
            reader.join().unwrap();
        }
    }

    fn assert_log_truncated_after_overlap(dir: &Path, writes: usize) {
        let store = store(dir);
        overlap(
            &store,
            writes,
            4096,
            |store| {
                count(store);
            },
            || {},
        );
        assert_eq!(count(&store), 2 * i64::try_from(writes).unwrap());
        store.checkpoint().unwrap();
        assert_eq!(store.wal_len(), 0);
    }

    #[test]
    fn overlapping_transactions_leave_no_lock_that_blocks_a_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        assert_log_truncated_after_overlap(dir.path(), 150);
    }

    #[cfg(windows)]
    #[test]
    fn a_library_path_beyond_max_path_runs_one_transaction_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let mut deep = dir.path().to_path_buf();
        while deep.as_os_str().len() < 300 {
            deep.push("a-rather-long-directory-name");
        }
        assert!(db::runs_one_transaction_at_a_time(&deep.join("library.db")));
        assert_log_truncated_after_overlap(&deep, 150);
    }

    #[cfg(windows)]
    #[test]
    fn one_transaction_at_a_time_still_lets_a_write_through_steady_reads() {
        let dir = tempfile::tempdir().unwrap();
        let mut deep = dir.path().to_path_buf();
        while deep.as_os_str().len() < 300 {
            deep.push("a-rather-long-directory-name");
        }
        let store = store(&deep);
        assert!(store.serial.is_some());
        let done = Arc::new(AtomicBool::new(false));
        let readers: Vec<_> = (0..8)
            .map(|_| {
                let (store, done) = (Arc::clone(&store), Arc::clone(&done));
                thread::spawn(move || {
                    while !done.load(Ordering::SeqCst) {
                        slow_read(&store);
                    }
                })
            })
            .collect();
        thread::sleep(Duration::from_millis(50));
        let mut slowest = Duration::ZERO;
        for _ in 0..20 {
            let started = std::time::Instant::now();
            insert(&store, 16);
            slowest = slowest.max(started.elapsed());
        }
        done.store(true, Ordering::SeqCst);
        for reader in readers {
            reader.join().unwrap();
        }
        // Eight reads of a few milliseconds queued ahead of a write take well under this.
        assert!(
            slowest < Duration::from_millis(500),
            "a write waited {slowest:?}"
        );
    }

    #[test]
    fn steady_overlapping_reads_do_not_let_the_log_grow_without_bound() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(dir.path());
        let largest = Arc::new(AtomicU64::new(0));
        // 1200 commits of 64 KiB put about 80 MiB through the log.
        overlap(&store, 600, 64 << 10, slow_read, || {
            largest.fetch_max(store.wal_len(), Ordering::SeqCst);
        });
        let largest = largest.load(Ordering::SeqCst);
        assert!(
            largest < WAL_LIMIT_BYTES + (16 << 20),
            "the log reached {} MiB",
            largest >> 20
        );
    }
}
