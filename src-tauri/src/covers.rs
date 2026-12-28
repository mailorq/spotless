// SPDX-License-Identifier: GPL-3.0-or-later
//! Serves covers to the webview and lets the user pick one for a playlist (docs/decisions/covers.md).
use std::sync::Arc;

use spotless_core::{ContentHash, PlaylistId};
use spotless_import::choose_playlist_cover;
use spotless_storage::{CoverSize, Library};
use tauri::http::header::{
    ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_TYPE, HeaderValue, X_CONTENT_TYPE_OPTIONS,
};
use tauri::http::{Method, Request, Response, StatusCode};
use tauri::{
    AppHandle, Manager, Runtime, State, UriSchemeContext, UriSchemeResponder, WebviewWindow,
};

use crate::commands::{AppState, library};
use crate::dialogs;
use crate::import::checker;
use crate::ipc::{self, CommandError, PlaylistCard};

/// The scheme of the addresses `convertFileSrc(name, "cover")` makes.
pub const SCHEME: &str = "cover";

/// Answers a request for a cover, away from the thread of the window.
pub fn serve<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let app = context.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.try_state::<AppState>();
        let library = state.as_ref().and_then(|state| state.library.opened());
        responder.respond(answer(library.map(Arc::as_ref), &request));
    });
}

fn answer(library: Option<&Library>, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
    let image = library
        .filter(|_| request.method() == Method::GET)
        .zip(requested(request.uri().path()))
        .and_then(|(library, (cover, size))| library.read_cover(&cover, size));
    let mut response = Response::new(Vec::new());
    let headers = response.headers_mut();
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if let Some(image) = image {
        // The name is the hash of the picture, so what it stands for never changes.
        let forever = HeaderValue::from_static("max-age=31536000, immutable");
        headers.insert(CACHE_CONTROL, forever);
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
        // The page reads the colours of a cover, and the scheme is another origin to it. Only this
        // web view can ask the scheme, and it shows no page but the one of the application.
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
        *response.body_mut() = image;
    } else {
        headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
        *response.status_mut() = StatusCode::NOT_FOUND;
    }
    response
}

/// Reads `/<hash>` and `/<hash>-small`. Nothing else names a file, so no path of the webview
/// ever reaches the file system.
fn requested(path: &str) -> Option<(ContentHash, CoverSize)> {
    let name = path.strip_prefix('/')?;
    let (hash, size) = match name.strip_suffix("-small") {
        Some(hash) => (hash, CoverSize::Small),
        None => (name, CoverSize::Full),
    };
    Some((hash.parse().ok()?, size))
}

/// Asks for a picture file and gives the playlist a cover made from it; `None` when the user
/// closed the dialog. The path of the file stays on this side.
#[tauri::command]
pub async fn playlist_choose_cover(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppState>,
    playlist: String,
) -> Result<Option<PlaylistCard>, CommandError> {
    let playlist: PlaylistId = playlist.parse().map_err(|_| CommandError::InvalidInput)?;
    let library = Arc::clone(state.library.get()?);
    let ingest = checker(&app, &state).await?;
    let picked = dialogs::pick(&window, |dialog| {
        dialog
            .add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
            .pick_file()
    })
    .await?;
    let Some(source) = picked else {
        return Ok(None);
    };
    // The window asks for one cover at a time; only one that was loaded again can ask for more.
    let running = state
        .imports
        .cover
        .begin()
        .ok_or(CommandError::ImportRunning)?;
    let chosen = tauri::async_runtime::spawn_blocking(move || {
        choose_playlist_cover(playlist, &source, &ingest, &library, &running.cancel)
            .map_err(|error| ipc::cover_error(&error, &source))
    })
    .await
    .map_err(|_| CommandError::StorageFailed)?;
    if chosen == Err(CommandError::ImportUnavailable) {
        state.imports.drop_tools();
    }
    Ok(Some(ipc::playlist_card(&chosen?)))
}

/// Takes the cover the user chose away. Runs on the async runtime, like `playlist_list`.
#[tauri::command(async)]
pub fn playlist_remove_cover(
    state: State<'_, AppState>,
    playlist: String,
) -> Result<PlaylistCard, CommandError> {
    let playlist: PlaylistId = playlist.parse().map_err(|_| CommandError::InvalidInput)?;
    let playlist = library(&state)?
        .set_playlist_cover(playlist, None)
        .map_err(|error| ipc::playlist_error(&error))?;
    Ok(ipc::playlist_card(&playlist))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn only_the_name_of_a_cover_is_a_valid_address() {
        let hash = ContentHash::from_bytes([0xab; 32]);
        let name = hash.to_hex();
        assert_eq!(
            requested(&format!("/{name}")),
            Some((hash, CoverSize::Full))
        );
        assert_eq!(
            requested(&format!("/{name}-small")),
            Some((hash, CoverSize::Small))
        );
        for bad in [
            String::new(),
            "/".into(),
            name.clone(),
            format!("//{name}"),
            format!("/{name}/"),
            format!("/{name}.jpg"),
            format!("/{name}-small-small"),
            format!("/{}", name.to_uppercase()),
            format!("/{}", &name[1..]),
            format!("/{name}0"),
            format!("/../covers/{name}"),
            format!("/%2e%2e%2fcovers%2f{name}"),
            "/..%5c..%5clibrary.db".into(),
            "/C:/Windows/win.ini".into(),
            format!("/{}", "a".repeat(100_000)),
        ] {
            let shown: String = bad.chars().take(90).collect();
            assert_eq!(requested(&bad), None, "{shown}");
        }
    }

    #[test]
    fn a_stored_cover_is_answered_and_anything_else_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::create(dir.path().join("library")).unwrap();
        let cover = ContentHash::from_bytes([7; 32]);
        let [full_image, small_image] =
            [1, 2].map(|content| [0xFF, 0xD8, 0xFF, content, 0xFF, 0xD9]);
        let [full, small] = ["full", "small"].map(|name| dir.path().join(name));
        fs::write(&full, full_image).unwrap();
        fs::write(&small, small_image).unwrap();
        library.add_cover(&cover, &full, &small).unwrap();
        let ask = |library, method: Method, address: String| {
            let request = Request::builder().method(method).uri(address);
            answer(library, &request.body(Vec::new()).unwrap())
        };
        let address = |suffix: &str| format!("cover://localhost/{}{suffix}", cover.to_hex());

        for (suffix, image) in [
            ("", full_image),
            ("-small", small_image),
            ("?v=1", full_image),
        ] {
            let response = ask(Some(&library), Method::GET, address(suffix));
            assert_eq!(response.status(), StatusCode::OK, "{suffix}");
            assert_eq!(response.body(), &image);
            assert_eq!(response.headers()[CONTENT_TYPE], "image/jpeg");
            assert_eq!(response.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], "*");
            assert_eq!(response.headers()[X_CONTENT_TYPE_OPTIONS], "nosniff");
        }
        let missing = ContentHash::from_bytes([8; 32]).to_hex();
        let damaged = library.cover_file(&cover, CoverSize::Small).unwrap();
        fs::write(damaged, "").unwrap();
        for response in [
            ask(None, Method::GET, address("")),
            ask(Some(&library), Method::POST, address("")),
            ask(Some(&library), Method::GET, address(".jpg")),
            ask(Some(&library), Method::GET, address("-small")),
            ask(
                Some(&library),
                Method::GET,
                format!("cover://localhost/{missing}"),
            ),
        ] {
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            assert_eq!(response.body(), &[0; 0]);
            assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
            assert!(!response.headers().contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));
        }
    }
}
