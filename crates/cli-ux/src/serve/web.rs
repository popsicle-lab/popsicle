//! The web UI (`ui/dist`, embedded at build time) served at non-`/v1` paths.
//! Static files carry no workspace data; the page reads its token from the URL
//! fragment and calls the API with it.

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

#[cfg(popsicle_web_ui)]
static DIST: include_dir::Dir<'static> =
    include_dir::include_dir!("$CARGO_MANIFEST_DIR/../../ui/dist");

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "json" => "application/json",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// `path` of the UI, or `index.html` for client-side routes.
pub fn serve(path: &str) -> Response {
    let rel = path.trim_start_matches('/');
    #[cfg(popsicle_web_ui)]
    {
        let file = DIST
            .get_file(rel)
            .filter(|_| !rel.is_empty())
            .or_else(|| DIST.get_file("index.html"));
        if let Some(f) = file {
            let name = f.path().to_string_lossy().into_owned();
            // The build puts a hash of the content into these names; the page
            // itself names the current ones.
            let keep = match name.starts_with("assets/") {
                true => "public, max-age=31536000, immutable",
                false => "no-cache",
            };
            return (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, content_type(&name)),
                    (header::CACHE_CONTROL, keep),
                ],
                f.contents(),
            )
                .into_response();
        }
    }
    let _ = rel;
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, content_type("index.html"))],
        "<!doctype html><meta charset=utf-8><title>popsicle</title><body style=\"font-family:sans-serif;padding:2rem\">\
         <h1>popsicle API is running</h1><p>This binary was built without the web UI. Build it with \
         <code>(cd ui &amp;&amp; npm ci &amp;&amp; npm run build)</code>, then rebuild popsicle.</p>",
    )
        .into_response()
}
