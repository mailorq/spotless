# Adding a track source

A track source brings audio into the library from somewhere other than a folder the user chose. The application ships none; this page describes what one has to do.

## Interface

Implement `spotless_core::TrackSource` in a crate of its own:

- `list(reference, cancel)` returns the items the reference names, without fetching audio. The reference is whatever the user typed.
- `fetch(item, dir, max_bytes, cancel)` writes the audio of one item as new files inside `dir`, at most `max_bytes` in total. Name a file after the track: the name stands in for the title when the file has no title tag.

The caller then runs `spotless_import::scan` on `dir` and `spotless_import::import` on the candidates. The scan recognizes files by their first bytes, and the ingest pipeline checks each one before it enters the library. `crates/import/tests/source.rs` shows the handover.

## What is still missing for a working source

The application has no command or screen for sources. A source needs a command in `src-tauri` that lists, fetches into a temporary directory and imports, and an interface for it. `crates/jobs` runs such work in the background and survives a restart; `crates/net` makes checked requests.

## Rules

- Requests go through `crates/net`: https only, hosts listed by the source, public addresses, redirects checked, rate limits and `Retry-After` honoured. A source that runs an external program gives it only links that passed `check_url` and runs it through `crates/sidecar`.
- No circumvention of digital rights management, access control or bot checks. Report such content as `SourceError::Refused`.
- No account data or cookies of the user, and nothing about the user in requests.
- Write only inside `dir`, honour `max_bytes` and `cancel`, and run nothing that was downloaded.
- Check the terms of the service and the licence of the content before publishing a source; neither the application nor its authors do it for you.
