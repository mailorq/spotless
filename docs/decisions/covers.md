# Covers

Date verified: 2026-12-22 (BtbN lgpl shared build `n9.1-7-gb19b76de55-20261130` test runs; tauri 2.12.4, souvlaki 0.8.3 sources)

## Finding

- The pinned ffmpeg build decodes PNG, JPEG and still WebP and writes JPEG with its own `mjpeg` encoder. A run with the demuxers `png_pipe`, `jpeg_pipe` and `webp_pipe` forced turned every kind of picture tried into upright RGB: 16-bit, palette and grey PNG, CMYK JPEG, JPEG with an EXIF orientation. An animated WebP is not read by `webp_pipe`, and a PNG of 30000 x 30000 pixels is refused by `-max_pixels` before it is decoded. ffmpeg compares that limit with the height times the width rounded up to a multiple of 64 (`STRIDE_ALIGN`), so a picture of 5000 x 5000 is above a limit of 25 million. A JPEG cut in the middle comes out with its missing part grey and exit code 0.
- The same picture and arguments give the same bytes. One run takes about 0.5 s, 0.1 s of which is the start of the process.
- `-map 0:<picture> -c copy -f rawvideo` as a second output of the run that writes the audio gives back the embedded picture byte for byte, and the audio result does not change by a byte.
- ffmpeg names the kind of an ID3 or FLAC picture in the stream tag `comment`, `Cover (front)` for the front cover. MP4 has no kinds.
- JPEG at `-q:v 3`: 46 to 71 KB for a detailed picture of 640 x 640, 3 to 5 KB at 128 x 128.
- `Builder::register_asynchronous_uri_scheme_protocol` serves a scheme of the application to its web view: `http://<scheme>.localhost/` on Windows, `<scheme>://localhost/` on macOS and Linux.
- souvlaki reads the picture of the Windows overlay from a `file://` path and leaves the picture of the previous track when it gets none.

## Decision

- Pictures are parsed by ffmpeg only, in a process with bounded memory and time, a forced demuxer and a whitelist of decoders. The application itself contains no image decoder; it looks at the first bytes to choose the demuxer.
- Sources: a picture embedded in an imported file, and a PNG, JPEG or still WebP file of up to 32 MiB and 25 megapixels that the user picks for a playlist. Picture files next to the music are not read.
- An import hands out the embedded picture with the audio. Of several pictures the one marked as the front cover is taken, otherwise the first. A picture that cannot be converted leaves the track without a cover and does not refuse the file.
- A cover is known by the BLAKE3 hash of the picture it was made from, so the picture an album repeats in every file is converted and stored once. It is stored as two JPEG files, `covers/{hash}.jpg` of at most 640 x 640 pixels and `covers/{hash}-small.jpg` of at most 128 x 128, cut to the square in the middle, on white where the picture is transparent, and without metadata. Smaller pictures are not enlarged.
- `tracks.cover_hash` holds the picture of the file, `playlists.cover_hash` the one the user chose. An album shows the cover of its first track that has one, and a track without a picture shows that of its album. A playlist without a chosen cover shows the cover of its first track.
- Importing a file again whose content is in the library gives its track the picture of the file, like the other tags ([local import](local-import.md)); a file without a picture leaves the stored one.
- The files of a cover are removed when the change that dropped the last reference to it is committed. An import holds the covers of its files until it ends, because it changes the tags of files the library has last; what nothing refers to then is removed. A crash in between leaves files that nothing references. Covers are not subject to the pending records of [file pool](file-pool.md): they are copies made from other files. A missing or damaged one shows as a placeholder, and the next import or choice of its picture makes it again. Damaged means empty, larger than 4 MiB, or without the marks a JPEG file starts and ends with.
- The web view loads covers through the scheme `cover`. The path is a hash, alone or with `-small`; anything else, and a hash without an undamaged file, is answered with 404. A cover is sent with `Access-Control-Allow-Origin: *`, since the page reads the pixels of the small one for its colours ([interface look](interface-look.md)) and the scheme is another origin to it; only this web view can ask the scheme, and it shows no page but the one of the application. A library folder can come from anywhere, so a link in place of `covers/` or of a file in it is not followed, neither for the web view nor for the Windows overlay. The content security policy allows images from this scheme besides the application itself.
- A picture for a playlist is picked in the dialog of the system, which the application opens itself; the web view never gets its path.
- The Windows overlay shows the cover of the current track, and the icon of the application for a track without one.

## Sources

- Runs of the build named above and the tests of `crates/ingest`
- FFmpeg n9.0.2 and n9.1 sources: `libavcodec/decode.c`, `libavcodec/internal.h`
- tauri 2.12.4 sources: `src/app.rs`; souvlaki 0.8.3 sources: `src/platform/windows/mod.rs`
