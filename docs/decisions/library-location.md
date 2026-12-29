# Library location and first start

Date verified: 2026-12-17 (SQLite: "Write-Ahead Logging"; Tauri 2.12.4 source: `AppHandle::request_restart`, `App::run`, `process::restart`; Microsoft Learn: `GetFinalPathNameByHandleW`)

## Context

The library (database, pool, quarantine) lives in one folder. Music collections are large, so the user picks the drive. SQLite in WAL mode needs shared memory between connections and does not work on a network file system.

## Finding

- `AppHandle::request_restart` asks the event loop to exit. `App::run` passes `RunEvent::Exit` to the callback of the application first and then starts the binary again with the same arguments and calls `exit(0)`. The callback that writes the log of the library into its database therefore runs before a restart. The new process starts while the old one is still ending.
- The workspace forbids `unsafe` code, so a drive type cannot be asked from the system directly. `std::fs::canonicalize` on Windows returns what `GetFinalPathNameByHandleW` gives: the fully resolved path in the `\\?\` form, so a link to a share resolves to `\\?\UNC\server\share`.
- UNVERIFIED: that a mapped drive letter resolves to a `UNC` path as well. Reports of other projects say so; no first-hand check yet.

## Decision

- The location is kept in `settings.json` in the local application data folder, not in the roaming one: a path on one computer means nothing on another. The file is written to a temporary file and renamed into place.
- The first start asks for the folder before anything is created. The suggestion is the folder `library` in the local application data folder, which no sync client copies. Without a settings file, anything in that folder is taken as the library of an earlier version: it is opened and recorded without asking, or reported when it does not open.
- A settings file that cannot be read is reported with a retry, which reads it again. One that reads but names no location is treated as lost, and the folder is asked for again.
- A picked folder is used as it is when it holds a library or is empty. Otherwise the library goes into its subfolder `Spotless`, which must hold a library, be empty or not exist. A database file of another program with the name of the library database does not count as a library. The user sees the final path and the free space before confirming; under 2 GiB is pointed out.
- The library is never put inside another library or inside the application data folder other than the suggested folder: the installation of ffmpeg replaces its own folder there as a whole.
- When the library lies inside a folder chosen for import, the scan leaves it out; a folder inside the library cannot be imported.
- A library is created only when the user confirms a folder. Whether the folder is opened or created is decided from what it holds when it is used, so a library that an earlier, failed attempt created is opened. A recorded location that cannot be opened is reported with the choice to try again or to pick another folder; it is never replaced by a new empty library.
- On Windows a folder whose resolved path is a UNC path is refused. Until the check above is done, a mapped drive letter may pass. Other platforms do not check this yet.
- The webview never sends a path. Rust keeps the suggested or picked folder and the webview refers to it by an id.
- The recorded library is opened off the thread of the window, since SQLite checks the whole database first, which takes one to two seconds with 100 000 tracks. A command that needs the library waits until it is known whether it opened.
- A process opens one library. When none opened, a chosen one is opened at once. Switching away from an open library takes a folder the user picked in the system dialog; it writes the new location and restarts the application.
- The storage format the import dialog starts with is a preference of the interface; the dialog still asks on every import.

## Sources

- https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew
- https://www.sqlite.org/wal.html (section on the need for shared memory)
- `tauri-2.12.4/src/app.rs`, `tauri-2.12.4/src/process.rs`
