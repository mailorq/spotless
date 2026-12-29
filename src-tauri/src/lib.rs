// SPDX-License-Identifier: GPL-3.0-or-later
// A release has no terminal, so what goes wrong is told to the journal.
#![deny(clippy::print_stderr, clippy::print_stdout)]

mod commands;
mod covers;
mod dialogs;
mod import;
mod journal;
mod location;
mod media_keys;
mod playlists;
mod search;
mod tools;
mod updates;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use spotless_application::listening::{Change, Listening};
use spotless_application::location::{Location, SharedLibrary};
use spotless_application::{slot, view as ipc};
use spotless_audio::{Event, OnEvent, Player, ResolveTrack};
use spotless_core::PlaybackStatus;
use spotless_storage::StorageError;
use tauri::plugin::{Builder as PluginBuilder, TauriPlugin};
use tauri::webview::{PermissionResponse, WebviewWindowBuilder};
use tauri::{AppHandle, Emitter, Manager, Url};

use crate::commands::AppState;
use crate::import::Imports;
use crate::ipc::Snapshot;
use crate::media_keys::MediaKeys;
use crate::tools::Tools;
use crate::updates::Updates;

const DEV_SERVER_PORT: u16 = 1420;

fn is_app_url(url: &Url, dev: bool) -> bool {
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let host = url.host_str();
    match url.scheme() {
        "tauri" => host == Some("localhost") && url.port().is_none(),
        "http" => match host {
            Some("tauri.localhost") => url.port().is_none(),
            Some("127.0.0.1") => dev && url.port() == Some(DEV_SERVER_PORT),
            _ => false,
        },
        _ => false,
    }
}

// Keeps foreign pages from rendering in the privileged webview. It cannot stop the outgoing request:
// WebView2 sends the document request before the navigation is cancelled and the CSP does not restrict
// top-level navigation, so frontend code must never put sensitive data into URLs.
fn navigation_guard<R: tauri::Runtime>() -> TauriPlugin<R> {
    PluginBuilder::new("navigation-guard")
        .on_navigation(|_webview, url| is_app_url(url, cfg!(debug_assertions)))
        .build()
}

fn resolver(library: Arc<SharedLibrary>) -> ResolveTrack {
    Box::new(move |id| {
        let unread = |error: &StorageError| {
            journal::failed("a track to play could not be looked up", error);
        };
        let library = library.opened()?;
        let track = library.track(id).inspect_err(unread).ok()??;
        let path = library.track_path(id).inspect_err(unread).ok()??;
        Some((path, track.audio.container))
    })
}

/// The position to show for `state` in the system overlay. The last reported position belongs
/// to the previous entry until the engine reports one for the new entry.
fn overlay_position(latest: &Snapshot, state: &ipc::State) -> u64 {
    let same_entry =
        latest.state.as_ref().map(|previous| &previous.current) == Some(&state.current);
    match latest.position {
        Some(position) if same_entry => position.position_ms,
        _ => 0,
    }
}

/// Forwards engine events to the webview and the system media overlay, and keeps the latest
/// of each for `player_snapshot`.
fn event_forwarder(
    app: AppHandle,
    snapshot: Arc<Mutex<Snapshot>>,
    media_keys: Option<MediaKeys>,
    library: Arc<SharedLibrary>,
    listening: Listening,
) -> OnEvent {
    Box::new(move |event| {
        let mut latest = snapshot.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = match event {
            Event::State(state) => {
                listening.note(Change::State {
                    repeat: state.repeat.into(),
                    playing: state.status == PlaybackStatus::Playing,
                });
                let state = ipc::state(&state);
                let position = overlay_position(&latest, &state);
                latest.state = Some(state.clone());
                // The media key handler reads the snapshot too; never call into the system
                // media controls while holding it.
                drop(latest);
                if let Some(media_keys) = &media_keys {
                    media_keys.update(
                        &state,
                        Duration::from_millis(position),
                        library.opened().map(Arc::as_ref),
                    );
                }
                app.emit("player://state", state)
            }
            Event::Contents(contents) => {
                listening.note(Change::Contents(contents));
                Ok(())
            }
            Event::Queue(view) => {
                listening.note(Change::Current {
                    cursor: view.cursor,
                    entry: view.current.map(|entry| entry.id),
                });
                let queue = ipc::queue(&view);
                latest.queue = Some(queue.clone());
                app.emit("player://queue", queue)
            }
            Event::Position { position, duration } => {
                let position = ipc::Position {
                    position_ms: ipc::millis(position),
                    duration_ms: duration.map(ipc::millis),
                };
                listening.note(Change::Position {
                    position_ms: position.position_ms,
                    duration_ms: position.duration_ms,
                });
                latest.position = Some(position);
                // The media key handler reads the snapshot too, as for the state event.
                drop(latest);
                if let Some(media_keys) = &media_keys {
                    media_keys.sync_position(Duration::from_millis(position.position_ms));
                }
                app.emit("player://position", position)
            }
        };
    })
}

