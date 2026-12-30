//! HTTP handlers for auth, setup wizard, public stage/SSE/lookup, MC remote, and admin management.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use ld_core::MAX_EXCEL_UPLOAD_BYTES;
use serde::Deserialize;
use serde_json::json;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::{Stream, StreamExt};

use crate::application::draw::SessionFormInput;
use crate::application::setup::DatabaseChoiceRequest;
use crate::error::ApiError;
use crate::http::assets::{spa_index, web_asset};
use crate::http::auth::{
    clear_cookie_header, extract_token, require_admin, require_mc_or_admin,
    require_session_access, require_super_admin, resolve_admin_branch, session_cookie_header,
};
use crate::http::router::AppState;

// ---- SPA & Health ----

pub async fn health() -> impl IntoResponse {
    Json(json!({ "status": "ok" }))
}

pub async fn index() -> Response {
    spa_index()
}

pub async fn asset(Path(path): Path<String>, headers: HeaderMap) -> Response {
    web_asset(&path, &headers)
}

// ---- Auth & Setup ----

pub async fn auth_status(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let has_users = state.auth.has_users().await?;
    let current = match extract_token(&headers) {
        Some(tok) => state.auth.verify_token(&tok).await?,
        None => None,
    };
    Ok(Json(json!({
        "has_users": has_users,
        "authenticated": current.is_some(),
        "username": current.as_ref().map(|c| c.username.clone()),
        "role": current.as_ref().map(|c| c.role.clone()),
        "branch_id": current.as_ref().and_then(|c| c.branch_id),
        "branch_name": current.as_ref().and_then(|c| c.branch_name.clone()),
        "database": state.setup.database_info(),
    }))
    .into_response())
}

pub async fn setup_test_database(
    State(state): State<AppState>,
    Json(body): Json<DatabaseChoiceRequest>,
) -> Result<Response, ApiError> {
    Ok(Json(state.setup.test_database(&body).await?).into_response())
}

pub async fn setup_select_database(
    State(state): State<AppState>,
    Json(body): Json<DatabaseChoiceRequest>,
) -> Result<Response, ApiError> {
    Ok(Json(state.setup.select_database(&body).await?).into_response())
}

#[derive(Deserialize)]
pub struct CredentialsInput {
    pub username: String,
    pub password: String,
}

pub async fn auth_setup(
    State(state): State<AppState>,
    Json(body): Json<CredentialsInput>,
) -> Result<Response, ApiError> {
    let (token, session) = state.auth.setup_first_admin(&body.username, &body.password).await?;
    let mut resp = Json(json!({
        "token": token,
        "username": session.username,
        "role": session.role,
        "branch_id": session.branch_id,
        "branch_name": session.branch_name,
    }))
    .into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&session_cookie_header(&token)).unwrap(),
    );
    Ok(resp)
}

pub async fn auth_login(
    State(state): State<AppState>,
    Json(body): Json<CredentialsInput>,
) -> Result<Response, ApiError> {
    let (token, session) = state.auth.login(&body.username, &body.password).await?;
    let mut resp = Json(json!({
        "token": token,
        "username": session.username,
        "role": session.role,
        "branch_id": session.branch_id,
        "branch_name": session.branch_name,
    }))
    .into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&session_cookie_header(&token)).unwrap(),
    );
    Ok(resp)
}

pub async fn auth_logout(State(state): State<AppState>, headers: HeaderMap) -> Result<Response, ApiError> {
    if let Some(tok) = extract_token(&headers) {
        let _ = state.auth.logout(&tok).await;
    }

    let mut resp = Json(json!({ "ok": true })).into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&clear_cookie_header()).unwrap(),
    );
    Ok(resp)
}

// ---- Public ----

#[derive(Deserialize)]
pub struct BranchQuery {
    pub branch_id: Option<i64>,
}

pub async fn public_sessions(
    State(state): State<AppState>,
    Query(q): Query<BranchQuery>,
) -> Result<Response, ApiError> {
    Ok(Json(state.draw.list_public_sessions(q.branch_id).await?).into_response())
}

pub async fn public_branches(State(state): State<AppState>) -> Result<Response, ApiError> {
    Ok(Json(state.draw.list_branches().await?).into_response())
}

pub async fn public_session(
    State(state): State<AppState>,
    Path(session_ref): Path<String>,
) -> Result<Response, ApiError> {
    let session_id = state.draw.resolve_session_id(&session_ref).await?;
    Ok(Json(state.draw.get_public_session(session_id).await?).into_response())
}

pub async fn public_stage(
    State(state): State<AppState>,
    Path(session_ref): Path<String>,
) -> Result<Response, ApiError> {
    let session_id = state.draw.resolve_session_id(&session_ref).await?;
    Ok(Json(state.draw.get_stage_state(session_id).await?).into_response())
}

