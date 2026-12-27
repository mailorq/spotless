<p align="center">
  <img src="assets/app-icon.svg" width="112" alt="">
</p>

<h1 align="center">Spotless</h1>

<p align="center">
  A desktop player for the music files you already own.<br>
  It works without a network, has no accounts and sends nothing about you anywhere.
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-2f6f4f"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-2b5797">
  <a href="https://github.com/mailorq/spotless/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/mailorq/spotless/actions/workflows/ci.yml/badge.svg?branch=main"></a>
</p>

<p align="center">
  <a href="docs/user-guide.md">User guide</a> |
  <a href="https://github.com/mailorq/spotless/releases">Releases</a> |
  <a href="CONTRIBUTING.md">Contributing</a> |
  <a href="docs/README.md">Documentation</a>
</p>

![The albums of a library with the queue and the player](docs/screenshots/library.webp)

## Features

- **Your files, your library.** Import folders of MP3, FLAC, Ogg, WAV, MP4/M4A and Matroska files. Every file is checked before it enters, and the files in your folder are only read.
- **The sound as it is.** By default the audio stays exactly as it is in the file. Converting to MP3 is a choice you make, with the loss stated.
- **Albums, artists, playlists.** A wall of covers, playlists you reorder by dragging, and covers from the files or your own pictures.
- **Search as you type.** Tracks, albums, artists and playlists. Case, accents and word order do not matter.
- **A queue you can see.** Play next, add to queue, shuffle and repeat.
- **Easy to live with.** Light and dark themes, colours taken from the cover, panels you can resize, and every action from the keyboard.
- **Media keys and the system player** on Windows.
- **Updates when you choose.** Spotless says when a newer release is out; nothing is downloaded until you click.

<table>
  <tr>
    <td width="50%"><img alt="An album with its cover and tracks" src="docs/screenshots/album.webp"></td>
    <td width="50%"><img alt="A playlist in the light theme" src="docs/screenshots/playlist.webp"></td>
  </tr>
  <tr>
    <td><img alt="Search results with albums, artists and tracks" src="docs/screenshots/search.webp"></td>
    <td><img alt="The preview of a folder before the import" src="docs/screenshots/import.webp"></td>
  </tr>
</table>

The screenshots show a demo library of invented music.

## Get Spotless

Windows packages are published on the [Releases](https://github.com/mailorq/spotless/releases) page. They are not code-signed, so Windows SmartScreen warns before the first start; each release lists SHA-256 sums. Until there is a release, [build from source](docs/development.md).

Linux and macOS build from source, but a release build cannot import there yet, because there is no ffmpeg build for them that the application can fetch.

## First steps

1. Start Spotless and choose the folder for your library.
2. On the first import it offers to download FFmpeg, which it needs to check and copy files. The download happens only when you click Download; you can also pick the same archive from disk.
3. Press **Import a folder** and choose your music.
4. Open an album and press Play.

The [user guide](docs/user-guide.md) covers importing, playlists, the queue, keyboard shortcuts, where your files are and what to do when something fails.

## What Spotless does not do

It brings no music and downloads none. It does not stream, read the lists of streaming services, look up metadata online or circumvent digital rights management, and it has no accounts, telemetry or server. Its code goes to the network for two things, both to GitHub: it asks at start whether a newer release is out, which you can turn off, and it downloads what you click, an update or FFmpeg. GitHub sees your IP address; nothing else about you is sent. The operating system's web component (WebView2 on Windows, WebKit elsewhere) is outside the project's control.

Other places to bring audio from can be written as separate [track sources](docs/extending.md); none are part of this repository.

## Help

- Something does not work: [open an issue](https://github.com/mailorq/spotless/issues). The settings of the application open the folder of its log, which holds no names of files, folders or tracks.
- A security problem: see [SECURITY.md](SECURITY.md), and do not open a public issue.
- Fixes, tests and documentation are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Copyright (C) 2026 The Spotless contributors.

This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version. It comes without any warranty. See [LICENSE](LICENSE) and [DISCLAIMER.md](DISCLAIMER.md). FFmpeg is a separate program with its own license.
