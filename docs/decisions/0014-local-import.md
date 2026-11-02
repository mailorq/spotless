# 0014 Local import

Date verified: 2026-11-02 (crates.io API; lofty 0.25.4 and 0.25.5 sources; BtbN lgpl build `n9.0.2-29-g6dfaba896f-20261020` test runs)

## Finding

- lofty 0.25.4 and 0.25.5 (MIT OR Apache-2.0, MSRV 1.89) do not compile without their default feature `id3v2_compression_support`: the fallback `handle_compression` in `src/id3/v2/frame/read.rs` names `Id3v2Error` and `Id3v2ErrorKind` without importing them.
- With that feature, a compressed ID3v2 frame is inflated with zlib and its content read to the end (`read_to_end` in `src/util/text.rs` and in the binary frame readers). The allocation limit of `GlobalOptions` (16 MiB by default) covers single allocations the parser sizes itself, not this. A frame of 534 KB that inflates to 512 MiB took the reading process to a peak working set of 825 MB in 4.4 s; a file within the 2 GiB size limit can hold thousands of such frames.
- ffprobe with `-max_alloc 268435456` read the same file at a peak of 9 MB and refused the frame (`Failed to uncompress tag`).
- ffprobe reports tags under ffmpeg's own names (`TRACKNUMBER` and `trkn` become `track`, `ALBUMARTIST` becomes `album_artist`, `TYER` becomes `date`). `-show_entries format_tags=...` matches keys without case and prints them in the file's case. Ogg Vorbis and Opus carry their comments on the stream, the other containers on the format. A key repeated in Vorbis comments comes out once with the values joined by `;`; of the NUL-separated values of an ID3v2.4 text frame only the first is reported. Matroska tags are reported as well.

## Decision

- Tags are read by the ffprobe run of the ingest pipeline that already parses every file in a separate process with bounded allocations, a timeout and an output limit. No tag parser runs inside the application. lofty is not used for now; writing tags into pool copies is decided when it is needed.
- Kept keys: title, artist, artists, album, album artist, date, track, disc. The container's value comes before the stream's, the first non-empty value of a key wins.
- Artists: the `artists` list where there is one, otherwise `artist`, split at `;` (the separator ffprobe joins repeated values with), at most 64. `&`, `feat.` and similar stay part of a name.
- Year: the first four digits of `date` (1 to 9999). Track and disc: the number before `/`, positive.
- Every text value goes through `storable_text` (core): control characters become spaces, direction overrides, private use characters and other characters that never belong to a name are dropped, the rest is trimmed and cut to the length limit, and a value with nothing visible left is dropped. A property test checks that the result always passes the validation of `NewTrack`.
- A file whose kept tags make the ffprobe output exceed 4 MiB is refused like any other output overflow.
- Scan (`crates/import`, walkdir 2.5.0, Unlicense OR MIT): links are not followed (std reports Windows junctions as links too, covered by a test with a junction loop), so the scan stays inside the chosen folder. Only regular files are opened, read-only, and the type of each comes from its first bytes through the ingest detection, never from its name; the scan asks for the container only, so the end of an Ogg file is read once, on the quarantine copy. Limits: 32 directory levels, 500000 entries (the scan stops and says so), files above the ingest size limit are skipped unread. Unreadable folders and files are listed by their path below the chosen folder. A process of the same user that swaps a listed file for a link or a named pipe before it is opened can still redirect or stall that one read.
- Import: the scanned files go through the ingest pipeline a configured number at a time, each with the type the scan found declared, so a file that changed since the scan is refused. The track takes its metadata from the tags of the quarantine copy and, without a title tag, the file name without its extension. An album is identified by its title, its artist and its year; without an album artist tag the first artist of the track takes that place, so two albums of the same title by different artists stay apart (a compilation without an album artist tag splits by artist). A file with the content of a track already in the library counts as a duplicate, so importing a folder again adds nothing. The report counts imported, duplicate, refused (with the ingest code) and failed files (tool, I/O, storage) and names the refused and failed ones by their path below the chosen folder. Cancellation and a full volume stop the import, the latter whether the free space check, a write to the quarantine or pool, or the database finds it full; files not yet started are not tried. Progress is reported at most ten times a second and once at the end.

- Folder choice: the application opens the system folder dialog itself with rfd 0.17.2 (MIT; on Linux the GTK dialog Tauri links anyway) on the main thread, which macOS requires, and keeps the chosen path. The webview gets an id and the folder name and can only scan or import a folder the user picked. tauri-plugin-dialog 2.8 was not taken: it registers `open`, `save` and `message` commands for the webview and injects a script that replaces `window.alert` and `window.confirm`; picking a folder from Rust needs neither.
- One scan or import runs at a time; `import_cancel` stops it. The import reports progress as `import://progress` events, the report as `import://finished`, then `library://changed`.
- Tools: a release build runs only the pinned binaries next to the executable (decision 0012), so import stays unavailable (`importUnavailable`, before the folder dialog opens) until a build of ffmpeg is chosen for distribution. A development build takes ffmpeg and ffprobe without a hash check from the folder in `SPOTLESS_TOOLS_DIR`.

## Sources

- https://crates.io/api/v1/crates/lofty (versions, features, licence, MSRV)
- lofty 0.25.5 sources: `src/id3/v2/frame/read.rs`, `src/config/global_options.rs`, `src/util/text.rs`, `src/id3/v2/items/*`
- Runs recorded in the tests of `crates/ingest` (`the_tags_of_every_container_are_read`) and `crates/metadata`
- https://crates.io/api/v1/crates/rfd and https://crates.io/api/v1/crates/tauri-plugin-dialog (versions, features); tauri-plugin-dialog 2.8.3 sources: `src/lib.rs`, `src/desktop.rs`, `src/init-iife.js`