pub async fn public_verify(
    State(state): State<AppState>,
    Path(session_ref): Path<String>,
) -> Result<Response, ApiError> {
    let session_id = state.draw.resolve_session_id(&session_ref).await?;
    Ok(Json(state.draw.verify_session(session_id).await?).into_response())
}

pub async fn public_events(
    State(state): State<AppState>,
    Path(session_ref): Path<String>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let session_id = state.draw.resolve_session_id(&session_ref).await?;
    let rx = state.hub.subscribe(session_id);
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(event) => {
            let data = serde_json::to_string(&event).unwrap_or_default();
            Some(Ok(Event::default().event("stage").data(data)))
        }
        Err(_) => None,
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(20)).text("ping")))
}

#[derive(Deserialize)]
pub struct LookupQuery {
    pub session_id: String,
    pub employee_code: String,
}

pub async fn public_lookup(
    State(state): State<AppState>,
    Query(q): Query<LookupQuery>,
) -> Result<Response, ApiError> {
    if q.employee_code.trim().is_empty() {
        return Err(ApiError::bad_request("INVALID_CODE", "Employee code is required."));
    }

    let session_id = state.draw.resolve_session_id(&q.session_id).await?;
    Ok(Json(state.draw.lookup_employee(session_id, &q.employee_code).await?).into_response())
}

// ---- MC ----

#[derive(Deserialize)]
pub struct PinInput {
    pub pin: String,
}

#[derive(Deserialize)]
pub struct PinQuery {
    pub pin: Option<String>,
}

pub async fn mc_verify_pin(
    State(state): State<AppState>,
    Path(session_ref): Path<String>,
    Json(body): Json<PinInput>,
) -> Result<Response, ApiError> {
    let session_id = state.draw.resolve_session_id(&session_ref).await?;
    let session = state.draw.verify_mc_pin(session_id, &body.pin).await?;
    Ok(Json(json!({ "valid": true, "session": session })).into_response())
}

pub async fn mc_state(
    State(state): State<AppState>,
    Path(session_ref): Path<String>,
    Query(q): Query<PinQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let session_id = state.draw.resolve_session_id(&session_ref).await?;
    let _ = require_mc_or_admin(&state, &headers, session_id, q.pin.as_deref()).await?;
    Ok(Json(state.draw.get_stage_state(session_id).await?).into_response())
}

pub async fn mc_commit_round(
    State(state): State<AppState>,
    Path(session_ref): Path<String>,
    Query(q): Query<PinQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let session_id = state.draw.resolve_session_id(&session_ref).await?;
    let actor = require_mc_or_admin(&state, &headers, session_id, q.pin.as_deref()).await?;
    Ok(Json(state.draw.commit_round(session_id, &actor).await?).into_response())
}

#[derive(Deserialize, Default)]
pub struct StartRoundInput {
    pub auto_stop_ms: Option<u64>,
}

pub async fn mc_start_round(
    State(state): State<AppState>,
    Path((session_ref, round_no)): Path<(String, u32)>,
    Query(q): Query<PinQuery>,
    headers: HeaderMap,
    body: Option<Json<StartRoundInput>>,
) -> Result<Response, ApiError> {
    let session_id = state.draw.resolve_session_id(&session_ref).await?;
    let actor = require_mc_or_admin(&state, &headers, session_id, q.pin.as_deref()).await?;
    let auto_stop_ms = body.and_then(|b| b.0.auto_stop_ms);
    let dto = state.draw.start_round(session_id, round_no, &actor).await?;
    if let Some(ms) = auto_stop_ms.filter(|&m| m > 0) {
        let clamped_ms = ms.clamp(1_000, 30_000);
        let draw = Arc::clone(&state.draw);
        let actor_owned = actor.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(clamped_ms)).await;
            let _ = draw.stop_round(session_id, round_no, None, &actor_owned).await;
        });
    }

    Ok(Json(dto).into_response())
}

#[derive(Deserialize, Default)]
pub struct StopRoundInput {
    pub client_seed: Option<String>,
}

pub async fn mc_stop_round(
    State(state): State<AppState>,
    Path((session_ref, round_no)): Path<(String, u32)>,
    Query(q): Query<PinQuery>,
    headers: HeaderMap,
    body: Option<Json<StopRoundInput>>,
) -> Result<Response, ApiError> {
    let session_id = state.draw.resolve_session_id(&session_ref).await?;
    let actor = require_mc_or_admin(&state, &headers, session_id, q.pin.as_deref()).await?;
    let client_seed = body.and_then(|b| b.0.client_seed);
    Ok(Json(state.draw.stop_round(session_id, round_no, client_seed.as_deref(), &actor).await?).into_response())
}

