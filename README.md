# Spotless

Lightweight open-source desktop audio player and importer for a local, offline-first music library.

Status: early development. Implemented: the workspace and CI, the library storage layer (database, file pool, playlists), the audio engine (decoding of FLAC, MP3, AAC, ALAC and Vorbis, queue, shuffle and repeat, seek, volume, output device handling), a player interface (track list, queue, transport controls, light and dark themes, Russian and English), and the checking pipeline for incoming files (container detection, ffprobe rules, remux into a clean container, decode check). The pipeline is not connected to the interface yet, and no build of ffmpeg ships with the application, so the library is filled only through the storage API. Everything else under "Design goals" is not implemented yet.

## Design goals (mostly not implemented yet)

- Offline-first: playback, search and library management work without a network. The network is meant to be used only for import, metadata lookup and updates.
- No telemetry, no accounts, no server component. This describes the application's own code; the operating system's web component (WebView2 on Windows, WebKit elsewhere) is outside the project's control.
- Local library: a SQLite database plus a content-addressed file pool (implemented). Playlists are references to tracks, so a track added to many playlists is stored once. A library must be kept on a local disk: network shares and cloud-synchronized folders are not supported.
- Spotify and Apple Music links are meant to be used only to read track lists. The project's own code does not download or record audio from them and does not decrypt DRM-protected content. See [DISCLAIMER.md](DISCLAIMER.md).

## Stack

Tauri v2, Rust workspace, React and TypeScript frontend. `ffmpeg` and `ffprobe` run as independent sidecar binaries that are checked against pinned hashes before they start; `yt-dlp` is planned the same way.

## Layout

| Path | Purpose |
|---|---|
| `crates/core` | Domain types and validation, no I/O |
| `crates/audio` | Playback engine, queue, decoding, resampling, output device |
| `crates/ingest` | Quarantine, container detection, ffprobe rules, remux or conversion, result checks |
| `crates/metadata` | Source resolving, track matching, tags, cover art (empty) |
| `crates/sidecar` | Lookup, hash check and constrained execution of ffmpeg and ffprobe |
| `crates/storage` | SQLite library database, content-addressed file pool, playlists, library lock |
| `src-tauri` | Tauri adapter: commands, events, window, navigation guard, media keys (Windows) |
| `src` | React frontend: track list, queue, player bar, themes, translations |
| `docs/decisions` | Decision records with sources |

## Development

Requirements: the Rust toolchain pinned in `rust-toolchain.toml` (the minimum supported version is 1.90, but only the pinned version is tested), Node.js 24 LTS (`^24.15.0`), `cargo-deny` (`cargo install --locked cargo-deny`), and the Tauri v2 platform prerequisites (https://v2.tauri.app/start/prerequisites/).

```bash
npm ci
npm run tauri dev
```

Production binary (use the Tauri CLI; a plain `cargo build --release` produces a development-mode binary that expects the dev server):

```bash
npm run tauri build -- --no-bundle -- --locked
```

Installers carry a notice with the license texts of the bundled Rust crates and npm packages, written by `scripts/third-party-licenses.mjs` for the target being built. `npm run package` writes it and builds the installers with `src-tauri/tauri.release.conf.json`, which adds the file to the bundle; the base configuration does not list it, because a listed file that does not exist stops every cargo build.

Checks run in CI on pushes to `main`, `dev`, `feature/*`, `fix/*` and `hotfix/*` and on all pull requests:

```bash
node scripts/check-versions.mjs
npm ci --ignore-scripts
npm run typecheck
npm run lint
npm test
npm run licenses
npm run notice
npm run build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo deny check
```

The codec and ingest tests run `ffmpeg` and `ffprobe` from `PATH` and are skipped when they are missing; with `SPOTLESS_REQUIRE_FFMPEG=1` a missing tool fails them, as on the Linux CI job.

The development server (`npm run tauri dev`) is served by Vite without a Content Security Policy; the strict policy applies to production builds.

## Releases

Builds attached to GitHub releases are development builds and are not code-signed. Windows SmartScreen and macOS Gatekeeper warn about unsigned software. Each release lists SHA-256 sums in `SHA256SUMS.txt`. They detect damaged downloads; they are not a signature and do not prove who built the files. Packages are built by a job without write access to the repository and attached to the draft by a separate job.

## License

Copyright (C) 2026 The Spotless contributors.

This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See [LICENSE](LICENSE) and [DISCLAIMER.md](DISCLAIMER.md).
