# 0013 Ingest pipeline

Date verified: 2026-10-27 (BtbN lgpl build `n9.0.2-29-g6dfaba896f-20261020`: `-h full`, `-decoders`, `-muxers` and test runs; symphonia 0.6.1 sources; GitHub release metadata)

## Finding

- ffmpeg and ffprobe accept `-protocol_whitelist`, `-format_whitelist` (an entry matches any name of a demuxer, so `mov` admits `mov,mp4,m4a,3gp,3g2,mj2`), `-codec_whitelist` (decoders only) and `-max_alloc`. A stream whose decoder is not on the list makes ffprobe fail. The MOV demuxer's `enable_drefs` (external track references) is off by default. A `file:` prefix keeps a name with a colon from being read as another protocol and works with Windows paths.
- With `-n`, ffmpeg leaves an existing output file alone and still exits with code 0.
- When a demuxer fails part way through an input (an Ogg page with a wrong checksum, a chained Ogg stream that changes its sample rate), ffmpeg logs `Error during demuxing`, ends that input as if it were complete and exits with code 0; ffprobe still reports the length of the whole file. `-xerror` turns this into a failure, and also any decode error, such as the cut last frame of a FLAC file. The Matroska and MP3 demuxers skip damaged data and go on reading without that message.
- ffmpeg encodes FLAC deeper than 24 bits only with `-strict experimental`; without it a 32-bit source is written with 24 bits and the exit code is 0.
- A `-c copy` remux carries data appended after the last frame of an MP3 or FLAC file into the result as one more packet, and the MP3 parser adds data found between frames to the start of the next packet; the Ogg, WAV and MP4 demuxers drop such data.
- ffprobe reports a PNG whose header states 30000 x 30000 pixels as a picture of 0 x 0.
- ffprobe measures WAV by the actual file size. A remuxed FLAC keeps the sample count of its STREAMINFO even when frames are missing. A cut MP3 with a Xing frame is reported with the length its header states.
- symphonia 0.6.1's MP4 reader does not seek once it has read to the end of a stream. Packet durations add up to the playable length whatever a header states.
- The static BtbN `lgpl` build is 134 MB for `ffmpeg.exe` and as much for `ffprobe.exe`; the release also carries a `-shared` variant. Which build ships with the application is decided separately.

## Decision

- The pipeline runs in `quarantine/<uuid>/` inside the library, a work directory that is created for one file and removed with everything in it when the result is dropped or the file is refused. Work directories an earlier session left behind are removed when the quarantine is opened; only entries named like one are touched and links are not followed.
- Copy: the source is copied into the work directory with a size limit, after checking that the volume has twice its size free, and every later step reads the copy.
- Container: recognized by its first bytes only (MP3 after an optional ID3 tag, FLAC, Ogg, WAV, MP4, Matroska). Only zero padding may precede the first MPEG frame, and three consistent layer III frames must follow, so a file with an HTML page or an archive in front is refused even if MP3 frames come after it. A type the source declares must match. A WAV file shorter than its RIFF header states is refused as cut.
- Probe: ffprobe with the demuxer forced and on the format whitelist, `-protocol_whitelist file`, a decoder whitelist of the accepted audio codecs plus PNG and JPEG for cover art, `-max_alloc` 256 MiB, `-max_pixels` and `-max_streams` from the limits below, only the fields the rules need (no tags), and limits on time and output. ffprobe and ffmpeg decode every embedded picture while they read a file and keep all of them in memory, so the picture size and count are enforced by the decoder and the demuxer: three 6000 x 6000 pictures took ffprobe to 430 MB without these options and 19 MB with them.
- Acceptance: exactly one audio stream; besides it at most three attached PNG or JPEG pictures of a readable size up to 25 megapixels each; a codec that belongs to its container (MP3 in MP3; FLAC in FLAC, Ogg or Matroska; Vorbis or Opus in Ogg or Matroska; AAC in MP4 or Matroska; ALAC in MP4; PCM in WAV); 8 to 768 kHz and 1 to 8 channels; 0.5 s to 12 h; 8 to 20000 kbit/s. Each refusal has a stable code for the interface; nothing an external tool printed is shown.
- Conversion: the audio stream is remuxed into a clean container (`-map` of that stream, `-map_metadata -1`, `-map_chapters -1`, `+bitexact`). FLAC is decoded and encoded again, which is lossless up to 24 bits; FLAC deeper than that is refused, because ffmpeg encodes it only in an experimental mode that the player's decoder is not verified against, and a result with fewer bits than its source is refused; MP3 output is rewritten with its leading ID3 tag and the complete frames of its stream only: data anywhere else is dropped, and a frame is taken up again after foreign data only where two consistent frames follow each other, so a damaged frame costs that frame and not the rest of the track. Opus, AAC profiles other than LC and everything in the MP3 storage mode are converted to MP3 with libmp3lame (`-q:a 0`, at most two channels and 48 kHz), and the result says so. The output path must not exist before ffmpeg runs, because `-n` would not report it. A conversion that logged `Error during demuxing` refuses the file whatever its exit code.
- Result check: the output is probed again and must be one stream in the expected container that needs no further conversion. The player's decoder measures it by its packets and decodes five seconds at the start, in the middle and at the end. Where the container records the length (FLAC sample count, MP3 Xing, Info or VBRI frame, MP4, WAV) a measured length more than 0.5 s shorter refuses the file as cut, and so does a result whose own header claims more than 0.5 s beyond the measured length. The stored properties come from the result, not from the source.
- Publication: the caller imports the checked file through `Library::import`, which hashes it while copying it into the pool.
- Processes run through `spotless-sidecar` (decision 0012), at most a configured number of files at a time, with timeouts of 30 s for a probe and at least 60 s, or a fifth of the stated length, for a conversion.
- A cut file in a container that records no length (Ogg, Matroska, MP3 without a length frame) is accepted at the length it has. Data appended to a file is dropped, data in front of it refuses the file.

## Sources

- `ffmpeg -h full`, `ffmpeg -decoders`, `ffmpeg -muxers`, `ffprobe -h` of the build named above, and the runs recorded in the tests of `crates/ingest`
- https://ffmpeg.org/ffmpeg-formats.html, https://ffmpeg.org/ffmpeg-protocols.html
- symphonia 0.6.1 sources: `symphonia-core/src/packet.rs`, `symphonia-format-isomp4`
- https://api.github.com/repos/BtbN/FFmpeg-Builds/releases/latest
