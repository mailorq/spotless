# Playlists

Date: 2026-12-22 (measured with SQLite 3.54.1 as bundled by rusqlite 0.43.0, release build, Windows 11)

## Context

A playlist is an ordered list of entries. An entry points to a track, and one track may have several entries in the same playlist. The window shows a playlist in pages, so what it knows can be older than the database: an import adds tracks, and two changes sent one after another may finish in either order.

## Decision

- Entries are named by their own ids, never by position. A move names the entry the block lands in front of, or none for the end. When one of the named entries is gone the whole change is refused, and the window reloads the list.
- Entries moved together keep the order they have in the playlist. When the target is one of them, they gather at its place.
- Adding states what to do with tracks the playlist already holds: refuse and count them, skip them, or add them again. The check and the insert are one write transaction. The window first asks for a refusal, shows the count, and repeats the call with the user's choice.
- Creating a playlist with tracks, adding and removing are all or nothing. A playlist holds at most 100,000 entries, like the queue.
- Playing starts from the library and not from the rows the window has loaded: the window names the list and the row, Rust reads the ids of the whole list. The row is found by its track nearest to the position it had. A list longer than the queue is cut to a part that starts at that row, or earlier when fewer tracks follow. A list that takes long to read does not replace what the user chose to play after it. Every play builds the queue and its shuffled order anew; without a chosen row, shuffle starts at a random track. The button on an album pauses only when the queue was started from that album, else it starts the album.
- The import of a folder makes a playlist only when asked to. It holds every file that is in the library after the import, also those that were there before, each track once. The order is that of the paths, compared name by name without regard to case and with numbers compared as numbers, so `2` comes before `10`; an extension only decides between equal names, and tags do not take part. An import that was stopped makes no playlist, because it would hold an arbitrary part of the folder.
- Playlist names are not unique. Importing a folder again with the option on creates a second playlist and leaves the first as the user arranged it.

## Measurements

With 100,000 entries in one playlist: adding all of them 331 ms, moving the last entry to the top 210 ms, removing the first 196 ms, moving an entry by two places 41 ms, reading a page of 500 tracks 16 to 22 ms, reading all ids 22 ms. Rewriting the positions inside the transaction ([database engine](storage-engine.md)) is therefore kept instead of fractional positions.
