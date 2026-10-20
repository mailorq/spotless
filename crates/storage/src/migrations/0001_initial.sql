-- SPDX-License-Identifier: GPL-3.0-or-later
-- Identifiers are UUIDv7 strings. Times are Unix milliseconds.

CREATE TABLE artists (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL CHECK (length(name) > 0),
    mbid TEXT UNIQUE
) STRICT;

CREATE UNIQUE INDEX artists_name_without_mbid ON artists (name) WHERE mbid IS NULL;

CREATE TABLE albums (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL CHECK (length(title) > 0),
    album_artist_id TEXT REFERENCES artists (id) ON DELETE RESTRICT,
    year INTEGER CHECK (year BETWEEN 0 AND 9999),
    mbid TEXT UNIQUE
) STRICT;

CREATE UNIQUE INDEX albums_identity_without_mbid
    ON albums (title, ifnull(album_artist_id, ''), ifnull(year, -1))
    WHERE mbid IS NULL;

CREATE TABLE tracks (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL CHECK (length(title) > 0),
    album_id TEXT REFERENCES albums (id) ON DELETE RESTRICT,
    track_number INTEGER CHECK (track_number > 0),
    disc_number INTEGER CHECK (disc_number > 0),
    duration_ms INTEGER CHECK (duration_ms >= 0),
    content_hash TEXT NOT NULL UNIQUE
        CHECK (length(content_hash) = 64 AND content_hash NOT GLOB '*[^0-9a-f]*'),
    container TEXT NOT NULL CHECK (container IN ('mp3', 'flac', 'ogg', 'opus', 'm4a', 'wav')),
    codec TEXT NOT NULL,
    bitrate_kbps INTEGER CHECK (bitrate_kbps >= 0),
    sample_rate_hz INTEGER CHECK (sample_rate_hz >= 0),
    channels INTEGER CHECK (channels BETWEEN 0 AND 255),
    lossless INTEGER NOT NULL CHECK (lossless IN (0, 1)),
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    added_at_ms INTEGER NOT NULL
) STRICT;

CREATE INDEX tracks_album ON tracks (album_id);
CREATE INDEX tracks_added ON tracks (added_at_ms, id);

CREATE TABLE track_artists (
    track_id TEXT NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
    artist_id TEXT NOT NULL REFERENCES artists (id) ON DELETE RESTRICT,
    position INTEGER NOT NULL CHECK (position >= 0),
    PRIMARY KEY (track_id, position)
) STRICT, WITHOUT ROWID;

CREATE INDEX track_artists_artist ON track_artists (artist_id);

CREATE TABLE track_identities (
    track_id TEXT NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (length(kind) > 0),
    value TEXT NOT NULL CHECK (length(value) > 0),
    PRIMARY KEY (kind, value)
) STRICT, WITHOUT ROWID;

CREATE INDEX track_identities_track ON track_identities (track_id);

CREATE TABLE playlists (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
) STRICT;

-- Positions are kept contiguous (0..n-1) by the application inside each write transaction.
-- No UNIQUE constraint on (playlist_id, position): SQLite checks it per row, which would
-- fail in the middle of a reordering update. AUTOINCREMENT keeps item ids from being reused,
-- so a stale id held by a client can never address a different entry.
CREATE TABLE playlist_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id TEXT NOT NULL REFERENCES playlists (id) ON DELETE CASCADE,
    track_id TEXT NOT NULL REFERENCES tracks (id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    added_at_ms INTEGER NOT NULL
) STRICT;

CREATE INDEX playlist_items_order ON playlist_items (playlist_id, position);
CREATE INDEX playlist_items_track ON playlist_items (track_id);

-- Pool files whose fate is undecided: written by an import that has not committed its track
-- yet, or left behind by a deletion that could not remove the file. Garbage collection only
-- ever deletes files listed here, so files it did not create are never removed.
CREATE TABLE pending_files (
    content_hash TEXT NOT NULL
        CHECK (length(content_hash) = 64 AND content_hash NOT GLOB '*[^0-9a-f]*'),
    container TEXT NOT NULL CHECK (container IN ('mp3', 'flac', 'ogg', 'opus', 'm4a', 'wav')),
    recorded_at_ms INTEGER NOT NULL,
    PRIMARY KEY (content_hash, container)
) STRICT, WITHOUT ROWID;
