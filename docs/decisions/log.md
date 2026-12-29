# Log

Date verified: 2026-12-23 (crates.io API; sources of tauri-plugin-log 2.10.2, open 5.4.5 and rusqlite 0.40.2)

## Context

A release build on Windows has no terminal, so nobody sees what it reports. A user who reports a problem needs something to send, and it must not tell what they listen to or who they are.

## Finding

- tauri-plugin-log 2.10.2 (Apache-2.0 OR MIT, MSRV 1.90) writes records of the `log` crate to a file in the log folder of the application (`%LOCALAPPDATA%\<identifier>\logs` on Windows) and replaces the file at a size limit. `Builder::split` gives the logger without the plugin; the plugin itself adds a command that lets the webview write records.
- The texts of errors hold paths (`StorageError`, `ToolError`, `InstallError`), and SQLite puts the path of the database into its message when it cannot open it. A path names the user of the computer and the folders of the music.
- The message of a panic can quote the text that caused it, such as a tag.
- open 5.4.5 (MIT) opens a path with the program of the system; with the feature `shellexecute-on-windows` it asks the Windows shell directly instead of running PowerShell or `explorer.exe`.

## Decision

- `crates/app/src/journal.rs` writes the records and `src-tauri/src/journal.rs` the file. Records of other crates are dropped, because they may hold paths and tags.
- A failure is written as what was tried, the names of the error variants, the code of the system and the result code of SQLite. The text of an error is never written; a development build prints it to the terminal. The one exception is an error of the media controls: souvlaki 0.8.3 keeps the code of the system private and tells it only in the text, which is a message of Windows about the controls themselves.
- A command answers the webview with a code only, so what the library, a cover or the lookup of a track failed with is written where the error becomes that code. A refusal the interface explains, such as a full playlist, is not a failure and is not written.
- An import writes the cause of its first failure of each kind and of the first cover it could not make. A track without its cover is imported all the same.
- Written besides: the version and the system at each start, an import in numbers, and the source file and line of a panic without its message.
- The log is `spotless.log` with one older file, up to 1 MiB each. The application sends it nowhere.
- The settings open the folder of the log in the file manager. The webview gets no path.
- When the log cannot be written, the application runs without it.

## Sources

- https://github.com/tauri-apps/plugins-workspace (tag `log-v2.10.2`, `plugins/log/src/lib.rs`)
- https://github.com/Byron/open-rs
- `rusqlite-0.40.2/src/error.rs`
