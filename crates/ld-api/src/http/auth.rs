//! Auth extraction helpers for Admin cookie/Bearer token and MC session PIN.

use axum::http::{header, HeaderMap};
use ld_store::AuthSessionRecord;

use crate::application::auth::COOKIE_NAME;
use crate::error::ApiError;
use crate::http::router::AppState;

pub fn extract_token(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(token) = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer ")) {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }

    if let Some(cookie_hdr) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
        for part in cookie_hdr.split(';') {
            let kv = part.trim();
            if let Some(val) = kv.strip_prefix(&format!("{COOKIE_NAME}=")) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }

    None
}

pub async fn require_admin(state: &AppState, headers: &HeaderMap) -> Result<AuthSessionRecord, ApiError> {
    let token = extract_token(headers)
        .ok_or_else(|| ApiError::unauthorized("UNAUTHORIZED", "Admin login is required."))?;
    state
        .auth
        .verify_token(&token)
        .await?
        .ok_or_else(|| ApiError::unauthorized("UNAUTHORIZED", "Session has expired."))
}

/// Authorizes an MC call either via an authenticated Admin session OR a matching `X-MC-Pin` header.
pub async fn require_mc_or_admin(
    state: &AppState,
    headers: &HeaderMap,
    session_id: i64,
    query_pin: Option<&str>,
) -> Result<String, ApiError> {
    if let Some(token) = extract_token(headers) {
        if let Some(admin) = state.auth.verify_token(&token).await? {
            return Ok(admin.username);
        }
    }

    let pin = headers
        .get("x-mc-pin")
        .and_then(|v| v.to_str().ok())
        .or(query_pin)
        .ok_or_else(|| ApiError::unauthorized("MC_PIN_REQUIRED", "MC PIN is required."))?;
    state.draw.verify_mc_pin(session_id, pin).await?;
    Ok(format!("mc-pin-{session_id}"))
}

pub fn session_cookie_header(token: &str) -> String {
    format!("{COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=604800")
}

pub fn clear_cookie_header() -> String {
    format!("{COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")
}
