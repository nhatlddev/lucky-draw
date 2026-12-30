//! First-run Setup Wizard service for testing and switching between SQLite, PostgreSQL, and MSSQL.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ld_store::{BackendKind, MssqlConfig, PostgresConfig, Store};
use serde::{Deserialize, Serialize};

use crate::config::{
    save_database_choice, DatabaseChoice, DatabaseConfig, DatabaseSource, DEFAULT_DB_PATH,
};
use crate::error::ApiError;

#[derive(Debug, Clone, Serialize)]
pub struct DatabaseInfoDto {
    pub backend: BackendKind,
    pub source: DatabaseSource,
    pub locked: bool,
    pub describe: String,
}

#[derive(Debug, Deserialize)]
pub struct DatabaseChoiceRequest {
    pub backend: BackendKind,
    pub path: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub database: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub sslmode: Option<String>,
    pub encrypt: Option<String>,
    pub trust_cert: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct SetupDatabaseResponse {
    pub status: &'static str,
    pub backend: BackendKind,
    pub describe: String,
    pub needs_setup: bool,
}

pub struct SetupService {
    store: Arc<Store>,
    config_path: PathBuf,
    state: Mutex<(DatabaseChoice, DatabaseSource)>,
    switch_lock: tokio::sync::Mutex<()>,
}

impl SetupService {
    pub fn new(store: Arc<Store>, database: DatabaseConfig) -> Self {
        Self {
            store,
            config_path: database.config_path,
            state: Mutex::new((database.choice, database.source)),
            switch_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub fn database_info(&self) -> DatabaseInfoDto {
        let (choice, source) = self
            .state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| {
                (
                    DatabaseChoice::Sqlite {
                        path: PathBuf::from(DEFAULT_DB_PATH),
                    },
                    DatabaseSource::Default,
                )
            });
        DatabaseInfoDto {
            backend: choice.kind(),
            source,
            locked: source == DatabaseSource::Env,
            describe: choice.describe(),
        }
    }

    async fn ensure_wizard_open(&self) -> Result<(), ApiError> {
        if self.store.count_users().await? > 0 {
            return Err(ApiError::conflict(
                "ALREADY_SETUP",
                "Admin account already exists; database cannot be changed here.",
            ));
        }

        if self.database_info().locked {
            return Err(ApiError::conflict(
                "ENV_LOCKED",
                "Database configuration is locked by environment variables (LD_DB_PATH / LD_POSTGRES_URL / LD_PG_* / LD_MSSQL_*).",
            ));
        }

        Ok(())
    }

    pub async fn test_database(
        &self,
        req: &DatabaseChoiceRequest,
    ) -> Result<SetupDatabaseResponse, ApiError> {
        let _guard = self.switch_lock.lock().await;
        self.ensure_wizard_open().await?;
        let choice = choice_from_request(req)?;
        let describe = match &choice {
            DatabaseChoice::Sqlite { path } => {
                validate_sqlite_path(path)?;
                choice.describe()
            }
            DatabaseChoice::Postgres(cfg) => ld_store::test_postgres_connection(cfg)
                .await
                .map_err(|e| ApiError::bad_request("POSTGRES_CONNECT_FAILED", e.to_string()))?,
            DatabaseChoice::Mssql(cfg) => ld_store::test_mssql_connection(cfg)
                .await
                .map_err(|e| ApiError::bad_request("MSSQL_CONNECT_FAILED", e.to_string()))?,
        };
        Ok(SetupDatabaseResponse {
            status: "ok",
            backend: choice.kind(),
            describe,
            needs_setup: true,
        })
    }

    pub async fn select_database(
        &self,
        req: &DatabaseChoiceRequest,
    ) -> Result<SetupDatabaseResponse, ApiError> {
        let _guard = self.switch_lock.lock().await;
        self.ensure_wizard_open().await?;
        let choice = choice_from_request(req)?;
        let previous = self
            .state
            .lock()
            .map(|g| g.clone())
            .map_err(|_| ApiError::internal("setup mutex poisoned"))?;

        let describe = match &choice {
            DatabaseChoice::Sqlite { path } => {
                validate_sqlite_path(path)?;
                self.store.switch_to_sqlite(path).await?
            }
            DatabaseChoice::Postgres(cfg) => self
                .store
                .switch_to_postgres(cfg.clone())
                .await
                .map_err(|e| ApiError::bad_request("POSTGRES_CONNECT_FAILED", e.to_string()))?,
            DatabaseChoice::Mssql(cfg) => self
                .store
                .switch_to_mssql(cfg.clone())
                .await
                .map_err(|e| ApiError::bad_request("MSSQL_CONNECT_FAILED", e.to_string()))?,
        };

        if let Err(err) = save_database_choice(&self.config_path, &choice) {
            // Roll back live store if config write fails so runtime & config stay consistent.
            let _ = match &previous.0 {
                DatabaseChoice::Sqlite { path } => self.store.switch_to_sqlite(path).await,
                DatabaseChoice::Postgres(cfg) => self.store.switch_to_postgres(cfg.clone()).await,
                DatabaseChoice::Mssql(cfg) => self.store.switch_to_mssql(cfg.clone()).await,
            };
            return Err(ApiError::internal(err));
        }

        if let Ok(mut guard) = self.state.lock() {
            *guard = (choice.clone(), DatabaseSource::Config);
        }

        let needs_setup = self.store.count_users().await? == 0;
        Ok(SetupDatabaseResponse {
            status: "ok",
            backend: choice.kind(),
            describe,
            needs_setup,
        })
    }
}

fn choice_from_request(req: &DatabaseChoiceRequest) -> Result<DatabaseChoice, ApiError> {
    match req.backend {
        BackendKind::Sqlite => {
            let raw = req
                .path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(DEFAULT_DB_PATH);
            Ok(DatabaseChoice::Sqlite {
                path: PathBuf::from(raw),
            })
        }
        BackendKind::Postgres => {
            let host = req.host.as_deref().unwrap_or("").trim().to_string();
            let database = req.database.as_deref().unwrap_or("").trim().to_string();
            let username = req.username.as_deref().unwrap_or("").trim().to_string();
            let password = req.password.clone().unwrap_or_default();
            let port = req.port.unwrap_or(5432);
            let sslmode = req
                .sslmode
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("prefer")
                .to_ascii_lowercase();
            let cfg = PostgresConfig {
                host,
                port,
                database,
                username,
                password,
                sslmode,
            };
            cfg.validate()
                .map_err(|e| ApiError::bad_request("INVALID_POSTGRES_CONFIG", e.to_string()))?;
            Ok(DatabaseChoice::Postgres(cfg))
        }
        BackendKind::Mssql => {
            let host = req.host.as_deref().unwrap_or("").trim().to_string();
            let database = req.database.as_deref().unwrap_or("").trim().to_string();
            let username = req.username.as_deref().unwrap_or("").trim().to_string();
            let password = req.password.clone().unwrap_or_default();
            let port = req.port.unwrap_or(1433);
            let encrypt = req
                .encrypt
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("required")
                .to_string();
            let trust_cert = req.trust_cert.unwrap_or(true);
            let cfg = MssqlConfig {
                host,
                port,
                database,
                username,
                password,
                encrypt,
                trust_cert,
            };
            cfg.validate()
                .map_err(|e| ApiError::bad_request("INVALID_MSSQL_CONFIG", e.to_string()))?;
            Ok(DatabaseChoice::Mssql(cfg))
        }
    }
}

fn validate_sqlite_path(path: &Path) -> Result<(), ApiError> {
    if path.as_os_str().is_empty() {
        return Err(ApiError::bad_request(
            "INVALID_SQLITE_PATH",
            "SQLite path cannot be empty.",
        ));
    }

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                ApiError::bad_request(
                    "INVALID_SQLITE_PATH",
                    format!("Failed to create directory {}: {e}", parent.display()),
                )
            })?;
        }
    }

    Ok(())
}
