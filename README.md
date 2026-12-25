# Spotless

Lightweight open-source desktop audio player for a local music library of your own files. It works without a network; the one download it offers, ffmpeg, can be replaced by an archive picked from disk.

Status: early development. Implemented: the library storage layer (SQLite database, content-addressed file pool), the audio engine (FLAC, MP3, AAC, ALAC and Vorbis, queue, shuffle and repeat, seek, volume, output device handling), the import of a folder with a preview and a report, and an interface with track, album and artist lists, covers, playlists, a search, a queue, a player bar, settings, a first start that asks for the library folder, light and dark themes, an English interface, and the installation of ffmpeg on request. The editing of tags is not implemented.

Importing needs `ffmpeg` and `ffprobe`, which are not in the installer. On Windows the application offers to download a pinned build of them, or takes the same archive from disk (decision 0019). There is no pinned build for Linux and macOS yet, so release builds cannot import there. A development build takes them from the folder in `SPOTLESS_TOOLS_DIR`.

## How it works

- Put your music in a folder and import it. The files are copied into the library; yours are only read. Every file is checked and rewritten into a clean container before it enters.
- Titles, artists and albums come from the tags of the files. A missing title is replaced by the file name, a missing artist is shown as unknown. Nothing is looked up online. Importing a folder again picks up tags you changed.
- Covers come from the pictures inside the files. A playlist shows the cover of its first track until you choose a picture for it.
- Playlists keep the order you give them, by dragging or with Alt and the arrow keys. The import of a folder can make a playlist of it in the order of its files.
- The search finds tracks, albums, artists and playlists while you type. Case, accents and quotation marks do not matter, and the words can be in any order. Ctrl+F leads to it.
- The library is a SQLite database plus a file pool. A track in many playlists is stored once. Keep the library on a local disk: network shares and cloud-synchronized folders are not supported.
- Errors are written to a log on your computer, without names of files, folders or tracks. The settings open its folder, so that you can add it to a problem report.
- No telemetry, no accounts, no server component. This describes the application's own code; the operating system's web component (WebView2 on Windows, WebKit elsewhere) is outside the project's control.
- The application brings no music itself and downloads none. Other places to bring audio from can be added as [track sources](docs/extending.md).

## Installation and files on Windows

The `.exe` installer works for the current user and needs no administrator rights. The `.msi` package installs for all users and does. When the system has no WebView2 runtime, which Windows 11 has, either of them downloads it from Microsoft.

| What | Where |
|---|---|
| Library: database, music, covers | the folder chosen at the first start; the suggestion is `%LOCALAPPDATA%\dev.spotless.player\library` |
| Location of the library | `%LOCALAPPDATA%\dev.spotless.player\settings.json` |
| ffmpeg and ffprobe | `%LOCALAPPDATA%\dev.spotless.player\tools` |
| Log | `%LOCALAPPDATA%\dev.spotless.player\logs` |
| Volume, theme and other choices of the interface | `%LOCALAPPDATA%\dev.spotless.player\EBWebView` |

Removing Spotless never removes the library. Everything else in the table goes only when the box in the uninstaller is checked; the `.msi` package leaves it all. To get rid of the music too, delete the library folder yourself. An application installed again opens the library in the suggested folder at once; one in another folder has to be chosen again if the settings were deleted.

## Stack

Tauri v2, Rust workspace, React and TypeScript frontend. `ffmpeg` and `ffprobe` run as separate programs, whose files are checked against pinned hashes before they start.

## Layout

| Path | Purpose |
|---|---|
| `crates/core` | Domain types and validation, the track source trait, no I/O |
| `crates/audio` | Playback engine, queue, decoding, resampling, output device |
| `crates/import` | Folder scan and import of the files found |
| `crates/ingest` | Quarantine, container detection, ffprobe rules, remux or conversion, result checks, covers |
| `crates/metadata` | Reading of the tags |
| `crates/sidecar` | Lookup, hash check and constrained execution of ffmpeg and ffprobe |
| `crates/storage` | SQLite library database, content-addressed file pool, playlists, job table, library lock |
| `crates/net` | Checked https client: the download of ffmpeg, and track sources |
| `crates/jobs` | Background job runner, unused by the application |
| `src-tauri` | Tauri adapter: commands, events, window, navigation guard, media keys (Windows), log |
| `src` | React frontend: lists, playlists, search, queue, player bar, settings, import and ffmpeg dialogs, themes, translations |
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
