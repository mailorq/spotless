# 0003 FFmpeg build and licensing

Date verified: 2026-10-18 (documentation only, no binary inspected yet)

## Finding

- FFmpeg is LGPL-2.1+ by default. Enabling GPL parts makes the whole binary GPL; GPL v3 libraries need `--enable-gpl --enable-version3`; `--enable-nonfree` makes the binary unredistributable (ffmpeg.org legal page).
- ffmpeg.org publishes source only; latest stable is 9.0.2 (2026-09-18).
- BtbN/FFmpeg-Builds variants: `gpl` (all dependencies), `lgpl` (without GPL-only libraries such as libx264 and libx265), `nonfree` (adds fdk-aac), plus `-shared` variants.
- gyan.dev builds are static and GPLv3.

## Decision

- Use the BtbN `lgpl` static build. The app needs remux and MP3 encoding only.
- Before pinning, with explicit user approval to download, run `ffmpeg -version` and `ffmpeg -encoders` and confirm: no `--enable-nonfree`, an MP3 encoder (libmp3lame) is present.
- Record build source, version and checksum in `THIRD_PARTY_LICENSES`. If a GPL build is used instead, publish corresponding source or a written offer.

## Sources

- https://www.ffmpeg.org/legal.html
- https://ffmpeg.org/download.html
- https://github.com/BtbN/FFmpeg-Builds
- https://www.gyan.dev/ffmpeg/builds/