#[derive(Deserialize, Default)]
pub struct VoidRoundInput {
    pub reason: Option<String>,
}

pub async fn mc_void_round(
    State(state): State<AppState>,
    Path((session_ref, round_no)): Path<(String, u32)>,
    Query(q): Query<PinQuery>,
    headers: HeaderMap,
    body: Option<Json<VoidRoundInput>>,
) -> Result<Response, ApiError> {
    let session_id = state.draw.resolve_session_id(&session_ref).await?;
    let _ = require_mc_or_admin(&state, &headers, session_id, q.pin.as_deref()).await?;
    let reason = body.and_then(|b| b.0.reason);
    Ok(Json(state.draw.void_absent_round(session_id, round_no, reason.as_deref()).await?).into_response())
}

// ---- Admin ----

pub async fn admin_system(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let _ = require_admin(&state, &headers).await?;
    Ok(Json(json!({
        "database": state.setup.database_info(),
    }))
    .into_response())
}

#[derive(Deserialize)]
pub struct CreateUserInput {
    pub username: String,
    pub password: String,
    pub role: String,
    pub branch_id: Option<i64>,
}

pub async fn admin_list_users(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let _ = require_super_admin(&state, &headers).await?;
    Ok(Json(state.auth.list_users().await?).into_response())
}

pub async fn admin_create_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateUserInput>,
) -> Result<Response, ApiError> {
    let _ = require_super_admin(&state, &headers).await?;
    let created = state
        .auth
        .create_managed_user(&body.username, &body.password, &body.role, body.branch_id)
        .await?;
    Ok((StatusCode::CREATED, Json(created)).into_response())
}

pub async fn admin_reset_user_password(
    State(state): State<AppState>,
    Path(user_id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<PasswordConfirmInput>,
) -> Result<Response, ApiError> {
    let _ = require_super_admin(&state, &headers).await?;
    state.auth.reset_user_password(user_id, &body.password).await?;
    Ok(Json(json!({ "ok": true })).into_response())
}

pub async fn admin_delete_user(
    State(state): State<AppState>,
    Path(user_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let actor = require_super_admin(&state, &headers).await?;
    state.auth.delete_user(actor.user_id, user_id).await?;
    Ok(Json(json!({ "deleted": true })).into_response())
}

pub async fn admin_list_branches(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    if let Some(branch) = resolve_admin_branch(&state, &admin).await? {
        return Ok(Json(vec![branch]).into_response());
    }

    Ok(Json(state.draw.list_branches().await?).into_response())
}

#[derive(Deserialize)]
pub struct BranchInput {
    pub name: String,
}

pub async fn admin_create_branch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<BranchInput>,
) -> Result<Response, ApiError> {
    let _ = require_super_admin(&state, &headers).await?;
    Ok((StatusCode::CREATED, Json(state.draw.create_branch(&body.name).await?)).into_response())
}

pub async fn admin_list_sessions(
    State(state): State<AppState>,
    Query(q): Query<BranchQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let effective_branch = match resolve_admin_branch(&state, &admin).await? {
        Some(branch) => Some(branch.id),
        None => q.branch_id,
    };
    Ok(Json(state.draw.list_admin_sessions(effective_branch).await?).into_response())
}

pub async fn admin_create_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(mut body): Json<SessionFormInput>,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    if let Some(branch) = resolve_admin_branch(&state, &admin).await? {
        body.branch_name = branch.name;
    }

    if let Some(src_id) = body.source_session_id {
        let _ = require_session_access(&state, &admin, src_id).await?;
    }

    Ok((StatusCode::CREATED, Json(state.draw.create_session(body).await?)).into_response())
}

pub async fn admin_update_session(
    State(state): State<AppState>,
    Path(session_id): Path<i64>,
    headers: HeaderMap,
    Json(mut body): Json<SessionFormInput>,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    if let Some(branch) = resolve_admin_branch(&state, &admin).await? {
        body.branch_name = branch.name;
    }

    Ok(Json(state.draw.update_session(session_id, body).await?).into_response())
}

#[derive(Deserialize)]
pub struct PasswordConfirmInput {
    pub password: String,
}

#[derive(Deserialize)]
pub struct PartyFilterInput {
    pub exclude_maternity_remote: bool,
}

