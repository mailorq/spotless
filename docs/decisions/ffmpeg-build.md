# FFmpeg build and licensing

Date verified: 2026-10-18 (documentation); binary inspected 2026-10-20

## Finding

- FFmpeg is LGPL-2.1+ by default. Enabling GPL parts makes the whole binary GPL; GPL v3 libraries need `--enable-gpl --enable-version3`; `--enable-nonfree` makes the binary unredistributable (ffmpeg.org legal page).
- ffmpeg.org publishes source only; latest stable is 9.0.2 (2026-09-18).
- BtbN/FFmpeg-Builds variants: `gpl` (all dependencies), `lgpl` (without GPL-only libraries such as libx264 and libx265), `nonfree` (adds fdk-aac), plus `-shared` variants.
- gyan.dev builds are static and GPLv3.

## Decision

- The app needs remux and MP3 encoding only, so it takes an `lgpl` build of BtbN.
- Users get the build pinned in [FFmpeg on request](ffmpeg-on-request.md), fetched by their computer from its publisher. The project distributes no FFmpeg binary; the license text of the build is installed with it.
- The sidecar pins a dated BtbN release tag and its SHA-256, not the `latest` tag, which is rebuilt continuously.
- For any FFmpeg build, LGPL or GPL: distribute the license text, distribute the FFmpeg source that corresponds exactly to the shipped binary (the ffmpeg.org legal checklist asks to host it next to the binary and to document the configure options), and keep the binary an external, replaceable sidecar. Record build source, exact version and checksum in `THIRD_PARTY_LICENSES`.
- Codec patent positions for the enabled encoders and decoders (MP3, AAC) are not assessed here and need a separate note before release.

## Inspected build (2026-10-20)

- `ffmpeg-n9.0-latest-win64-lgpl-9.0.zip` from the BtbN `latest` release published 2026-10-20: 171 479 032 bytes, SHA-256 `ffc6f4b165624e878cbcabb8791d92ce6ff6cf80a52f99bb7a4a4f2ddc04993a`, equal to the GitHub release asset digest and to the release's `checksums.sha256`.
- `ffmpeg -version` reports `n9.0.2-29-g6dfaba896f-20261020`. The configuration contains `--enable-version3` and neither `--enable-gpl` nor `--enable-nonfree`, so the build is LGPL version 3 or later, which is compatible with this project's GPL-3.0-or-later. It also explicitly disables libx264, libx265 and libfdk-aac.
- `ffmpeg -encoders` lists `libmp3lame`, `aac`, `flac`, `alac`, `libvorbis` and `libopus`.
- This binary only encodes test fixtures on a development machine; it is not committed or shipped.

## Build used by CI (checked 2026-11-07)

- The ingest tests run the whole pipeline with the ffmpeg they find, not only the fixture encoding. With the `ffmpeg` package of the Ubuntu runner a chained Ogg file that changes its rate and an AAC file damaged between the decode windows were accepted, while the pinned build refuses both ([ingest pipeline](ingest-pipeline.md) relies on the messages of this build). So CI on Linux uses a BtbN `lgpl` build of the same 9.0.2 line instead of the distribution package.
- BtbN keeps its daily `autobuild-*` releases for about two weeks and the last build of each month for longer (the release list of 2026-11-07 went back to 2024-12-31), so CI pins a month-end release.
- `autobuild-2026-10-31-12-59`, asset `ffmpeg-n9.0.2-39-g7adfbe40dc-linux64-lgpl-9.0.tar.xz`: 136 027 168 bytes, SHA-256 `6046d6731b26f58887e953561551d254a6eec9fbca4100dfeab56e19af8328d5`, equal to the release asset digest and to the release's `checksums.sha256`. CI checks the archive against this digest and refuses a build whose configuration enables `gpl` or `nonfree`.

## Sources

- https://www.ffmpeg.org/legal.html
- https://ffmpeg.org/download.html
- https://github.com/BtbN/FFmpeg-Builds
- https://api.github.com/repos/BtbN/FFmpeg-Builds/releases (release list, asset digests)
- https://www.gyan.dev/ffmpeg/builds/
