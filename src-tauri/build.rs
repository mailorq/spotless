// SPDX-License-Identifier: GPL-3.0-or-later
/// Commands of the application. Listing them makes Tauri check every call against the
/// capabilities, so a command that is not granted there cannot be called at all.
const COMMANDS: &[&str] = &[
    "player_snapshot",
    "player_play_tracks",
    "player_play_list",
    "player_pause",
    "player_resume",
    "player_toggle",
    "player_stop",
    "player_next",
    "player_previous",
    "player_seek",
    "player_set_volume",
    "player_set_repeat",
    "player_set_shuffle",
    "player_enqueue",
    "player_play_next",
    "player_remove",
    "player_move",
    "player_clear",
    "library_tracks",
    "library_albums",
    "library_artists",
    "library_album_tracks",
    "library_artist_tracks",
    "library_search",
    "library_search_tracks",
    "playlist_list",
    "playlist_tracks",
    "playlist_create",
    "playlist_rename",
    "playlist_delete",
    "playlist_add",
    "playlist_remove",
    "playlist_move",
    "library_location",
    "library_suggest",
    "library_choose_folder",
    "library_use",
    "library_retry",
    "import_choose_folder",
    "import_scan",
    "import_start",
    "import_cancel",
    "tools_status",
    "tools_download",
    "tools_pick_archive",
    "tools_cancel",
];

fn main() {
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
