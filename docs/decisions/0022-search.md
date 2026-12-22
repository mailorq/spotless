# 0022 Search

Date: 2026-12-22 (unicode-normalization 0.1.26 from crates.io; measured in a release build on Windows 11)

## Context

The user types a few letters and expects tracks, albums, artists and playlists while typing, in any script. SQLite compares only ASCII letters without regard to case, so `LIKE` does not find "Кино" for "кино".

## Decision

- The search runs in Rust over folded names. Folding decomposes the text (NFKD), drops accents, quotation marks and invisible characters, lowers the case, makes every dash a hyphen and every run of spaces one space. Letters that Unicode does not decompose but people type plainly are replaced by a short table: `ø` by `o`, `æ` by `ae`, `ß` by `ss` and a few more. So "bjork" finds "Björk", "елка" finds "Ёлка" and "dont" finds "Don’t".
- A query is a list of words. Every word has to occur, in any order and also inside a longer word. For a track the words may be spread over its title, its artists and its album, for an album over its title and its album artist. Other punctuation is compared as it is.
- Better matches come first: names that start with the query, then names with a word that starts with it, then names that hold every word, then those where a word is only in the artist, the album or the album artist. Tracks that match equally well keep the order they were added, cards are ordered by name.
- Tracks found by a query are a list like an album or a playlist. The window reads it in pages, and playing it takes the whole list, not only the rows the window has loaded.
- The folded names stay in memory and are read again on the first search after a commit. The tables hold nothing that has to be kept in step with the names, so the search needs no migration.
- A query has at most 200 characters. One without a word, such as spaces only, finds nothing.

FTS5 finds words by their beginning, and its trigram tokenizer needs at least three characters (sqlite.org/fts5.html), while a search here starts at one. It would also need a second copy of the names in the database that every import and every change of tags keeps up to date.

## Measurements

With 100,000 tracks, 10,000 albums and 8,000 artists: reading and folding all names about 210 ms, after that a search 8 to 20 ms, and a page of 500 tracks up to 37 ms, most of it for reading the tracks of the page.
