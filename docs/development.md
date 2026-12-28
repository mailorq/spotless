# Development

## Requirements

- The Rust toolchain pinned in `rust-toolchain.toml` (the minimum supported version is 1.90, but only the pinned version is tested).
- Node.js 24 LTS (`^24.15.0`).
- `cargo-deny` (`cargo install --locked cargo-deny`).
- The [Tauri v2 platform prerequisites](https://v2.tauri.app/start/prerequisites/).

## Run

```bash
npm ci
npm run tauri dev
```

A development build takes `ffmpeg` and `ffprobe` from the folder in `SPOTLESS_TOOLS_DIR` without checking their hashes. Without it the application offers the pinned download, as a release build does.

The development server is served by Vite without a Content Security Policy; the strict policy applies to production builds.

## Build

Use the Tauri CLI for a production binary. A plain `cargo build --release` produces a development-mode binary that expects the dev server.

```bash
npm run tauri build -- --no-bundle -- --locked
```

Installers carry a notice with the license texts of the bundled Rust crates and npm packages, written by `scripts/third-party-licenses.mjs` for the target being built. `npm run package` writes it and builds the installers with `src-tauri/tauri.release.conf.json`, which adds the file to the bundle. The base configuration does not list it, because a listed file that does not exist stops every cargo build.

## Checks

CI runs these on pushes to `main`, `dev`, `feature/*`, `fix/*` and `hotfix/*` and on all pull requests:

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

`cargo deny` reads the crate index cached on the machine, so a version yanked since the last refresh passes locally and fails in CI. `cargo update --dry-run` refreshes the index without changing `Cargo.lock`.

The debug builds of CI keep line tables only (`CARGO_PROFILE_DEV_DEBUG=line-tables-only`): backtraces still name files and lines, and the build fits the disk of a hosted runner.

The codec and ingest tests run `ffmpeg` and `ffprobe` from `PATH` and are skipped when they are missing. With `SPOTLESS_REQUIRE_FFMPEG=1` a missing tool fails them, as in the Linux CI job. Audio fixtures are generated during the tests; no recordings are part of the repository.

## Releases

A push to `main` builds the packages and attaches them to a draft release, when the version in `tauri.conf.json` and `Cargo.toml` has no published release yet. The draft is published by hand. Packages are built by a job without write access to the repository and attached to the draft by a separate job, with their SHA-256 sums.

### Signing for updates

Installed copies update themselves from the newest full release that has a `latest.json`, and only run a setup signed with the key of the project (docs/decisions/updates.md). This is separate from code signing: Windows still warns about the packages.

Once, create the key, keep it and its password outside the repository with a backup, and put the printed public key into `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`. A lost key means installed copies can no longer be updated.

```powershell
npm run tauri signer generate -- -w "$HOME\spotless-release.key"
```

For each release, download the setup from the draft. Before signing it, compare its checksum with the one in the log of the `publish` job; the files of a draft can be replaced, the log cannot:

```powershell
Get-FileHash -Algorithm SHA256 Spotless_0.2.0_x64-setup.exe
```

Sign it with its version:

```powershell
npm run tauri signer sign -- -f "$HOME\spotless-release.key" --app-version 0.2.0 Spotless_0.2.0_x64-setup.exe
```

Write the manifest beside it:

```powershell
node scripts/update-manifest.mjs Spotless_0.2.0_x64-setup.exe
```

A text file given as a second argument becomes the notes that the application shows before it updates.

Attach `latest.json` to the draft and publish it, not as a pre-release. A later push to `main` builds a new draft with new packages, which need a new signature.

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

The stack is Tauri v2, a Rust workspace and a React and TypeScript frontend. `ffmpeg` and `ffprobe` run as separate programs whose files are checked against pinned hashes before they start. How the parts work is described in the [design notes](README.md#design-notes).
