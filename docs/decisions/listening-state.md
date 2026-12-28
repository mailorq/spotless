# Listening state across starts

Verified 2026-12-27.

## Decision

- The application opens with the queue, the current track, the position, shuffle and repeat of the last run, paused. The output device is opened only when playback is asked for.
- The state is kept in two files beside `settings.json` in the local application data folder, not in the library database: `listening-queue.json` (the track ids in the user order, the play order, the library they belong to), written when the queue changes, and `listening-place.json` (current entry, position, repeat), written on a change of track, pause or repeat and every five seconds while music plays. A process that ends without warning loses at most that much of the position.
- Both files are written through a temporary file and renamed into place. A stamp ties the place to the queue it was written for; with another stamp the queue starts from its first entry.
- The files are read as untrusted input: at most 16 MiB, a known version, ids that parse, a play order that names every track once. What does not hold up is ignored and the application starts with an empty queue.
- A queue is restored only into the library it was written for.
- One running copy writes the files, the first to lock `listening.lock` beside them; another copy, with another library open, keeps nothing while the first runs.
- A track whose file is gone is skipped by the player, as during playback.
- Which list the queue was started from is kept by the interface with its other choices.
- The uninstaller removes both files and the lock with the settings.
