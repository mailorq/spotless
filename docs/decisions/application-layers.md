# Layers of the application

Date verified: 2026-12-29 (the code of this repository; the cargo-deny documentation)

## Context

The interface is a web page in a Tauri window. What the application does, such as playing, importing and keeping the library, needs neither, and an interface built with something else, or for another system, needs the same operations.

## Decision

- `crates/core` holds the types and traits of the domain. The engine crates (`audio`, `storage`, `ingest`, `import`, `metadata`, `net`, `jobs`, `sidecar`) each do one thing. `crates/app` puts them together: its `App` holds the open library, the player, the import, the ffmpeg installation and the listening state of the process, and every operation of the interface is a method of it.
- `src-tauri` is the only crate that knows a window. It has the commands, the system dialogs, the `cover` scheme, the updater, the log file and the binding of the media keys. A command calls one operation, so a rule is never written there.
- The operations take and give plain values, which `crates/app/src/view.rs` defines, and check every input: the interface is not trusted. Files and folders of the user are referred to by an id; only the window crate passes a path in, the one the system dialog gave.
- An operation blocks the thread it runs on, and the window crate picks the thread. `App` needs no async runtime around it: the download of ffmpeg starts one of its own.
- What changed reaches the interface through the `Shell` trait, the media overlay through `MediaControls`. Both are called from the threads of the application.
- `cargo deny` refuses a dependency on `tauri` from any crate but the window crate and the plugins of Tauri (`bans.deny` in `deny.toml`), so the border cannot be crossed by accident.

## Sources

- https://embarkstudios.github.io/cargo-deny/checks/bans/cfg.html (`deny`, `wrappers`)
