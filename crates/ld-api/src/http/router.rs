//! Axum router wiring.

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, patch, post, put};
use axum::Router;
use ld_core::MAX_EXCEL_UPLOAD_BYTES;

use crate::application::{AuthService, DrawService, LiveHub, SetupService};
use crate::http::handlers;

#[derive(Clone)]
pub struct AppState {
    pub auth: Arc<AuthService>,
    pub draw: Arc<DrawService>,
    pub hub: Arc<LiveHub>,
    pub setup: Arc<SetupService>,
}

pub fn build_router(state: AppState) -> Router {
    let api = Router::new()
        // Auth & first-run DB setup
        .route("/auth/status", get(handlers::auth_status))
        .route("/auth/setup", post(handlers::auth_setup))
        .route("/auth/login", post(handlers::auth_login))
        .route("/auth/logout", post(handlers::auth_logout))
        .route("/setup/database/test", post(handlers::setup_test_database))
        .route("/setup/database", post(handlers::setup_select_database))
        // Public
        .route("/public/branches", get(handlers::public_branches))
        .route("/public/sessions", get(handlers::public_sessions))
        .route("/public/sessions/{id}", get(handlers::public_session))
        .route("/public/sessions/{id}/stage", get(handlers::public_stage))
        .route("/public/sessions/{id}/events", get(handlers::public_events))
        .route("/public/sessions/{id}/verify", get(handlers::public_verify))
        .route("/public/lookup", get(handlers::public_lookup))
        // MC (Admin session OR matching X-MC-Pin)
        .route("/mc/sessions/{id}/verify-pin", post(handlers::mc_verify_pin))
        .route("/mc/sessions/{id}/state", get(handlers::mc_state))
        .route("/mc/sessions/{id}/rounds/commit", post(handlers::mc_commit_round))
        .route("/mc/sessions/{id}/rounds/{round_no}/start", post(handlers::mc_start_round))
        .route("/mc/sessions/{id}/rounds/{round_no}/stop", post(handlers::mc_stop_round))
        .route("/mc/sessions/{id}/rounds/{round_no}/void-absent", post(handlers::mc_void_round))
        // Admin
        .route("/admin/system", get(handlers::admin_system))
        .route("/admin/users", get(handlers::admin_list_users))
        .route("/admin/users", post(handlers::admin_create_user))
        .route("/admin/users/{id}/password", post(handlers::admin_reset_user_password))
        .route("/admin/users/{id}/delete", post(handlers::admin_delete_user))
        .route("/admin/branches", get(handlers::admin_list_branches))
        .route("/admin/branches", post(handlers::admin_create_branch))
        .route("/admin/sessions", get(handlers::admin_list_sessions))
        .route("/admin/sessions", post(handlers::admin_create_session))
        .route("/admin/sessions/{id}", put(handlers::admin_update_session))
        .route("/admin/sessions/{id}/delete", post(handlers::admin_delete_session))
        .route("/admin/sessions/{id}/party-filter", patch(handlers::admin_set_party_filter))
        .route(
            "/admin/sessions/{id}/import-excel",
            post(handlers::admin_import_excel).layer(DefaultBodyLimit::max(MAX_EXCEL_UPLOAD_BYTES + 1024 * 1024)),
        )
        .route("/admin/sessions/{id}/participants", get(handlers::admin_participants))
        .route(
            "/admin/sessions/{id}/participants/{participant_id}/eligibility",
            patch(handlers::admin_update_eligibility),
        )
        .route("/admin/sessions/{id}/lock", post(handlers::admin_lock_session))
        .route("/admin/sessions/{id}/finish", post(handlers::admin_finish_session))
        .route("/admin/sessions/{id}/rotate-pin", post(handlers::admin_rotate_pin))
        .route("/admin/sessions/{id}/simulate", post(handlers::admin_simulate))
        .route("/admin/sessions/{id}/export/participants.xlsx", get(handlers::admin_export_participants))
        .route("/admin/sessions/{id}/export/winners.xlsx", get(handlers::admin_export_winners));

    Router::new()
        .route("/health", get(handlers::health))
        .route("/assets/{*path}", get(handlers::asset))
        .nest("/api/v1", api)
        .route("/", get(handlers::index))
        .fallback(handlers::index)
        .with_state(state)
}
