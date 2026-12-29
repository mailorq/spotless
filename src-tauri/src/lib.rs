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
mod shell;
mod tools;
mod updates;

use std::sync::Arc;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};

use spotless_application::App;
use tauri::plugin::{Builder as PluginBuilder, TauriPlugin};
use tauri::webview::{PermissionResponse, WebviewWindowBuilder};
use tauri::{Manager, Url};

use crate::shell::Window;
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
    let window = window.build()?;
    #[cfg(windows)]
    rest_while_minimized(&window);
    Ok(())
}

/// Hides the web view while the window is minimised, as it goes on drawing by itself.
#[cfg(windows)]
fn rest_while_minimized(window: &tauri::WebviewWindow) {
    let webview: tauri::Webview = AsRef::<tauri::Webview>::as_ref(window).clone();
    let resting = AtomicBool::new(false);
    window.on_window_event(move |event| {
        if !matches!(event, tauri::WindowEvent::Resized(_)) {
            return;
        }
        let minimized = webview.window().is_minimized().unwrap_or(false);
        if resting.swap(minimized, Ordering::Relaxed) != minimized {
            // Fails only for a window that is gone.
            let _ = if minimized {
                webview.hide()
            } else {
                webview.show()
            };
        }
    });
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
    app.manage(Updates::new(data_dir.as_deref()));
    let app = app.handle();
    app.manage(App::start(
        data_dir.as_deref(),
        Arc::new(Window(app.clone())),
        media_keys::attach(app),
    ));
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
            commands::library_search,
            commands::library_search_tracks,
            commands::playlist_list,
            commands::playlist_tracks,
            commands::playlist_create,
            commands::playlist_rename,
            commands::playlist_delete,
            commands::playlist_add,
            commands::playlist_remove,
            commands::playlist_move,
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
            && let Some(app) = handle.try_state::<Arc<App>>()
        {
            // The event loop ends the process without running destructors.
            app.shutdown();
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
    fn dev_server_is_allowed_only_when_dev_is_set() {
        assert!(allowed("http://127.0.0.1:1420/", true));
        assert!(!allowed("http://127.0.0.1:1420/", false));
        assert!(!allowed("http://127.0.0.1:1421/", true));
        assert!(!allowed("http://localhost:1420/", true));
        assert!(!allowed("https://127.0.0.1:1420/", true));
    }
}
