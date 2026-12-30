//! `ld-api`: standalone Lucky Draw HTTP/JSON API + SSE server.

#![forbid(unsafe_code)]

pub mod application;
pub mod config;
pub mod error;
pub mod http;

use std::sync::Arc;

use ld_store::Store;

pub use application::{AuthService, DrawService, LiveEvent, LiveHub, SetupService};
pub use config::{ApiConfig, DatabaseChoice, DatabaseConfig, DatabaseSource};
pub use error::ApiError;
pub use http::{build_router, AppState};

pub async fn run(config: ApiConfig) -> Result<(), String> {
    let store = Arc::new(
        match &config.database.choice {
            DatabaseChoice::Sqlite { path } => Store::open_sqlite(path),
            DatabaseChoice::Postgres(cfg) => Store::open_postgres(cfg.clone()).await,
            DatabaseChoice::Mssql(cfg) => Store::open_mssql(cfg.clone()).await,
        }
        .map_err(|e| e.to_string())?,
    );
    println!(
        "ld-api: database {} (source: {})",
        store.describe().await,
        config.database.source.as_str()
    );
    let _ = store.delete_expired_sessions(&ld_store::now_utc()).await;

    let setup = Arc::new(SetupService::new(Arc::clone(&store), config.database.clone()));
    let auth = Arc::new(AuthService::new(Arc::clone(&store)));
    if let (Some(u), Some(p)) = (&config.admin_username, &config.admin_password) {
        if auth.bootstrap_admin(u, p).await.map_err(|e| e.message)? {
            println!("ld-api: created bootstrap admin '{u}'");
        }
    }

    if !auth.has_users().await.map_err(|e| e.message)? {
        println!("ld-api: no admin yet — open http://{}/setup to choose DB & create admin", config.bind_addr);
    }

    let hub = Arc::new(LiveHub::new());
    let draw = Arc::new(DrawService::new(store, Arc::clone(&hub)));
    let app = build_router(AppState { auth, draw, hub, setup });

    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .map_err(|e| format!("bind {}: {e}", config.bind_addr))?;
    println!("ld-api: listening on http://{}", config.bind_addr);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|e| format!("server error: {e}"))
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    println!("ld-api: shutting down...");
}
