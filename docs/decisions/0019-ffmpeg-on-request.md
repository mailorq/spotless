# 0019 FFmpeg fetched on request

Date verified: 2026-12-13 (FFmpeg-Builds README and release assets; response headers of the download links; `checksums.sha256` of the release)

## Context

Import needs `ffmpeg` and `ffprobe` (decision 0012). The static LGPL build for Windows is 138 MB for each of the two binaries, while the installer without them is 3.8 MB.

## Finding

- `FFmpeg-Builds/FFmpeg-Builds` (formerly `BtbN/FFmpeg-Builds`) keeps the last build of each month for two years and the last 14 daily builds.
- The month-end release `autobuild-2026-11-30-12-45` holds FFmpeg 9.1. The `lgpl` archive for Windows x64 is 170.2 MiB as a static build, which also carries `ffplay`, and 79.0 MiB as a shared build; for Linux x64 the figures are 56.0 MiB and 47.9 MiB.
- A release asset link on `github.com` answers 302 to `release-assets.githubusercontent.com`.

## Decision

- Neither binary ships in the installer. The application offers to download one pinned month-end build and runs without it until the user agrees; importing is unavailable until then, and the offer says so.
- The download happens only on a click of the user. The offer names the source, the size and the license. GitHub sees the address of the user; nothing else about the user is sent.
- The link, the BLAKE3 hash of the archive and of every file taken from it are part of the application. Nothing is taken from a floating `latest` release. The pinned hash of the archive is computed from a file whose SHA-256 equals the one the release publishes.
- The download goes through `crates/net` (decision 0016) with `github.com` and `release-assets.githubusercontent.com` as the only hosts.
- The same archive can be picked from disk, for a computer without a network or behind a proxy, which the client does not use. It passes the same hash check.
- Files are written below the local application data folder of the user and checked against their pins before every start (decision 0012).
- An `ffmpeg` installed by the user is not used, since no pin can check it.
- A release moves the pin to a month-end build, so that the link of a current version stays alive.

## Open

- Static or shared build. The shared one halves the download on Windows and needs a pin for every library it loads and a refusal to start beside any other file.
- A build for macOS.

## Sources

- https://github.com/FFmpeg-Builds/FFmpeg-Builds (README, release retention policy)
- https://api.github.com/repos/FFmpeg-Builds/FFmpeg-Builds/releases
- https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/checksums.sha256
