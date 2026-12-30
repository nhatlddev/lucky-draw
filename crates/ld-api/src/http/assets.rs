//! Embedded React SPA asset serving with strict cache-busting headers.
//!
//! - `index.html` is served with `no-cache, no-store, must-revalidate` so browsers
//!   always pick up the latest timestamped asset references after a deploy.
//! - Timestamped `/assets/*` bundles are served with `public, max-age=31536000, immutable`
//!   plus an `ETag` fallback.

use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use ld_core::sha256_hex;

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

fn find_asset(path: &str) -> Option<&'static [u8]> {
    WEB_ASSETS.iter().find(|(p, _)| *p == path).map(|(_, b)| *b)
}

pub fn spa_index() -> Response {
    let bytes = find_asset("index.html").expect("index.html embedded by build.rs");
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8")),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-cache, no-store, must-revalidate")),
            (header::PRAGMA, HeaderValue::from_static("no-cache")),
        ],
        bytes,
    )
        .into_response()
}

pub fn web_asset(path: &str, headers: &HeaderMap) -> Response {
    let Some(bytes) = find_asset(&format!("assets/{path}")) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let digest = sha256_hex(&String::from_utf8_lossy(bytes));
    let etag = format!("\"{}\"", &digest[..16]);
    if let Some(inm) = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) {
        if inm.split(',').any(|c| c.trim() == "*" || c.trim() == etag) {
            return (
                StatusCode::NOT_MODIFIED,
                [
                    (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable")),
                    (header::ETAG, HeaderValue::from_str(&etag).unwrap()),
                ],
            )
                .into_response();
        }
    }

    let content_type = if path.ends_with(".js") {
        "text/javascript; charset=utf-8"
    } else if path.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if path.ends_with(".svg") {
        "image/svg+xml"
    } else if path.ends_with(".png") {
        "image/png"
    } else if path.ends_with(".woff2") {
        "font/woff2"
    } else {
        "application/octet-stream"
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable")),
            (header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
            (header::ETAG, HeaderValue::from_str(&etag).unwrap()),
        ],
        bytes,
    )
        .into_response()
}
