# 0008 Library lock and single application instance

Date verified: 2026-10-19 (doc.rust-lang.org, learn.microsoft.com, crates.io API, v2.tauri.app, rustsec.org)

## Finding

- `std::fs::File::lock`, `try_lock` and `unlock` are stable since Rust 1.89.0. `try_lock` uses `LockFileEx` with `LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY` on Windows and `flock(LOCK_EX | LOCK_NB)` on Unix, returns `TryLockError::WouldBlock` when another handle holds the lock, and the lock is released when the handle (and its duplicates) is closed.
- `LockFileEx` locks deny other processes read and write access to the locked region. After a process terminates, the release of its locks depends on available system resources, so a restart right after a crash may briefly find the library locked.
- std opens files with `FILE_SHARE_DELETE` by default on Windows, so a held lock file could be deleted, after which a second process creates a new file and locks it. Opening the lock file without `FILE_SHARE_DELETE` prevents deletion and renaming while it is held.
- On Unix an unlinked lock file cannot be detected by the next opener. The flock(2) manual does not mention directory descriptors; std documents that `try_lock` on a file not opened for writing may or may not return an error, and on Linux NFS an exclusive lock requires a file opened for writing. Locking the read-only directory descriptor therefore works on local Linux and macOS filesystems and fails closed with an I/O error on NFS, which is consistent with network filesystems being unsupported. The test suite exercises it on the Linux and macOS CI runners.
- tauri-plugin-single-instance 2.5.4 requires tauri ^2.12 and Rust 1.90, has no JavaScript API and must be registered before other plugins. On Linux it uses D-Bus through zbus 5.
- RustSec advisories RUSTSEC-2026-0370, RUSTSEC-2026-0371 and RUSTSEC-2026-0372 (reported 2026-10-16, issued 2026-10-17) mark `zvariant`, `zbus_names` and `zvariant_derive` as unmaintained because they were merged into zbus 6.0.0 (released 2026-10-16). They are informational notices without patched versions, not vulnerabilities, and reach the plugin through zbus 5 on Linux only. As of 2026-10-19 no release of the plugin (2.5.4, 3.0.0 alphas) depends on zbus 6.

## Decision

- While a library is open the storage layer holds an exclusive lock: on Windows on a dedicated `library.lock` file opened without `FILE_SHARE_DELETE`, on Unix on the library directory itself. A second process (another instance, or a development build next to a release build) gets `LibraryLocked`. The database and pool files are never locked this way, because Windows locks are mandatory.
- The single-instance plugin is not used. Data safety does not depend on it, and adding it requires ignoring three advisories. The library lock is the authoritative guard against a second instance; a plugin release built on zbus 6 can be adopted, registered before the other plugins.
- A second window that finds the library locked starts without a library and the track list says that the library is open in another Spotless window (`libraryLocked`); a library written by a newer version is reported separately (`libraryTooNew`), and so is a database that is damaged, or gone while the tracks are still there (`libraryDamaged`); any other failure is `libraryUnavailable`.

## Sources

- https://doc.rust-lang.org/1.93.1/std/fs/struct.File.html
- https://doc.rust-lang.org/std/os/windows/fs/trait.OpenOptionsExt.html
- https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-lockfileex
- https://man7.org/linux/man-pages/man2/flock.2.html
- https://raw.githubusercontent.com/rust-lang/rust/master/RELEASES.md
- https://crates.io/api/v1/crates/tauri-plugin-single-instance/2.5.4/dependencies
- https://v2.tauri.app/plugin/single-instance/
- https://rustsec.org/advisories/RUSTSEC-2026-0370.html
- https://rustsec.org/advisories/RUSTSEC-2026-0371.html
- https://rustsec.org/advisories/RUSTSEC-2026-0372.html
