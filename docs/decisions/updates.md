# Updates from releases

Verified 2026-12-27.

## Decision

- The interface asks for a newer release when the application starts, unless the user turned that off, and on request in Settings. Nothing is downloaded or installed without a click.
- tauri-plugin-updater 2.14.1 (Apache-2.0 OR MIT, Rust 1.90) reads the manifest, verifies the signature and runs the installer. It is a dependency of the Windows build only, without the system proxy. Its commands are not granted to the window; the application has its own, which take no link and no version.
- The manifest is `latest.json` of the newest full release: `https://github.com/mailorq/spotless/releases/latest/download/latest.json`. A draft and a pre-release are not the latest release.
- Requests go only to `github.com` and `release-assets.githubusercontent.com` over HTTPS, redirects included. The setup must come from the downloads of this project.
- The setup is signed with the key of the project, together with its version (`requireSignedVersion`). A file without a matching signature, or an older setup announced as a newer version, is not run.
- `pubkey` in `tauri.conf.json` is the public half of that key. While it is empty, and in a copy that the NSIS setup did not install, the application only offers to open the page of the release.
- The download of the setup is held in memory and is refused above 200 MiB. The plugin reads the manifest whole; only the 20 s time limit of the check bounds it.
- The installer runs in passive mode with `/UPDATE`: no uninstaller runs, and the data of the application and the library are not touched. The queue and the position are written before the application ends.
- An update does not start while an import or an ffmpeg download runs. The installer closes every running copy, so it also does not start beside another one: each copy holds `running.lock` in the data folder shared, and the update needs it alone. Closing the window cancels a download that runs.
- The plugin saves the installer in the default temporary folder and leaves it there. The application points that default at `update` in its data folder and empties the folder at the next start of a copy that runs alone. The uninstaller removes it too.
- An update writes the new files over the old ones. A release that stops shipping a file has to remove it in `src-tauri/windows/hooks.nsh`.
- Linux and macOS builds do not look for releases and show no settings for it: they have no package that could update itself.

## Signing

The private key stays with the maintainer and is never stored in the repository or in CI. The release workflow publishes nothing that depends on it; the signature and the manifest are added to the draft release by hand (docs/development.md).

## Sources

- https://v2.tauri.app/plugin/updater/
- https://crates.io/api/v1/crates/tauri-plugin-updater/2.14.1
- https://github.com/tauri-apps/plugins-workspace/tree/updater-v2.14.1/plugins/updater
- https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases
