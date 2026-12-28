# Windows installer

Date verified: 2026-12-25 (installer templates inside `@tauri-apps/cli` 2.12.3; Tauri 2.12.4 source: `path/desktop.rs`)

## Context

The first start suggests a library inside the local application data folder ([library location](library-location.md)). Removing the application must not remove the music, wherever the library lies.

## Finding

- The NSIS uninstaller of Tauri has a box "Delete the application data". With it checked it runs `RmDir /r` on `%APPDATA%\<identifier>` and `%LOCALAPPDATA%\<identifier>`, so a library in the suggested folder goes with them. An update, a passive and a silent removal never check the box.
- The template calls `NSIS_HOOK_PREUNINSTALL` before it reads the state of the box for the deletion and `NSIS_HOOK_POSTUNINSTALL` after it. The state is in the variable `$DeleteAppDataCheckboxState`; assigning a variable that does not exist fails the build of the installer.
- `RMDir /r` of NSIS 3.13 follows a junction and deletes what is in the folder behind it; `RMDir` without `/r` removes a junction whatever its target holds. `rmdir /s` of Windows removes a junction alone, also one deeper in the tree (all three tried on Windows 11).
- `customLanguageFiles` replaces the texts of a language as a whole, the label of the box among them.
- The MSI package of Tauri installs for all users and deletes only the files it installed.
- With the default `webviewInstallMode` both installers download the WebView2 runtime from Microsoft when the system has none. Windows 11 has it.

## Decision

- `src-tauri/windows/hooks.nsh` clears the box before the template looks at it and deletes the files of the application by name: the settings, the kept listening state, the log, the downloaded ffmpeg, the installers of updates and the data of WebView2. The data folder itself goes only when it is empty and no junction. A name that is missing from the list leaves a file behind; it never costs music.
- The folders are deleted with `rmdir` of Windows, so what lies behind a junction stays, as with a data folder that was moved to another drive.
- The label says that the library stays. `src-tauri/windows/English.nsh` holds the texts of Tauri with this one changed.
- The NSIS installer installs for the current user and needs no administrator rights.
- A test pins the version of the Tauri CLI next to the hooks. A new version means reading its template again: the order of the hooks and the deletion, the name of the variable and the list of texts.

## Sources

- https://v2.tauri.app/distribute/windows-installer/
- `@tauri-apps/cli-win32-x64-msvc` 2.12.3, `installer.nsi`, `English.nsh` and `main.wxs` inside `cli.win32-x64-msvc.node`
