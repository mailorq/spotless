# 0022 Search

Date: 2026-12-22 (measured in a release build on Windows 11)

## Context

The user types a few letters and expects tracks, albums, artists and playlists while typing, in any script. SQLite compares only ASCII letters without regard to case, so `LIKE` does not find "Кино" for "кино".

## Decision

- The search runs in Rust over folded names. Folding decomposes the text (NFKD), drops accents, the vowel points of Hebrew and Arabic, apostrophes and the quotation marks of European scripts, and invisible characters (`Default_Ignorable_Code_Point` of Unicode), lowers the case, makes the dashes from U+2010 to U+2015 and the minus sign a hyphen and every run of spaces one space. Letters that Unicode does not decompose but people type plainly are replaced by a short table: `ø` by `o`, `æ` by `ae`, `ß` by `ss` and a few more. Marks that make another letter stay: the vowel signs of Indic scripts, the vowels and tones of Thai, the voicing marks of Japanese, the breve of the Cyrillic "й". So "bjork" finds "Björk", "елка" finds "Ёлка" and "dont" finds "Don’t".
- A query is a list of words. Every word has to occur, in any order and also inside a longer word. For a track the words may be spread over its title, its artists and its album, for an album over its title and its album artist. Other punctuation is compared as it is.
- Better matches come first: names that start with the query, then names with a word that starts with it, then names that hold every word, then those where a word is only in the artist, the album or the album artist. Tracks that match equally well keep the order they were added, cards are ordered by name.
- Tracks found by a query are a list like an album or a playlist. The window reads it in pages, and playing it takes the whole list, not only the rows the window has loaded.
- The folded names stay in memory and are read again on the first search after a commit. The tables hold nothing that has to be kept in step with the names, so the search needs no migration.
- A query has at most 200 characters. One without a word, such as spaces only, finds nothing.

FTS5 finds words by their beginning, and its trigram tokenizer needs at least three characters (sqlite.org/fts5.html), while a search here starts at one. It would also need a second copy of the names in the database that every import and every change of tags keeps up to date.

## Dependency

`unicode-normalization` 0.1.26 (crates.io, `github.com/unicode-rs/unicode-normalization`), `(MIT OR Apache-2.0) AND Unicode-3.0`, both compatible with GPL-3.0. It gives the decomposition and the combining classes, which the standard library does not have.

## Measurements

With 100,000 tracks, 10,000 albums and 8,000 artists: reading and folding all names about 210 ms, after that a search 8 to 20 ms, and a page of 500 tracks up to 37 ms, most of it for reading the tracks of the page.
