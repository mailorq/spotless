# FFmpeg fetched on request

Date verified: 2026-12-13 (FFmpeg-Builds README and release assets; response headers of the download links; `checksums.sha256` of the release); 2026-12-14 (the shared build unpacked and run on Windows 11)

## Context

Import needs `ffmpeg` and `ffprobe` ([running ffmpeg](sidecar-processes.md)). The static LGPL build for Windows is 138 MB for each of the two binaries, while the installer without them is 3.8 MB.

## Finding

- `FFmpeg-Builds/FFmpeg-Builds` (formerly `BtbN/FFmpeg-Builds`) keeps the last build of each month for two years and the last 14 daily builds.
- The month-end release `autobuild-2026-11-30-12-45` holds FFmpeg 9.1. The `lgpl` archive for Windows x64 is 170.2 MiB as a static build, which also carries `ffplay`, and 79.0 MiB as a shared build; for Linux x64 the figures are 56.0 MiB and 47.9 MiB.
- A release asset link on `github.com` answers 302 to `release-assets.githubusercontent.com`.
- `ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1.zip`: 82 792 900 bytes, SHA-256 `6a8af335105d39a89a4314b03d913e5e2d37a54301ba3c88e9d4a02b04fdced7`, equal to `checksums.sha256`. Without `ffplay.exe` it unpacks to 9 files of 162 MB (`ffmpeg`, `ffprobe` and the libraries `avcodec`, `avdevice`, `avfilter`, `avformat`, `avutil`, `swresample`, `swscale`); the static build is 2 files of 277 MB. The configuration has `--enable-version3` and neither `--enable-gpl` nor `--enable-nonfree`; `libmp3lame` is present.
- Both builds import the same system libraries, and Windows takes a library from the folder of the program before the system one unless it is a known library. A file named `secur32.dll`, `dwrite.dll` or `avicap32.dll` placed beside the static `ffprobe.exe` was loaded instead of the system library. A hash check of the binaries alone therefore does not fix what runs.

## Decision

- Neither binary ships in the installer. The application offers to download one pinned month-end build and runs without it until the user agrees; importing is unavailable until then, and the offer says so.
- The offer opens at the first start and whenever the user asks to import without the tools. Once dismissed it does not open by itself again.
- The download happens only on a click of the user. The offer names the source, the size and the license. GitHub sees the address of the user; nothing else about the user is sent.
- The link, the BLAKE3 hash of the archive and of every file taken from it are part of the application. Nothing is taken from a floating `latest` release. The pinned hash of the archive is computed from a file whose SHA-256 equals the one the release publishes.
- The download goes through `crates/net` ([network layer](network-layer.md)) with `github.com` and `release-assets.githubusercontent.com` as the only hosts.
- The same archive can be picked from disk, for a computer without a network or behind a proxy, which the client does not use. It passes the same hash check.
- The shared build is used on Windows: half the download and about 60% of the disk space of the static one. Its license text is installed with it.
- Files are written to a folder of their own below the local application data folder of the user. Before a start that folder must hold exactly the pinned files, each matching its hash and held against change while in use ([running ffmpeg](sidecar-processes.md)). A process of the same user that adds a file between the check and the start is out of reach of this check.
- At the start only the names and sizes of the files are looked at, which tells whether to offer the installation. The first command that needs the tools hashes them and waits for the answer: with files the disk has not read lately the hashes of the 162 MB take over a second. When they do not match, the installation is offered. A command that finds no tools looks again, so a folder that was repaired works without a restart.
- What an installation leaves when its process is killed (the unfinished archive and the two folders beside the tool folder) is removed at the next start.
- Two processes with different libraries share these folders. The one that installs or removes leftovers holds a lock on a file in the download folder: the other one leaves the folders alone and refuses to install at the same time.
- When a tool does not run, for example because a file was added to its folder, the application gives the tools up and looks for them again. If the folder is damaged, the installation is offered again.
- An `ffmpeg` installed by the user is not used, since no pin can check it.
- A release moves the pin to a month-end build, so that the link of a current version stays alive.

## Open

- The build for Linux (static or shared) and for macOS.

## Sources

- https://github.com/FFmpeg-Builds/FFmpeg-Builds (README, release retention policy)
- https://api.github.com/repos/FFmpeg-Builds/FFmpeg-Builds/releases
- https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/checksums.sha256
