# Local library and track sources

Date verified: 2026-12-03 (the code of this repository)

## Context

The application manages music that is already on the user's disk. It ships no downloader, no parser of streaming services and no reader of their track lists, and it needs no network to work. The one download it offers, ffmpeg, can be replaced by an archive picked from disk ([FFmpeg on request](ffmpeg-on-request.md)). What the user may keep and play is the user's responsibility.

## Decision

- Music enters the library through the folder import ([local import](local-import.md)): the user chooses a folder, every file passes the ingest pipeline ([ingest pipeline](ingest-pipeline.md)) and the user's own files are only read.
- Metadata comes from the tags of the file. Nothing is looked up on the network. A missing title is replaced by the file name without its extension, a missing artist is shown as unknown, and a file without an album, track number or disc number shows none. The album and artist lists leave out tracks that have none; those are found in the list of all tracks.
- A track source is the only extension point for bringing audio from elsewhere: the `TrackSource` trait in `crates/core`. A source lists what a reference names and writes files into a directory given by the caller. The caller scans that directory with the folder scan and imports what it finds, so the result of a source goes through the same checks as a folder of the user. The rules for writing one are in `docs/extending.md`.
- The repository holds no implementation of the trait, and the application has no screen or command for one.
- `crates/net` ([network layer](network-layer.md)) and `crates/jobs` ([job queue](job-queue.md)) are libraries a source can build on: checked https requests with limits per host, and a persistent job queue. The application uses `crates/net` only to download ffmpeg ([FFmpeg on request](ffmpeg-on-request.md)) and does not use `crates/jobs`.
