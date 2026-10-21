# 0003 FFmpeg build and licensing

Date verified: 2026-10-18 (documentation); binary inspected 2026-10-20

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

## Binary verification (2026-10-20)

- Inspected `ffmpeg-n9.0-latest-win64-lgpl-9.0.zip` from the BtbN `latest` release published 2026-10-20 (171 479 032 bytes, SHA-256 `ffc6f4b165624e878cbcabb8791d92ce6ff6cf80a52f99bb7a4a4f2ddc04993a`, matching both the GitHub release asset digest and the release's `checksums.sha256`).
- `ffmpeg -version` reports `n9.0.2-29-g6dfaba896f-20261020`. The configuration contains `--enable-version3` and neither `--enable-gpl` nor `--enable-nonfree`, so the build is LGPL version 3 or later, which is compatible with this project's GPL-3.0-or-later. It also explicitly disables libx264, libx265 and libfdk-aac.
- `ffmpeg -encoders` lists `libmp3lame`, `aac`, `flac`, `alac`, `libvorbis` and `libopus`.
- The BtbN `latest` tag is rebuilt continuously, so the asset name does not identify a build. The sidecar stage (S4) pins a dated release tag and its checksum instead of `latest`.
- This binary is used only on the development machine to encode test fixtures; it is not committed or shipped. On CI the fixtures are encoded with the signed Ubuntu `ffmpeg` package.

## Sources

- https://www.ffmpeg.org/legal.html
- https://ffmpeg.org/download.html
- https://github.com/BtbN/FFmpeg-Builds
- https://www.gyan.dev/ffmpeg/builds/
