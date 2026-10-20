# 0011 Frontend state, translations and the IPC layer

Date verified: 2026-10-20 (npm registry through `npm view`, Tauri 2.12.4 sources)

## Finding

- zustand 5.0.15 (MIT, last modified 2026-08-13) has no runtime dependencies; `immer` and `use-sync-external-store` are optional peers.
- i18next 26.5.3 and react-i18next 17.1.0 (both MIT) are current; react-i18next depends on `@babel/runtime`, `html-parse-stringify` and `use-sync-external-store`.
- `Intl.PluralRules` gives the plural categories for Russian (`one`, `few`, `many`, `other`) and English without a library.
- When the application lists its commands in the app manifest (`tauri_build::AppManifest::commands`), Tauri checks every application command against the capabilities and rejects commands that are not granted (`tauri/src/webview/mod.rs`, `has_app_acl_manifest`).

## Decision

- State lives in zustand stores. The playback position has its own store, so the position updates (at most ten per second) re-render only the components that show it.
- Translations use a small typed dictionary per locale (`ru`, `en`) with `Intl.PluralRules`; a missing key in one locale is a type error. i18next is reconsidered if the interface needs interpolation beyond named values, lazy loading or more locales.
- Only `src/ipc` calls `invoke` and `listen`. Commands and payloads are typed by hand to match `src-tauri/src/ipc.rs`; Rust tests pin the JSON shape. A generated binding (tauri-specta) is not used until its support for Tauri 2.12 is verified.
- Every application command is listed in `src-tauri/build.rs` and granted one by one in `capabilities/default.json`.
- The queue panel shows at most the first upcoming entries that the engine sends (1 000) without a virtualized list; virtualization is chosen with the library screens, where lists become long.

## Sources

- https://registry.npmjs.org/zustand, https://registry.npmjs.org/i18next, https://registry.npmjs.org/react-i18next
- https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Intl/PluralRules
- tauri 2.12.4 sources: `src/webview/mod.rs`; tauri-build 2.7.3 sources: `src/acl.rs`, `src/lib.rs`
