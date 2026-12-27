# Security

## Supported versions

Fixes go into the latest release and the `dev` branch. Older builds are not patched.

## Reporting a problem

Report it privately through [a security advisory](https://github.com/mailorq/spotless/security/advisories/new) of this repository. Do not open a public issue for it, and do not attach music files of others.

Describe what an attacker can do, how to reproduce it and the version. There is no promised response time. Once a fix is released, the advisory is published.

## What counts

Spotless reads files the user imports and runs `ffmpeg` and `ffprobe` on them, so these are of interest:

- a file that makes the application read or write outside its library, or run another program;
- a way around the checks of an imported file, the pinned ffmpeg build or its download;
- a way to make the application run an update the project did not sign, or fetch one from elsewhere;
- the installer or uninstaller removing files that are not the application's;
- the window loading content that is not the application's, or a command doing more than the interface offers.

The import checks the structure and integrity of files. It is not an antivirus, and a file that plays in the player can still be harmful to other programs.
