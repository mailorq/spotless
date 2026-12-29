# OS media controls

Date verified: 2026-10-20 (crates.io index through `cargo info`, crates.io API, crate sources of the listed versions)

## Finding

- souvlaki 0.8.3 (MIT, MSRV 1.67, last release 2025-06-24, about 277 000 downloads) covers Windows, macOS and Linux/BSD (MPRIS). The Windows backend depends on `windows` 0.44 and obtains the media controls with `ISystemMediaTransportControlsInterop::GetForWindow`, so it needs the window handle in `PlatformConfig::hwnd` and panics when it is missing. On Linux it needs `dbus_name` and `display_name` and uses `dbus` 0.9 (links libdbus) by default or `zbus` 3.9; macOS needs an AppDelegate or winit event loop and uses the deprecated `cocoa` 0.24 and `objc` 0.2 crates.
- mpris-server 0.10.0 (MPL-2.0, last release 2026-04-19) implements MPRIS only.
- playwire 2.0.0 (MIT OR Apache-2.0, first published 2026-08-18, about 3 500 downloads) uses `windows` 0.62.2, objc2 and `zbus` 5.19; zbus 5 pulls `zvariant` 5, the subject of advisories RUSTSEC-2026-0370 to 0372 ([library lock](library-lock-and-single-instance.md)).
- tauri-plugin-media 0.1.1 uses `windows` 0.58, `dbus` and `cocoa`.
- The application already depends on `windows` 0.62.2 through Tauri. Tauri exposes the native handle of a window on Windows (`WebviewWindow::hwnd`); its raw pointer can be passed to souvlaki without `unsafe` code in this workspace.

## Decision

- Media keys and the system media overlay work on Windows only. `crates/app/src/media.rs` decides what the overlay shows and what its keys do, `src-tauri/src/media_keys.rs` binds souvlaki 0.8.3, a Windows-only dependency of the window crate, to its `MediaControls` trait, so the backend can be replaced. The second `windows` version (0.44) is accepted; `cargo deny` reports duplicate versions as warnings.
- Linux (MPRIS) and macOS (Now Playing) are not implemented. Candidates are souvlaki, mpris-server and playwire, to be chosen once the zbus 5 advisories, the libdbus build dependency and the macOS main-thread requirements are checked.
- The overlay shows the cover of the current track ([covers](covers.md)). souvlaki neither clears the picture of the previous track nor writes the other fields when it cannot open a picture, so a track without a cover gets the icon of the application, and a failure is tried again without a picture.
- If the media controls cannot be created (no window handle, SMTC unavailable), playback continues without them and the failure is logged.

## Sources

- https://crates.io/api/v1/crates/souvlaki, https://crates.io/api/v1/crates/mpris-server, https://crates.io/api/v1/crates/playwire, https://crates.io/api/v1/crates/tauri-plugin-media
- https://github.com/Sinono3/souvlaki
- souvlaki 0.8.3 sources: `Cargo.toml`, `src/config.rs`, `src/platform/windows/mod.rs`
- playwire 2.0.0 and tauri-plugin-media 0.1.1 sources: `Cargo.toml`
