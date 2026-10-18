// SPDX-License-Identifier: GPL-3.0-or-later
use tauri::Url;
use tauri::plugin::{Builder as PluginBuilder, TauriPlugin};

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

pub fn run() {
    tauri::Builder::default()
        .plugin(navigation_guard())
        .run(tauri::generate_context!())
        .expect("failed to start the application");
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
