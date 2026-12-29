# Frontend state, translations and the IPC layer

Date verified: 2026-10-20 (npm registry through `npm view`, Tauri 2.12.4 sources)

## Finding

- zustand 5.0.15 (MIT, last modified 2026-08-13) has no runtime dependencies; `immer` and `use-sync-external-store` are optional peers.
- i18next 26.5.3 and react-i18next 17.1.0 (both MIT) are current; react-i18next depends on `@babel/runtime`, `html-parse-stringify` and `use-sync-external-store`.
- `Intl.PluralRules` gives the plural categories without a library.
- When the application lists its commands in the app manifest (`tauri_build::AppManifest::commands`), Tauri checks every application command against the capabilities and rejects commands that are not granted (`tauri/src/webview/mod.rs`, `has_app_acl_manifest`).

## Decision

- State lives in zustand stores. The playback position has its own store, so the position updates (about five per second) re-render only the components that show it. The bars that mark the playing track move with these updates and not with an animation: a frame costs about as much whatever changes in it, and this way the bars and the progress share one.
- Translations use a small typed dictionary per locale with `Intl.PluralRules`; the interface is English only, and a missing key in a locale is a type error. i18next is reconsidered if the interface needs interpolation beyond named values, lazy loading or more locales.
- Only `src/ipc` calls `invoke` and `listen`. Commands and payloads are typed by hand to match `crates/app/src/view.rs`; Rust tests pin the JSON shape. A generated binding (tauri-specta) is not used until its support for Tauri 2.12 is verified.
- Every application command is listed in `src-tauri/build.rs` and granted one by one in `capabilities/default.json`.
- The main window is built in `src-tauri/src/lib.rs` from its configuration (`create: false`), which lets the application deny every web view permission request (camera, microphone, location) and cancel every download. File drag and drop is off in the configuration (`dragDropEnabled: false`), so the page never receives local file paths. On Windows the web view is hidden while the window is minimised: it goes on drawing by itself, and music in the background would cost as much as in sight. Page zoom stays available through `zoomHotkeysEnabled` and the `core:webview:allow-set-webview-zoom` permission.
- The queue panel renders at most 200 upcoming entries without virtualization. The tracks that it and the player bar show and no list has loaded are read by their ids in one request, and all of them are read again after an import. The library lists load pages as they scroll and render only the visible rows ([list virtualization](list-virtualization.md)).

## Sources

- https://registry.npmjs.org/zustand, https://registry.npmjs.org/i18next, https://registry.npmjs.org/react-i18next
- https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Intl/PluralRules
- tauri 2.12.4 sources: `src/webview/mod.rs`; tauri-build 2.7.3 sources: `src/acl.rs`, `src/lib.rs`
