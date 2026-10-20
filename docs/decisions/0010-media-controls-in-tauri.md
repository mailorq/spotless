# 0010 OS media controls inside the Tauri application

Date verified: 2026-10-20 (crates.io index through `cargo info`, crates.io API, crate sources of the listed versions)

Supersedes the open verification in decision 0005.

## Finding

- souvlaki 0.8.3 (MIT, last release 2025-06-24, about 277 000 downloads): the Windows backend depends on `windows` 0.44 and obtains the media controls with `ISystemMediaTransportControlsInterop::GetForWindow`, so it needs the window handle in `PlatformConfig::hwnd` and panics when it is missing. On Linux it uses `dbus` 0.9 (links libdbus) by default or `zbus` 3.9; on macOS it uses the deprecated `cocoa` 0.24 and `objc` 0.2 crates.
- playwire 2.0.0 (MIT OR Apache-2.0, first published 2026-08-18, about 3 500 downloads) uses `windows` 0.62.2, objc2 and `zbus` 5.19; zbus 5 pulls `zvariant` 5, the subject of advisories RUSTSEC-2026-0370 to 0372 (decision 0008).
- tauri-plugin-media 0.1.1 uses `windows` 0.58, `dbus` and `cocoa`.
- The application already depends on `windows` 0.62.2 through Tauri. Tauri exposes the native handle of a window on Windows (`WebviewWindow::hwnd`); its raw pointer can be passed to souvlaki without `unsafe` code in this workspace.

## Decision

- Stage S3 integrates media keys and the system media overlay on Windows only, with souvlaki 0.8.3 as a Windows-only dependency of the Tauri adapter, behind a small `MediaControls` interface so the backend can be replaced. The second `windows` version (0.44) is accepted; `cargo deny` reports duplicate versions as warnings.
- Linux (MPRIS) and macOS (Now Playing) are not supported in S3. They are decided before release 0.1.0 among souvlaki, mpris-server and playwire once the zbus 5 advisories, the libdbus build dependency and the macOS main-thread requirements are re-checked.
- If the media controls cannot be created (no window handle, SMTC unavailable), playback continues without them and the failure is logged.

## Sources

- https://crates.io/api/v1/crates/souvlaki, https://crates.io/api/v1/crates/playwire, https://crates.io/api/v1/crates/tauri-plugin-media
- souvlaki 0.8.3 sources: `Cargo.toml`, `src/config.rs`, `src/platform/windows/mod.rs`
- playwire 2.0.0 and tauri-plugin-media 0.1.1 sources: `Cargo.toml`