/// Creates the main window from its configuration with the web view's own capabilities
/// closed: a compromised page gets no permission prompt (microphone, camera, location), no
/// file download and, through the configuration, no file paths from drag and drop.
fn create_main_window(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .ok_or("the main window is not configured")?;
    let window = WebviewWindowBuilder::from_config(app.handle(), config)?
        .on_permission_request(|_, _| PermissionResponse::Deny)
        .on_download(|_, _| false);
    // The header of the page is the top of the window, see `windowFrame` in src/ipc/window.ts.
    #[cfg(windows)]
    let window = window.decorations(false);
    #[cfg(target_os = "macos")]
    let window = window
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true);
    window.build()?;
    Ok(())
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    journal::start(app.handle());
    create_main_window(app)?;
    // The roaming folder is not used: a roaming profile would copy the settings, which name a
    // folder of this computer.
    let data_dir = app
        .path()
        .app_local_data_dir()
        .inspect_err(|error| journal::failed("the local application data folder is unknown", error))
        .ok();
    let location = Location::new(data_dir.as_deref());
    let library = Arc::new(SharedLibrary::default());
    let listening = Listening::start(data_dir.as_deref());
    let snapshot = Arc::new(Mutex::new(Snapshot::default()));
    let media_keys = MediaKeys::create(app.handle());
    let player = Player::start(
        resolver(Arc::clone(&library)),
        event_forwarder(
            app.handle().clone(),
            Arc::clone(&snapshot),
            media_keys,
            Arc::clone(&library),
            listening.clone(),
        ),
    )
    .inspect_err(|error| journal::failed("the player could not be started", error))
    .ok();
    let tools = Tools::new(data_dir.as_deref());
    app.manage(Updates::new(data_dir.as_deref()));
    let opened = location.start();
    let state = AppState::new(
        player,
        library,
        location,
        snapshot,
        Imports::new(),
        tools,
        listening,
    );
    match opened {
        Ok(opened) => {
            // A new state has no library yet, so binding cannot fail.
            let _ = state.bind(opened);
        }
        Err(missing) => state.library.miss(missing),
    }
    app.manage(state);
    let app = app.handle().clone();
    tauri::async_runtime::spawn(async move { tools::look(&app).await });
    Ok(())
}

