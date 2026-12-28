# Documentation

## Using Spotless

- [User guide](user-guide.md)

## Working on Spotless

- [Development](development.md): build, checks, releases and the layout of the repository
- [Adding a track source](extending.md)
- [Contributing](../CONTRIBUTING.md)

## Design notes

How each part works and why, with sources.

**Library and storage**

- [Library location and first start](decisions/library-location.md)
- [Database engine and schema](decisions/storage-engine.md)
- [Content-addressed file pool](decisions/file-pool.md)
- [Library lock and single instance](decisions/library-lock-and-single-instance.md)
- [Playlists](decisions/playlists.md)
- [Search](decisions/search.md)
- [Listening state across starts](decisions/listening-state.md)
- [Updates from releases](decisions/updates.md)

**Import and checks**

- [Local library and track sources](decisions/local-library-and-track-sources.md)
- [Local import](decisions/local-import.md)
- [Ingest pipeline](decisions/ingest-pipeline.md)
- [Running ffmpeg and ffprobe](decisions/sidecar-processes.md)
- [FFmpeg fetched on request](decisions/ffmpeg-on-request.md)
- [FFmpeg build and licensing](decisions/ffmpeg-build.md)
- [Covers](decisions/covers.md)

**Playback**

- [Audio playback stack](decisions/audio-stack.md)
- [Decoder support in symphonia](decisions/codec-support.md)
- [OS media controls](decisions/media-controls.md)

**Interface**

- [Look and layout](decisions/interface-look.md)
- [Typefaces and the mark](decisions/typefaces-and-mark.md)
- [State, translations and the IPC layer](decisions/frontend-state-and-i18n.md)
- [List virtualization](decisions/list-virtualization.md)
- [Frontend toolchain versions](decisions/frontend-toolchain.md)

**Installation, logging and libraries for extensions**

- [Windows installer](decisions/windows-installer.md)
- [Log](decisions/log.md)
- [Network layer](decisions/network-layer.md)
- [Job queue](decisions/job-queue.md)
