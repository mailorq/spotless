# Running ffmpeg and ffprobe

Date verified: 2026-10-27 (Tauri shell plugin sources, crates.io, docs.rs, Microsoft documentation, BtbN lgpl build 9.0.2); 2026-12-14 (crates.io `zip` 9.9.0)

## Finding

- Tauri places every `bundle.externalBin` entry next to the application executable under its plain name. The shell plugin resolves a sidecar as the directory of `current_exe()` joined with the name, with `.exe` added on Windows (`plugins/shell/src/process/mod.rs`, `relative_command_path`). Starting a sidecar from Rust needs neither the shell plugin nor a permission for the web view.
- win32job 2.0.3 (MIT OR Apache-2.0) offers kill on job close and working-set limits. It does not expose `JOB_OBJECT_LIMIT_PROCESS_MEMORY`, `JOB_OBJECT_LIMIT_JOB_MEMORY` or `JOB_OBJECT_LIMIT_ACTIVE_PROCESS`; a working-set limit pages memory out instead of capping it. Other job limits need `unsafe` FFI, which the workspace forbids.
- ffmpeg and ffprobe 9.0.2 accept the global options `-max_alloc <bytes>` (the largest single block FFmpeg's allocators hand out) and `-nostdin`. Neither tool starts child processes to read local files.
- A Windows file opened with `FILE_SHARE_READ` only cannot be written, renamed or deleted while the handle is open, and it can still be started as a process (covered by tests). Its directory cannot be renamed either, but a junction on the way to it can be removed and created again pointing elsewhere.
- A console program started by a GUI process opens a console window unless it is created with `CREATE_NO_WINDOW`.

## Decision

- The `spotless-sidecar` crate pins one build per target triple: the download link, and the size and BLAKE3 hash of the archive and of every file taken from it ([FFmpeg on request](ffmpeg-on-request.md)). Only `x86_64-pc-windows-msvc` has a pin; on other targets nothing runs. Tests and development builds open a given directory without a hash check.
- A build is installed into a folder of its own. The archive is checked against its pin, only the pinned files are unpacked into a sibling folder under their pinned names, each is checked, and the sibling then replaces the folder. A wrong archive or a cancelled installation leaves the folder untouched. Windows refuses to rename a folder while anything holds a file in it, so the old folder is moved aside first, each rename is tried for 10 s, and the old folder comes back when the new one cannot take its place.
- The folder is used only when it holds exactly the pinned files. The files that are not started are checked and held like the two tools, and before every start the folder is listed again, since Windows loads a library from the folder of a program before the one of the system.
- A checked binary is opened by its canonical path, so links on the way to it are resolved once, and is held for as long as its `Tool` lives: on Windows it stays open with read sharing only; on Unix its device, inode, size, modification time and status change time are compared before every start, and a changed file is refused. The modification time can be set back by whoever writes the file; the status change time cannot. Between that comparison and the start the path is resolved again, so on Unix a process of the same user can still swap the file in that moment; std offers no start from an open descriptor.
- Every start uses the absolute path and an argument array without a shell, an emptied environment (on Windows only `SystemRoot`, and `TEMP` and `TMP` pointing at a directory the caller chooses; on Unix only `TMPDIR`), the directory of the binary as working directory, closed stdin and `CREATE_NO_WINDOW`. `CreateProcess` fails with `ERROR_DIRECTORY` for a working directory longer than `MAX_PATH`, which a work directory in a deep library can be. A timeout, cooperative cancellation and separate size limits for stdout and stderr each kill the process; a dropped handle kills and reaps it. Processes it starts are not tracked: when one of them keeps the output pipes open, the run ends two seconds after the process as timed out and leaves the readers to end with it.
- Memory is bounded per allocation: callers pass `-max_alloc` to ffmpeg and ffprobe. The total memory of the processes is not capped by the operating system. ffmpeg and ffprobe start no child processes for local files, so no process tree has to be killed.
- Error text from the processes is kept for logs and never shown in the interface.

## Sources

- https://v2.tauri.app/develop/sidecar/
- https://raw.githubusercontent.com/tauri-apps/plugins-workspace/v2/plugins/shell/src/process/mod.rs
- https://crates.io/api/v1/crates/win32job, https://docs.rs/win32job/2.0.3/win32job/struct.ExtendedLimitInfo.html
- https://learn.microsoft.com/en-us/windows/win32/procthread/process-creation-flags
- https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-createfilew
- `ffmpeg -h full` and `ffprobe -h` of the BtbN build `n9.0.2-29-g6dfaba896f-20261020`
- https://crates.io/api/v1/crates/zip (9.9.0, MIT, MSRV 1.89; built with the `deflate-flate2-zlib-rs` feature only)
