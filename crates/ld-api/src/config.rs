//! Runtime configuration loaded from environment variables and optional TOML config.
//!
//! Database precedence:
//! 1. Environment variables (`LD_POSTGRES_URL` / `LD_DATABASE_URL` / `LD_PG_*` OR `LD_MSSQL_URL` / `LD_MSSQL_*` OR `LD_DB_PATH`)
//! 2. Config file written by the Setup Wizard (`LD_CONFIG_PATH`, default `data/lucky-draw.toml`)
//! 3. Built-in SQLite default (`data/lucky-draw.db`)

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use ld_store::{BackendKind, MssqlConfig, PostgresConfig};
use serde::{Deserialize, Serialize};

pub const DEFAULT_BIND: &str = "0.0.0.0:8899";
pub const DEFAULT_DB_PATH: &str = "data/lucky-draw.db";
pub const DEFAULT_CONFIG_PATH: &str = "data/lucky-draw.toml";

#[derive(Clone)]
pub enum DatabaseChoice {
    Sqlite { path: PathBuf },
    Postgres(PostgresConfig),
    Mssql(MssqlConfig),
}

impl std::fmt::Debug for DatabaseChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.describe())
    }
}

impl DatabaseChoice {
    pub fn kind(&self) -> BackendKind {
        match self {
            Self::Sqlite { .. } => BackendKind::Sqlite,
            Self::Postgres(_) => BackendKind::Postgres,
            Self::Mssql(_) => BackendKind::Mssql,
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Sqlite { path } => format!("sqlite://{}", path.display()),
            Self::Postgres(cfg) => cfg.describe(),
            Self::Mssql(cfg) => cfg.describe(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DatabaseSource {
    Env,
    Config,
    Default,
}

impl DatabaseSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Env => "env",
            Self::Config => "config",
            Self::Default => "default",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DatabaseConfig {
    pub choice: DatabaseChoice,
    pub source: DatabaseSource,
    pub config_path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ApiConfig {
    pub bind_addr: SocketAddr,
    pub database: DatabaseConfig,
    pub admin_username: Option<String>,
    pub admin_password: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PersistedConfig {
    backend: String,
    sqlite_path: Option<String>,
    postgres: Option<PostgresConfig>,
    mssql: Option<MssqlConfig>,
}

pub fn save_database_choice(path: &Path, choice: &DatabaseChoice) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config directory {}: {e}", parent.display()))?;
        }
    }

    let persisted = match choice {
        DatabaseChoice::Sqlite { path: db_path } => PersistedConfig {
            backend: "sqlite".to_string(),
            sqlite_path: Some(db_path.to_string_lossy().into_owned()),
            postgres: None,
            mssql: None,
        },
        DatabaseChoice::Postgres(cfg) => PersistedConfig {
            backend: "postgres".to_string(),
            sqlite_path: None,
            postgres: Some(cfg.clone()),
            mssql: None,
        },
        DatabaseChoice::Mssql(cfg) => PersistedConfig {
            backend: "mssql".to_string(),
            sqlite_path: None,
            postgres: None,
            mssql: Some(cfg.clone()),
        },
    };
    let text = toml::to_string_pretty(&persisted)
        .map_err(|e| format!("Failed to serialize TOML config: {e}"))?;
    std::fs::write(path, text)
        .map_err(|e| format!("Failed to write config file {}: {e}", path.display()))?;
    Ok(())
}

fn load_database_choice_from_file(path: &Path) -> Result<Option<DatabaseChoice>, String> {
    if !path.exists() {
        return Ok(None);
    }

    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read config file {}: {e}", path.display()))?;
    let parsed: PersistedConfig = toml::from_str(&text)
        .map_err(|e| format!("Invalid config file {}: {e}", path.display()))?;
    match parsed.backend.to_ascii_lowercase().as_str() {
        "sqlite" => Ok(Some(DatabaseChoice::Sqlite {
            path: PathBuf::from(parsed.sqlite_path.unwrap_or_else(|| DEFAULT_DB_PATH.to_string())),
        })),
        "postgres" | "postgresql" => {
            let cfg = parsed
                .postgres
                .ok_or_else(|| "Config selects postgres but is missing [postgres] section.".to_string())?;
            cfg.validate().map_err(|e| e.to_string())?;
            Ok(Some(DatabaseChoice::Postgres(cfg)))
        }
        "mssql" => {
            let cfg = parsed
                .mssql
                .ok_or_else(|| "Config selects mssql but is missing [mssql] section.".to_string())?;
            cfg.validate().map_err(|e| e.to_string())?;
            Ok(Some(DatabaseChoice::Mssql(cfg)))
        }
        other => Err(format!("Unsupported database backend '{other}' in config file.")),
    }
}

fn non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

impl ApiConfig {
    pub fn from_env() -> Result<Self, String> {
        let bind_raw = non_empty_env("LD_BIND").unwrap_or_else(|| DEFAULT_BIND.to_string());
        let bind_addr: SocketAddr = bind_raw
            .parse()
            .map_err(|e| format!("Invalid LD_BIND '{bind_raw}': {e}"))?;
        let config_path = non_empty_env("LD_CONFIG_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG_PATH));

        let env_sqlite = non_empty_env("LD_DB_PATH");
        let env_pg_url = non_empty_env("LD_POSTGRES_URL").or_else(|| non_empty_env("LD_DATABASE_URL"));
        let env_pg_host = non_empty_env("LD_PG_HOST");
        let env_mssql_url = non_empty_env("LD_MSSQL_URL");
        let env_mssql_host = non_empty_env("LD_MSSQL_HOST");

        let has_sqlite_env = env_sqlite.is_some();
        let has_pg_env = env_pg_url.is_some() || env_pg_host.is_some();
        let has_mssql_env = env_mssql_url.is_some() || env_mssql_host.is_some();
        let backend_env_count = usize::from(has_sqlite_env)
            + usize::from(has_pg_env)
            + usize::from(has_mssql_env);
        if backend_env_count > 1 {
            return Err(
                "Cannot set environment variables for multiple database backends simultaneously (LD_DB_PATH, LD_POSTGRES_URL/LD_DATABASE_URL/LD_PG_*, LD_MSSQL_*)."
                    .to_string(),
            );
        }

        let (choice, source) = if let Some(path) = env_sqlite {
            (DatabaseChoice::Sqlite { path: PathBuf::from(path) }, DatabaseSource::Env)
        } else if let Some(url) = env_pg_url {
            let cfg = PostgresConfig::from_url(&url).map_err(|e| e.to_string())?;
            (DatabaseChoice::Postgres(cfg), DatabaseSource::Env)
        } else if let Some(host) = env_pg_host {
            let port: u16 = non_empty_env("LD_PG_PORT")
                .map(|p| p.parse().map_err(|_| format!("Invalid LD_PG_PORT: {p}")))
                .transpose()?
                .unwrap_or(5432);
            let database = non_empty_env("LD_PG_DATABASE")
                .ok_or_else(|| "Missing required environment variable LD_PG_DATABASE.".to_string())?;
            let username = non_empty_env("LD_PG_USER")
                .ok_or_else(|| "Missing required environment variable LD_PG_USER.".to_string())?;
            let password = std::env::var("LD_PG_PASSWORD").unwrap_or_default();
            let sslmode = non_empty_env("LD_PG_SSLMODE").unwrap_or_else(|| "prefer".to_string());
            let cfg = PostgresConfig {
                host,
                port,
                database,
                username,
                password,
                sslmode,
            };
            cfg.validate().map_err(|e| e.to_string())?;
            (DatabaseChoice::Postgres(cfg), DatabaseSource::Env)
        } else if let Some(url) = env_mssql_url {
            let cfg = MssqlConfig::from_url(&url).map_err(|e| e.to_string())?;
            (DatabaseChoice::Mssql(cfg), DatabaseSource::Env)
        } else if let Some(host) = env_mssql_host {
            let port: u16 = non_empty_env("LD_MSSQL_PORT")
                .map(|p| p.parse().map_err(|_| format!("Invalid LD_MSSQL_PORT: {p}")))
                .transpose()?
                .unwrap_or(1433);
            let database = non_empty_env("LD_MSSQL_DATABASE")
                .ok_or_else(|| "Missing required environment variable LD_MSSQL_DATABASE.".to_string())?;
            let username = non_empty_env("LD_MSSQL_USER")
                .ok_or_else(|| "Missing required environment variable LD_MSSQL_USER.".to_string())?;
            let password = std::env::var("LD_MSSQL_PASSWORD").unwrap_or_default();
            let encrypt = non_empty_env("LD_MSSQL_ENCRYPT").unwrap_or_else(|| "required".to_string());
            let trust_cert = non_empty_env("LD_MSSQL_TRUST_CERT")
                .map(|v| matches!(v.to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on"))
                .unwrap_or(true);
            let cfg = MssqlConfig {
                host,
                port,
                database,
                username,
                password,
                encrypt,
                trust_cert,
            };
            cfg.validate().map_err(|e| e.to_string())?;
            (DatabaseChoice::Mssql(cfg), DatabaseSource::Env)
        } else if let Some(persisted) = load_database_choice_from_file(&config_path)? {
            (persisted, DatabaseSource::Config)
        } else {
            (
                DatabaseChoice::Sqlite { path: PathBuf::from(DEFAULT_DB_PATH) },
                DatabaseSource::Default,
            )
        };

        let admin_username = non_empty_env("LD_ADMIN_USERNAME");
        let admin_password = std::env::var("LD_ADMIN_PASSWORD").ok().filter(|s| !s.is_empty());

        Ok(Self {
            bind_addr,
            database: DatabaseConfig {
                choice,
                source,
                config_path,
            },
            admin_username,
            admin_password,
        })
    }
}
