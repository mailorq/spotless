# 0005 OS media controls

Date verified: 2026-10-18

## Finding

- souvlaki 0.8.3 (MIT, MSRV 1.67, last published 2025-06-24): Linux/BSD via MPRIS, macOS, Windows. Windows requires an HWND passed in `PlatformConfig`; Linux requires `dbus_name` and `display_name`; macOS requires an AppDelegate or winit event loop. The `zbus` backend is pure Rust.
- mpris-server 0.10.0 (MPL-2.0, last published 2026-04-19): MPRIS only.
- The last souvlaki release is about 16 months old; maintenance risk is not confirmed or ruled out.

## Decision

- Use souvlaki behind a small `MediaControls` trait in the adapter layer so it can be replaced.
- Fallback for Linux: mpris-server.
- Open verification: obtaining the HWND and running the macOS event-loop requirement inside a Tauri 2 window.

## Sources

- https://crates.io/api/v1/crates/souvlaki
- https://github.com/Sinono3/souvlaki
- https://crates.io/api/v1/crates/mpris-server
