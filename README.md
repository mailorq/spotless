# Spotless

Lightweight open-source desktop audio player and importer for a local, offline-first music library.

Status: early development. Stage 1 (project foundation) only; there is no playable build yet.

## Principles

- Offline-first: playback, search and library management work without a network. The network is used only for import, metadata lookup and updates.
- No telemetry, no accounts, no server component.
- Local library: a SQLite database plus a content-addressed file pool. Playlists are references to tracks, so a track added to many playlists is stored once.
- Imports never bypass DRM. See [DISCLAIMER.md](DISCLAIMER.md).

## Stack

Tauri v2, Rust workspace, React and TypeScript frontend. `ffmpeg`, `ffprobe` and `yt-dlp` are used as independent sidecar binaries.

## Layout

| Path | Purpose |
|---|---|
| `crates/core` | Domain types and trait boundaries, no I/O |
| `crates/audio` | Playback engine, queue, decoding |
| `crates/ingest` | Download, quarantine, validation, normalization |
| `crates/metadata` | Source resolving, track matching, tags, cover art |
| `crates/storage` | SQLite database and file pool |
| `src-tauri` | Tauri adapter: commands, events, window |
| `src` | React frontend |
| `docs/decisions` | Decision records with sources |

## Development

Requirements: Rust 1.90 or newer, Node.js 24 LTS, the Tauri v2 platform prerequisites (https://v2.tauri.app/start/prerequisites/).

```bash
npm ci
npm run tauri dev
```

Checks run in CI on every branch:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
npm run typecheck
npm run lint
npm test
```

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
