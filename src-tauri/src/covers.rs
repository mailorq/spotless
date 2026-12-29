// SPDX-License-Identifier: GPL-3.0-or-later
//! Serves covers to the webview and lets the user pick one for a playlist (docs/decisions/covers.md).
use std::sync::Arc;

use spotless_application::App;
use spotless_application::view::{CommandError, PlaylistCard};
use tauri::http::header::{
    ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_TYPE, HeaderValue, X_CONTENT_TYPE_OPTIONS,
};
use tauri::http::{Method, Request, Response, StatusCode};
use tauri::{AppHandle, Manager, Runtime, UriSchemeContext, UriSchemeResponder, WebviewWindow};

use crate::commands::{Core, blocking};
use crate::dialogs;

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
        let app = app.try_state::<Arc<App>>();
        responder.respond(answer(&request, |address| app?.cover(address)));
    });
}

fn answer(
    request: &Request<Vec<u8>>,
    cover: impl FnOnce(&str) -> Option<Vec<u8>>,
) -> Response<Vec<u8>> {
    let image = (request.method() == Method::GET)
        .then(|| cover(request.uri().path()))
        .flatten();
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

/// Asks for a picture file and gives the playlist a cover made from it; `None` when the user
/// closed the dialog. The path of the file stays on this side.
#[tauri::command]
pub async fn playlist_choose_cover(
    app: AppHandle,
    window: WebviewWindow,
    playlist: String,
) -> Result<Option<PlaylistCard>, CommandError> {
    let asked = playlist.clone();
    blocking(&app, CommandError::ImportUnavailable, move |app| {
        app.can_choose_cover(&asked)
    })
    .await?;
    let picked = dialogs::pick(&window, |dialog| {
        dialog
            .add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
            .pick_file()
    })
    .await?;
    let Some(picture) = picked else {
        return Ok(None);
    };
    blocking(&app, CommandError::StorageFailed, move |app| {
        app.choose_cover(&playlist, &picture)
    })
    .await
    .map(Some)
}

/// Takes the cover the user chose away.
#[tauri::command(async)]
pub fn playlist_remove_cover(
    app: Core<'_>,
    playlist: String,
) -> Result<PlaylistCard, CommandError> {
    app.remove_cover(&playlist)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: [u8; 6] = [0xFF, 0xD8, 0xFF, 1, 0xFF, 0xD9];

    fn ask(method: Method, address: &str) -> Response<Vec<u8>> {
        let request = Request::builder().method(method).uri(address);
        answer(&request.body(Vec::new()).unwrap(), |address| {
            (address == "/there").then(|| IMAGE.to_vec())
        })
    }

    #[test]
    fn a_stored_cover_is_answered_and_anything_else_is_not_found() {
        for address in ["cover://localhost/there", "cover://localhost/there?light"] {
            let response = ask(Method::GET, address);
            assert_eq!(response.status(), StatusCode::OK, "{address}");
            assert_eq!(response.body(), &IMAGE);
            assert_eq!(response.headers()[CONTENT_TYPE], "image/jpeg");
            assert_eq!(response.headers()[ACCESS_CONTROL_ALLOW_ORIGIN], "*");
            assert_eq!(response.headers()[X_CONTENT_TYPE_OPTIONS], "nosniff");
        }
        for response in [
            ask(Method::POST, "cover://localhost/there"),
            ask(Method::GET, "cover://localhost/missing"),
        ] {
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            assert_eq!(response.body(), &[0; 0]);
            assert_eq!(response.headers()[CACHE_CONTROL], "no-store");
            assert!(!response.headers().contains_key(ACCESS_CONTROL_ALLOW_ORIGIN));
        }
    }
}