pub async fn admin_delete_session(
    State(state): State<AppState>,
    Path(session_id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<PasswordConfirmInput>,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    state.auth.verify_user_password(&admin.username, &body.password).await?;
    state.draw.delete_session(session_id).await?;
    Ok(Json(json!({ "deleted": true })).into_response())
}

pub async fn admin_import_excel(
    State(state): State<AppState>,
    Path(session_id): Path<i64>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    let mut file_bytes: Option<Vec<u8>> = None;
    let mut filename = "employees.xlsx".to_string();
    let mut branch_name: Option<String> = None;
    let mut allow_replace = false;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request("MULTIPART_ERROR", format!("Failed to read upload: {e}")))?
    {
        let field_name = field.name().unwrap_or("").to_string();
        match field_name.as_str() {
            "file" => {
                if let Some(name) = field.file_name() {
                    if !name.trim().is_empty() {
                        filename = name.trim().to_string();
                    }
                }

                let data = field
                    .bytes()
                    .await
                    .map_err(|e| ApiError::bad_request("UPLOAD_ERROR", format!("Failed to read file: {e}")))?;
                if data.len() > MAX_EXCEL_UPLOAD_BYTES {
                    return Err(ApiError::bad_request("FILE_TOO_LARGE", "Excel file exceeds the 20MB limit."));
                }

                file_bytes = Some(data.to_vec());
            }
            "branch_name" => {
                let text = field.text().await.unwrap_or_default();
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    branch_name = Some(trimmed.to_string());
                }
            }
            "replace" => {
                let text = field.text().await.unwrap_or_default();
                allow_replace = matches!(text.trim().to_lowercase().as_str(), "true" | "1" | "yes");
            }
            _ => {}
        }
    }

    if !admin.is_super_admin() {
        branch_name = None;
    }

    let bytes = file_bytes
        .ok_or_else(|| ApiError::bad_request("MISSING_FILE", "Please select an Excel file (.xlsx / .xls)."))?;
    let result = state
        .draw
        .import_excel(session_id, branch_name.as_deref(), &filename, allow_replace, &bytes)
        .await?;
    Ok(Json(result).into_response())
}

pub async fn admin_participants(
    State(state): State<AppState>,
    Path(session_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    Ok(Json(state.draw.get_participants(session_id).await?).into_response())
}

#[derive(Deserialize)]
pub struct EligibilityInput {
    pub eligible: bool,
}

pub async fn admin_update_eligibility(
    State(state): State<AppState>,
    Path((session_id, participant_id)): Path<(i64, i64)>,
    headers: HeaderMap,
    Json(body): Json<EligibilityInput>,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    Ok(Json(state.draw.update_eligibility(session_id, participant_id, body.eligible).await?).into_response())
}

pub async fn admin_lock_session(
    State(state): State<AppState>,
    Path(session_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    Ok(Json(state.draw.lock_session(session_id, &admin.username).await?).into_response())
}

pub async fn admin_finish_session(
    State(state): State<AppState>,
    Path(session_id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<PasswordConfirmInput>,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    state.auth.verify_user_password(&admin.username, &body.password).await?;
    Ok(Json(state.draw.finish_session(session_id).await?).into_response())
}

pub async fn admin_set_party_filter(
    State(state): State<AppState>,
    Path(session_id): Path<i64>,
    headers: HeaderMap,
    Json(body): Json<PartyFilterInput>,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    Ok(Json(state.draw.set_exclude_maternity_remote(session_id, body.exclude_maternity_remote).await?).into_response())
}

pub async fn admin_rotate_pin(
    State(state): State<AppState>,
    Path(session_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    Ok(Json(state.draw.rotate_mc_pin(session_id).await?).into_response())
}

#[derive(Deserialize, Default)]
pub struct SimulateInput {
    pub iterations: Option<usize>,
}

pub async fn admin_simulate(
    State(state): State<AppState>,
    Path(session_id): Path<i64>,
    headers: HeaderMap,
    body: Option<Json<SimulateInput>>,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    let iterations = body.and_then(|b| b.0.iterations);
    Ok(Json(state.draw.simulate_session(session_id, iterations).await?).into_response())
}

pub async fn admin_export_participants(
    State(state): State<AppState>,
    Path(session_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    let (filename, bytes) = state.draw.export_participants(session_id).await?;
    Ok(xlsx_response(&filename, bytes))
}

pub async fn admin_export_winners(
    State(state): State<AppState>,
    Path(session_id): Path<i64>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let admin = require_admin(&state, &headers).await?;
    let _ = require_session_access(&state, &admin, session_id).await?;
    let (filename, bytes) = state.draw.export_winners(session_id).await?;
    Ok(xlsx_response(&filename, bytes))
}

fn xlsx_response(filename: &str, bytes: Vec<u8>) -> Response {
    let disp = format!("attachment; filename=\"{filename}\"");
    (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static(
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                ),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&disp).unwrap(),
            ),
        ],
        bytes,
    )
        .into_response()
}
