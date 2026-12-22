-- SPDX-License-Identifier: GPL-3.0-or-later
-- The hash of the picture a cover was made from; its files are in `covers/`.
ALTER TABLE tracks ADD COLUMN cover_hash TEXT
    CHECK (length(cover_hash) = 64 AND cover_hash NOT GLOB '*[^0-9a-f]*');
ALTER TABLE playlists ADD COLUMN cover_hash TEXT
    CHECK (length(cover_hash) = 64 AND cover_hash NOT GLOB '*[^0-9a-f]*');

-- Gives the first track of an album that has a cover without sorting the album.
CREATE INDEX tracks_album_cover ON tracks (
    album_id, ifnull(disc_number, 1), track_number IS NULL, track_number, added_at_ms, id
) WHERE cover_hash IS NOT NULL;

-- Tells whether any track still has a cover.
CREATE INDEX tracks_cover ON tracks (cover_hash) WHERE cover_hash IS NOT NULL;