pub fn run() {
    journal::watch_panics();
    let builder = tauri::Builder::default().plugin(navigation_guard());
    // Its own commands are not granted to the window; updates.rs is the only way to it.
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    let app = builder
        .register_asynchronous_uri_scheme_protocol(covers::SCHEME, covers::serve)
        .setup(setup)
        .invoke_handler(tauri::generate_handler![
            commands::player_snapshot,
            commands::player_play_tracks,
            commands::player_play_list,
            commands::player_pause,
            commands::player_resume,
            commands::player_toggle,
            commands::player_stop,
            commands::player_next,
            commands::player_previous,
            commands::player_seek,
            commands::player_set_volume,
            commands::player_set_repeat,
            commands::player_set_shuffle,
            commands::player_enqueue,
            commands::player_play_next,
            commands::player_remove,
            commands::player_move,
            commands::player_clear,
            commands::library_tracks,
            commands::library_tracks_by_id,
            commands::library_albums,
            commands::library_artists,
            commands::library_album_tracks,
            commands::library_artist_tracks,
            commands::library_groups,
            commands::library_group_tracks,
            commands::library_track_details,
            search::library_search,
            search::library_search_tracks,
            playlists::playlist_list,
            playlists::playlist_tracks,
            playlists::playlist_create,
            playlists::playlist_rename,
            playlists::playlist_delete,
            playlists::playlist_add,
            playlists::playlist_remove,
            playlists::playlist_move,
            covers::playlist_choose_cover,
            covers::playlist_remove_cover,
            location::library_location,
            location::library_suggest,
            location::library_choose_folder,
            location::library_use,
            location::library_retry,
            import::import_choose_folder,
            import::import_scan,
            import::import_start,
            import::import_cancel,
            tools::tools_status,
            tools::tools_download,
            tools::tools_pick_archive,
            tools::tools_cancel,
            updates::update_check,
            updates::update_install,
            updates::update_cancel,
            updates::update_open_page,
            journal::log_open_folder,
        ])
        .build(tauri::generate_context!())
        .expect("failed to start the application");
    app.run(|handle, event| {
        if matches!(event, tauri::RunEvent::Exit)
            && let Some(state) = handle.try_state::<AppState>()
        {
            state.shutdown();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed(url: &str, dev: bool) -> bool {
        is_app_url(&Url::parse(url).unwrap(), dev)
    }

    #[test]
    fn allows_the_bundled_app_origins() {
        for dev in [false, true] {
            assert!(allowed("tauri://localhost/index.html", dev));
            assert!(allowed("http://tauri.localhost/", dev));
            assert!(allowed("http://tauri.localhost/assets/index.js", dev));
        }
    }

    #[test]
    fn rejects_foreign_and_malformed_origins() {
        for dev in [false, true] {
            assert!(!allowed("https://example.com/", dev));
            assert!(!allowed("https://tauri.localhost/", dev));
            assert!(!allowed("http://tauri.localhost:8765/", dev));
            assert!(!allowed("http://tauri.localhost.evil.example/", dev));
            assert!(!allowed("http://user@127.0.0.1:8765/", dev));
            assert!(!allowed("tauri://evil.example/", dev));
            assert!(!allowed("tauri://localhost:81/", dev));
            assert!(!allowed("http://user:pass@tauri.localhost/", dev));
            assert!(!allowed("http://127.0.0.1:8765@tauri.localhost/", dev));
            assert!(!allowed("http://cover.localhost/x", dev));
            assert!(!allowed("cover://localhost/x", dev));
            assert!(!allowed("about:blank", dev));
            assert!(!allowed("about:srcdoc", dev));
            assert!(!allowed("file:///C:/Windows/win.ini", dev));
            assert!(!allowed("data:text/html,x", dev));
            assert!(!allowed("blob:http://tauri.localhost/1", dev));
            assert!(!allowed("javascript:alert(1)", dev));
        }
    }

    #[test]
    fn shutdown_writes_the_log_into_the_database_and_stops_the_player() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        let library = spotless_storage::Library::create(&root).unwrap();
        library.create_playlist("Mix", &[]).unwrap();
        let wal =
            || std::fs::metadata(root.join("library.db-wal")).map_or(0, |metadata| metadata.len());
        assert!(wal() > 0, "the commit is still in the log");

        let player = Player::start(Box::new(|_| None), Box::new(|_| {})).unwrap();
        let state = AppState::new(
            Some(player),
            Arc::new(SharedLibrary::default()),
            Location::new(None),
            Arc::new(Mutex::new(Snapshot::default())),
            Imports::new(),
            Tools::new(None),
            Listening::start(None),
        );
        state.bind(library).unwrap();
        assert_eq!(state.send(spotless_audio::Command::Pause), Ok(()));
        state.shutdown();
        assert_eq!(wal(), 0);
        assert_eq!(
            state.send(spotless_audio::Command::Pause),
            Err(crate::ipc::CommandError::PlayerUnavailable)
        );
        state.shutdown();
    }

    #[test]
    fn shutdown_cancels_the_download_of_an_update() {
        let state = AppState::new(
            None,
            Arc::new(SharedLibrary::default()),
            Location::new(None),
            Arc::new(Mutex::new(Snapshot::default())),
            Imports::new(),
            Tools::new(None),
            Listening::start(None),
        );
        let download = state.updating.begin().unwrap();
        state.shutdown();
        assert!(download.cancel.is_cancelled());
    }

    #[test]
    fn the_overlay_position_restarts_with_a_new_entry() {
        let entry = |id: u64| ipc::Entry {
            entry_id: id,
            track_id: format!("t{id}"),
        };
        let state = |current: Option<ipc::Entry>| ipc::State {
            status: ipc::Status::Playing,
            current,
            duration_ms: Some(1_000),
            volume: 0.5,
            repeat: ipc::Repeat::Off,
            shuffle: false,
            error: None,
        };
        let latest = Snapshot {
            state: Some(state(Some(entry(1)))),
            queue: None,
            position: Some(ipc::Position {
                position_ms: 700,
                duration_ms: Some(1_000),
            }),
        };
        assert_eq!(overlay_position(&latest, &state(Some(entry(1)))), 700);
        assert_eq!(overlay_position(&latest, &state(Some(entry(2)))), 0);
        assert_eq!(overlay_position(&latest, &state(None)), 0);
        assert_eq!(
            overlay_position(&Snapshot::default(), &state(Some(entry(1)))),
            0
        );
    }

    #[test]
    fn dev_server_is_allowed_only_when_dev_is_set() {
        assert!(allowed("http://127.0.0.1:1420/", true));
        assert!(!allowed("http://127.0.0.1:1420/", false));
        assert!(!allowed("http://127.0.0.1:1421/", true));
        assert!(!allowed("http://localhost:1420/", true));
        assert!(!allowed("https://127.0.0.1:1420/", true));
    }
}
