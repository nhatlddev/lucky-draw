//! Embedded React SPA asset serving with strict cache-busting headers.
//!
//! - `index.html` is served with `no-cache, no-store, must-revalidate` so browsers
//!   always pick up the latest timestamped asset references after a deploy.
//! - Timestamped `/assets/*` bundles are served with `public, max-age=31536000, immutable`
//!   plus an `ETag` fallback.

use std::collections::HashMap;
use std::sync::OnceLock;

use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use ld_core::bytes_to_hex;
use sha2::{Digest, Sha256};

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

fn find_asset(path: &str) -> Option<&'static [u8]> {
    WEB_ASSETS.iter().find(|(p, _)| *p == path).map(|(_, b)| *b)
}

fn asset_etags() -> &'static HashMap<&'static str, String> {
    static ETAGS: OnceLock<HashMap<&'static str, String>> = OnceLock::new();
    ETAGS.get_or_init(|| {
        WEB_ASSETS
            .iter()
            .map(|(path, bytes)| {
                let digest = Sha256::digest(bytes);
                let hex = bytes_to_hex(&digest);
                let tag = if path.ends_with(".gz") {
                    format!("\"{}-gz\"", &hex[..16])
                } else {
                    format!("\"{}\"", &hex[..16])
                };
                (*path, tag)
            })
            .collect()
    })
}

fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            s.split(',').any(|part| {
                let mut segs = part.trim().split(';');
                let enc = segs.next().unwrap_or("").trim();
                enc.eq_ignore_ascii_case("gzip")
                    && !segs.any(|p| p.trim().replace(' ', "").eq_ignore_ascii_case("q=0"))
            })
        })
        .unwrap_or(false)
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
    if path.ends_with(".gz") {
        return StatusCode::NOT_FOUND.into_response();
    }

    let raw_key = format!("assets/{path}");
    let Some(raw_bytes) = find_asset(&raw_key) else {
        return StatusCode::NOT_FOUND.into_response();
    };

    let gz_key = format!("{raw_key}.gz");
    let use_gz = accepts_gzip(headers).then(|| find_asset(&gz_key)).flatten();
    let (served_bytes, etag_key, is_gzip) = match use_gz {
        Some(gz_bytes) => (gz_bytes, gz_key.as_str(), true),
        None => (raw_bytes, raw_key.as_str(), false),
    };
    let etag = asset_etags()
        .get(etag_key)
        .map(String::as_str)
        .unwrap_or("\"0\"");

    if let Some(inm) = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) {
        if inm.split(',').any(|c| c.trim() == "*" || c.trim() == etag) {
            return (
                StatusCode::NOT_MODIFIED,
                [
                    (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable")),
                    (header::VARY, HeaderValue::from_static("Accept-Encoding")),
                    (header::ETAG, HeaderValue::from_str(etag).unwrap()),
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

    let mut resp = (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable")),
            (header::VARY, HeaderValue::from_static("Accept-Encoding")),
            (header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")),
            (header::ETAG, HeaderValue::from_str(etag).unwrap()),
        ],
        served_bytes,
    )
        .into_response();
    if is_gzip {
        resp.headers_mut().insert(
            header::CONTENT_ENCODING,
            HeaderValue::from_static("gzip"),
        );
    }

    resp
}
