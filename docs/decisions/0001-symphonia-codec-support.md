# 0001 Decoder support in symphonia 0.6.1

Date verified: 2026-10-18

## Finding

- The symphonia 0.6.1 crate exposes the features: aac, adpcm, aiff, alac, ape, caf, flac, id3v1, id3v2, isomp4, mkv, mp1, mp2, mp3, mpa, ogg, pcm, vorbis, wav (crates.io API, version 0.6.1).
- Default features: opt-simd, all-meta, adpcm, flac, mkv, ogg, pcm, vorbis, wav.
- There is no `opus` feature and no `symphonia-codec-opus` crate on crates.io. The README on the master branch lists an Opus decoder, so the README describes unreleased code.
- AAC-LC and ALAC are rated "Great" in the README; HE-AAC is unrated.
- `symphonia-adapter-libopus` 0.3.0 (MIT OR Apache-2.0) exists but wraps the C library libopus.

## Decision

- Enable `aac`, `alac`, `mp3`, `isomp4` in addition to the defaults.
- Opus is not decoded natively. For sources that only offer Opus the ingest pipeline transcodes to a supported format with ffmpeg and shows a warning. The yt-dlp format selector prefers decodable codecs (AAC in m4a) in "Original" mode.
- Using libopus through the adapter requires a separate ADR because it adds a C dependency.

## License notes

- symphonia is MPL-2.0 (crates.io metadata), which is compatible with GPL-3.0 at file level; modified symphonia files must stay available under MPL-2.0.
- Patent positions for AAC and HE-AAC decoding are not assessed here.

## Sources

- https://crates.io/api/v1/crates/symphonia/0.6.1
- https://github.com/pdeljanov/Symphonia
