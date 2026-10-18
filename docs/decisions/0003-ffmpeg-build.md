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
- For any FFmpeg build, LGPL or GPL: distribute the license text, distribute the FFmpeg source that corresponds exactly to the shipped binary (the ffmpeg.org legal checklist asks to host it next to the binary and to document the configure options), and keep the binary an external, replaceable sidecar. Record build source, exact version and checksum in `THIRD_PARTY_LICENSES`.
- Codec patent positions for the enabled encoders and decoders (MP3, AAC) are not assessed here and need a separate note before release.

## Sources

- https://www.ffmpeg.org/legal.html
- https://ffmpeg.org/download.html
- https://github.com/BtbN/FFmpeg-Builds
- https://www.gyan.dev/ffmpeg/builds/
