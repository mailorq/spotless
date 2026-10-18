# 0002 JavaScript runtime for yt-dlp

Date verified: 2026-10-18 (measured on Windows x64 release assets)

## Finding

- yt-dlp requires an external JavaScript runtime for full YouTube support since 2025.11.12. Official PyInstaller builds bundle yt-dlp-ejs but not the runtime.
- Supported runtimes (yt-dlp EJS wiki): Deno (minimum 2.3.0, enabled by default, restricted permissions), Node (22.0.0+), QuickJS and QuickJS-NG (executable must be named `qjs`; older QuickJS builds can take minutes), Bun (deprecated).
- Release assets: Deno v2.9.7 `deno-x86_64-pc-windows-msvc.zip` 42.6 MB, MIT. QuickJS-NG v0.17.0 `qjs-windows-x86_64.exe` 2.2 MB, MIT.
- Sizes for Linux and macOS were not measured.

## Decision

- Ship QuickJS-NG as a sidecar named `qjs` and pass it to yt-dlp via `--js-runtimes`.
- Fallback: Deno, if QuickJS-NG is too slow or unstable on real YouTube extraction.
- Open verification: measure challenge-solving time and stability with the pinned yt-dlp version before locking this decision.

## Sources

- https://github.com/yt-dlp/yt-dlp/wiki/EJS
- https://api.github.com/repos/denoland/deno/releases/latest
- https://api.github.com/repos/quickjs-ng/quickjs/releases/latest
