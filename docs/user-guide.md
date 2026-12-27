# User guide

- [Install](#install)
- [First start](#first-start)
- [FFmpeg](#ffmpeg)
- [Import music](#import-music)
- [Browse and play](#browse-and-play)
- [Playlists](#playlists)
- [Search](#search)
- [Settings](#settings)
- [Updates](#updates)
- [Keyboard](#keyboard)
- [Your files and uninstalling](#your-files-and-uninstalling)
- [When something fails](#when-something-fails)

## Install

The Windows packages are on the [Releases](https://github.com/mailorq/spotless/releases) page.

- The `.exe` installer works for the current user and needs no administrator rights.
- The `.msi` package installs for all users and needs them.

The packages are not code-signed, so SmartScreen warns before the first start. Each release lists SHA-256 sums in `SHA256SUMS.txt`; they detect a damaged download, but they are not a signature. Windows 11 has the WebView2 runtime the window needs. Where it is missing, the installer downloads it from Microsoft.

## First start

Spotless asks for the folder of your library before it creates anything. The library holds the database, a copy of every imported track and the covers, so choose a disk with room. A library on a network drive is refused, and cloud-synchronized folders are not supported.

A folder that already holds a library is opened as it is.

## FFmpeg

Spotless checks and copies music with `ffmpeg` and `ffprobe`. They are not part of the installer. On the first import the application offers to download a pinned build of them from GitHub (about 79 MB, about 155 MB on disk, LGPL), and only when you click Download. GitHub sees your IP address; nothing else about you is sent.

Without a network or behind a proxy, fetch the archive another way and choose it from disk. The dialog shows its address, and only that exact archive is accepted.

![The dialog that offers to download FFmpeg](screenshots/ffmpeg.webp)

## Import music

Press **Import a folder** and choose a folder. Spotless looks through it and its subfolders, shows what it found and waits for you to start. Your files are only read.

- Supported: MP3, FLAC, Ogg (Vorbis or Opus), WAV, MP4/M4A (AAC or ALAC) and Matroska.
- **Keep the original** stores the audio as it is in the file. A format the player cannot decode, such as Opus, becomes MP3, and the report names these files.
- **Convert to MP3** takes less space and loses quality, which cannot be restored.
- **Make a playlist from this folder** keeps the order of the files.

![The preview of a folder before the import](screenshots/import.webp)

A file is refused when it is not what it says, is cut off, does not decode, or has other streams besides audio and cover art. The report gives the reason for each. Files with the same content are stored once. Importing a folder again picks up tags you changed.

Titles, artists and albums come from the tags of the files. A missing title is replaced by the file name, a missing artist is shown as unknown, and nothing is looked up online.

## Browse and play

The library on the left lists **Albums**, **All tracks**, your playlists, albums and artists, and the application opens on the wall of albums. Open an album or artist, then press Play or double-click a track. Play builds the queue anew each time, and with shuffle on it starts at a random track.

Right-click a track, or press `Shift+F10`, for **Play next**, **Add to queue**, **Add to playlist**, **Go to album** and **Track details**. Track details shows the real codec and bit rate of the stored copy.

Spotless opens where you left off: the queue, the track and the position, paused. It keeps them every few seconds, so a crash or a shutdown loses little.

The queue on the right shows what plays and what comes next. The player bar at the bottom has shuffle, repeat, the position and the volume. On Windows the media keys and the system media overlay control Spotless.

Drag the dividers to resize the library, the open list and the queue. A double click on a divider restores its width.

## Playlists

Create a playlist with the **+** button of the library, or add selected tracks to a new one. Reorder by dragging, or with `Alt` and the arrow keys. A track can be in any number of playlists and is stored once. A playlist shows the cover of its first track until you choose a PNG, JPEG or WebP picture for it. Deleting a playlist keeps its tracks in the library.

A playlist holds up to 100,000 tracks.

![A playlist in the light theme](screenshots/playlist.webp)

## Search

Type in the field at the top, or press `Ctrl+F`. The search finds tracks, albums, artists and playlists while you type. Case, accents and quotation marks do not matter, and the words can be in any order.

![Search results](screenshots/search.webp)

## Settings

- **Theme**: system, light or dark.
- **Library**: move to another folder. Spotless restarts and opens it; the old library stays where it is.
- **Import**: the storage format the import dialog starts with.
- **Updates**: whether to look for a newer release at start, and a button to look now.
- **Troubleshooting**: open the folder of the log.

## Updates

When it starts, Spotless asks GitHub whether a newer release is out and shows a notice if there is one. Nothing is downloaded until you choose **Update**. Spotless checks that the setup carries the signature of the project, closes, installs it and starts again. Close other Spotless windows first. Your library, settings, queue and position are kept, and the installer is removed at the next start.

The `.msi` package and builds from source show the page of the release instead. The question at start can be turned off under **Settings**.

## Keyboard

| Keys | Action |
|---|---|
| `Space` | Play or pause |
| `Ctrl` + left or right arrow | Previous or next track |
| `Ctrl+F` | Search |
| `Enter` | Play the selected track, or open the selected album |
| Arrow keys, `Home`, `End` | Move through a list or the wall |
| `Shift` + arrow keys, `Ctrl+Space`, `Ctrl+A` | Select several tracks, add or drop one, select all |
| `Shift+F10` or the menu key | More actions |
| `Alt` + up or down arrow, `Delete` | In a playlist: move tracks, take them out |
| `F2`, `Delete` | On a playlist in the library: rename, delete |
| `Escape` | Close a menu or dialog, clear a selection |

A divider with focus moves with the left and right arrows (`Shift` for larger steps), goes to its limits with `Home` and `End` and restores its width with `Delete`.

## Your files and uninstalling

| What | Where |
|---|---|
| Library: database, music, covers | the folder chosen at the first start; the suggestion is `%LOCALAPPDATA%\dev.spotless.player\library` |
| Location of the library | `%LOCALAPPDATA%\dev.spotless.player\settings.json` |
| The queue and the position in it | `%LOCALAPPDATA%\dev.spotless.player\listening-queue.json` and `listening-place.json` |
| ffmpeg and ffprobe | `%LOCALAPPDATA%\dev.spotless.player\tools` |
| Log | `%LOCALAPPDATA%\dev.spotless.player\logs` |
| Installer of an update, until the next start | `%LOCALAPPDATA%\dev.spotless.player\update` |
| Volume, theme and other choices of the interface | `%LOCALAPPDATA%\dev.spotless.player\EBWebView` |

Removing Spotless never removes the library. Everything else in the table goes only when the box in the uninstaller is checked; the `.msi` package leaves it all. To get rid of the music too, delete the library folder yourself. An application installed again opens the library in the suggested folder at once; a library in another folder has to be chosen again if the settings were deleted.

## When something fails

| Message or symptom | What to do |
|---|---|
| The library is open in another Spotless window | Close the other window and try again. |
| There is no library in its folder any more | Reconnect the drive, or choose the folder where the library is now. |
| The database of the library is damaged | Your files are not changed. Choose another folder for a new library and import again. |
| The library was written by a newer version | Update Spotless. |
| A file was refused | The import report gives the reason. |
| No audio output device | Connect or enable a device, then press Play again. |

If it is none of these, [open an issue](https://github.com/mailorq/spotless/issues) and attach the log.
