//! Record structs and database configuration models returned by `Store`.

use postgres::config::SslMode;
use postgres::Config as PgConfig;
use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::error::{StoreError, StoreResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendKind {
    Sqlite,
    Postgres,
    Mssql,
}

impl BackendKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Postgres => "postgres",
            Self::Mssql => "mssql",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct PostgresConfig {
    pub host: String,
    #[serde(default = "default_postgres_port")]
    pub port: u16,
    pub database: String,
    pub username: String,
    pub password: String,
    /// SSL mode: `"prefer"`, `"require"`, or `"disable"`.
    #[serde(default = "default_postgres_sslmode")]
    pub sslmode: String,
}

fn default_postgres_port() -> u16 {
    5432
}

fn default_postgres_sslmode() -> String {
    "prefer".to_string()
}

impl std::fmt::Debug for PostgresConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.describe())
    }
}

impl PostgresConfig {
    /// Credential-free description safe for logs and UI.
    pub fn describe(&self) -> String {
        format!(
            "postgres {}:{}/{} (user={}, sslmode={})",
            self.host, self.port, self.database, self.username, self.sslmode
        )
    }

    pub fn validate(&self) -> StoreResult<()> {
        if self.host.trim().is_empty() {
            return Err(StoreError::InvalidState("PostgreSQL host is required.".to_string()));
        }

        if self.port == 0 {
            return Err(StoreError::InvalidState("Invalid PostgreSQL port.".to_string()));
        }

        if self.database.trim().is_empty() {
            return Err(StoreError::InvalidState("PostgreSQL database name is required.".to_string()));
        }

        if self.username.trim().is_empty() {
            return Err(StoreError::InvalidState("PostgreSQL username is required.".to_string()));
        }

        let _ = parse_pg_sslmode(&self.sslmode)?;
        Ok(())
    }

    /// Builds a `postgres::Config` using setters so special characters in passwords never break URL escaping.
    pub fn to_pg_config(&self) -> StoreResult<PgConfig> {
        self.validate()?;
        let ssl_mode = parse_pg_sslmode(&self.sslmode)?;
        let mut cfg = PgConfig::new();
        cfg.host(self.host.trim())
            .port(self.port)
            .dbname(self.database.trim())
            .user(self.username.trim())
            .password(&self.password)
            .ssl_mode(ssl_mode)
            .connect_timeout(Duration::from_secs(10))
            .application_name("lucky-draw");
        Ok(cfg)
    }

    /// Parses `postgres://user:pass@host:port/database?sslmode=prefer`.
    pub fn from_url(raw: &str) -> StoreResult<Self> {
        let trimmed = raw.trim();
        let rest = trimmed
            .strip_prefix("postgres://")
            .or_else(|| trimmed.strip_prefix("postgresql://"))
            .ok_or_else(|| {
                StoreError::InvalidState(
                    "PostgreSQL URL must start with postgres:// or postgresql://".to_string(),
                )
            })?;

        if rest.contains('#') {
            return Err(StoreError::InvalidState("PostgreSQL URL does not support fragments (#).".to_string()));
        }

        let (main, query) = match rest.split_once('?') {
            Some((m, q)) => (m, Some(q)),
            None => (rest, None),
        };
        let (userinfo, host_and_db) = main.rsplit_once('@').ok_or_else(|| {
            StoreError::InvalidState("PostgreSQL URL is missing user:pass@host/db".to_string())
        })?;
        let (raw_user, raw_pass) = userinfo.split_once(':').unwrap_or((userinfo, ""));
        let (host_port, raw_db) = host_and_db.split_once('/').ok_or_else(|| {
            StoreError::InvalidState("PostgreSQL URL is missing database name (/database)".to_string())
        })?;
        if raw_db.contains('/') {
            return Err(StoreError::InvalidState("Invalid PostgreSQL database name.".to_string()));
        }

        let (host, port) = if let Some((h, p)) = host_port.rsplit_once(':') {
            let parsed_port: u16 = p
                .parse()
                .map_err(|_| StoreError::InvalidState(format!("Invalid PostgreSQL port: {p}")))?;
            (h.trim(), parsed_port)
        } else {
            (host_port.trim(), default_postgres_port())
        };

        let mut sslmode = default_postgres_sslmode();
        if let Some(q) = query {
            for pair in q.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    if k.trim().eq_ignore_ascii_case("sslmode") {
                        let val = v.trim().to_ascii_lowercase();
                        let _ = parse_pg_sslmode(&val)?;
                        sslmode = val;
                    }
                }
            }
        }

        let cfg = Self {
            host: host.to_string(),
            port,
            database: percent_decode(raw_db.trim()),
            username: percent_decode(raw_user),
            password: percent_decode(raw_pass),
            sslmode,
        };
        cfg.validate()?;
        Ok(cfg)
    }
}

fn parse_pg_sslmode(raw: &str) -> StoreResult<SslMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "disable" => Ok(SslMode::Disable),
        "prefer" | "" => Ok(SslMode::Prefer),
        "require" => Ok(SslMode::Require),
        other => Err(StoreError::InvalidState(format!(
            "Invalid PostgreSQL sslmode: '{other}' (expected disable, prefer, or require)"
        ))),
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct MssqlConfig {
    pub host: String,
    #[serde(default = "default_mssql_port")]
    pub port: u16,
    pub database: String,
    pub username: String,
    pub password: String,
    /// Encrypt mode: `"required"`, `"not_supported"`, or `"off"`.
    #[serde(default = "default_mssql_encrypt")]
    pub encrypt: String,
    #[serde(default = "default_true")]
    pub trust_cert: bool,
}

fn default_mssql_port() -> u16 {
    1433
}

fn default_mssql_encrypt() -> String {
    "required".to_string()
}

fn default_true() -> bool {
    true
}

impl std::fmt::Debug for MssqlConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.describe())
    }
}

impl MssqlConfig {
    /// Credential-free description safe for logs and UI.
    pub fn describe(&self) -> String {
        format!(
            "mssql {}:{}/{} (user={}, encrypt={}, trust_cert={})",
            self.host, self.port, self.database, self.username, self.encrypt, self.trust_cert
        )
    }

    pub fn validate(&self) -> StoreResult<()> {
        if self.host.trim().is_empty() {
            return Err(StoreError::InvalidState("MSSQL host is required.".to_string()));
        }

        if self.port == 0 {
            return Err(StoreError::InvalidState("Invalid MSSQL port.".to_string()));
        }

        if self.database.trim().is_empty() {
            return Err(StoreError::InvalidState("MSSQL database name is required.".to_string()));
        }

        if self.username.trim().is_empty() {
            return Err(StoreError::InvalidState("MSSQL username is required.".to_string()));
        }

        Ok(())
    }

    /// Parses `mssql://user:pass@host:port/database?trust_cert=true&encrypt=required`.
    pub fn from_url(raw: &str) -> StoreResult<Self> {
        let rest = raw
            .trim()
            .strip_prefix("mssql://")
            .or_else(|| raw.trim().strip_prefix("sqlserver://"))
            .ok_or_else(|| {
                StoreError::InvalidState(
                    "MSSQL URL must start with mssql:// or sqlserver://".to_string(),
                )
            })?;

        let (main, query) = match rest.split_once('?') {
            Some((m, q)) => (m, Some(q)),
            None => (rest, None),
        };
        let (userinfo, host_and_db) = main.rsplit_once('@').ok_or_else(|| {
            StoreError::InvalidState("MSSQL URL is missing user:pass@host/db".to_string())
        })?;
        let (raw_user, raw_pass) = userinfo
            .split_once(':')
            .unwrap_or((userinfo, ""));
        let (host_port, raw_db) = host_and_db.split_once('/').ok_or_else(|| {
            StoreError::InvalidState("MSSQL URL is missing database name (/database)".to_string())
        })?;
        let (host, port) = if let Some((h, p)) = host_port.rsplit_once(':') {
            let parsed_port: u16 = p
                .parse()
                .map_err(|_| StoreError::InvalidState(format!("Invalid MSSQL port: {p}")))?;
            (h.trim(), parsed_port)
        } else {
            (host_port.trim(), default_mssql_port())
        };

        let mut encrypt = default_mssql_encrypt();
        let mut trust_cert = true;
        if let Some(q) = query {
            for pair in q.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    let key = k.trim().to_ascii_lowercase();
                    let val = v.trim().to_ascii_lowercase();
                    match key.as_str() {
                        "encrypt" => {
                            encrypt = match val.as_str() {
                                "required" | "true" | "1" | "on" => "required".to_string(),
                                "not_supported" | "not-supported" | "notsupported" => {
                                    "not_supported".to_string()
                                }
                                "off" | "false" | "0" => "off".to_string(),
                                _ => {
                                    return Err(StoreError::InvalidState(format!(
                                        "Invalid MSSQL encrypt value: {v}"
                                    )));
                                }
                            };
                        }
                        "trust_cert" | "trustservercertificate" | "trust_server_certificate" => {
                            trust_cert = matches!(val.as_str(), "true" | "1" | "yes" | "on");
                        }
                        _ => {}
                    }
                }
            }
        }

        let cfg = Self {
            host: host.to_string(),
            port,
            database: percent_decode(raw_db.trim()),
            username: percent_decode(raw_user),
            password: percent_decode(raw_pass),
            encrypt,
            trust_cert,
        };
        cfg.validate()?;
        Ok(cfg)
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }

        out.push(bytes[i]);
        i += 1;
    }

    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRecord {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    pub role: String,
    pub branch_id: Option<i64>,
    pub branch_name: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthSessionRecord {
    pub token_hash: String,
    pub user_id: i64,
    pub username: String,
    pub role: String,
    pub branch_id: Option<i64>,
    pub branch_name: Option<String>,
    pub expires_at: String,
}

impl AuthSessionRecord {
    pub fn is_super_admin(&self) -> bool {
        self.role == ld_core::ROLE_SUPER_ADMIN && self.branch_id.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BranchRecord {
    pub id: i64,
    pub name: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrawSessionRecord {
    pub id: i64,
    pub public_id: String,
    pub name: String,
    pub branch_id: i64,
    pub branch_name: String,
    /// `yyyyMMdd`
    pub cutoff_date: String,
    pub years_per_bonus_ticket: u32,
    pub max_tickets_per_person: Option<u32>,
    pub min_months_eligible: u32,
    pub status: String,
    pub mc_pin: String,
    pub excel_filename: Option<String>,
    pub imported_at: Option<String>,
    pub pool_hash: Option<String>,
    pub total_participants: u32,
    pub total_tickets: u32,
    pub exclude_maternity_remote: bool,
    pub locked_at: Option<String>,
    pub locked_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct NewDrawSession<'a> {
    pub public_id: &'a str,
    pub name: &'a str,
    pub branch_name: &'a str,
    pub cutoff_date: &'a str,
    pub years_per_bonus_ticket: u32,
    pub max_tickets_per_person: Option<u32>,
    pub min_months_eligible: u32,
    pub mc_pin: &'a str,
}

#[derive(Debug, Clone)]
pub struct UpdateDrawSession<'a> {
    pub name: &'a str,
    pub branch_name: &'a str,
    pub cutoff_date: &'a str,
    pub years_per_bonus_ticket: u32,
    pub max_tickets_per_person: Option<u32>,
    pub min_months_eligible: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParticipantRecord {
    pub id: i64,
    pub session_id: i64,
    pub employee_code: String,
    pub full_name: Option<String>,
    pub chinese_name: Option<String>,
    pub department_name: Option<String>,
    pub hire_date: Option<String>,
    pub seniority_years: u32,
    pub ticket_count: u32,
    pub ticket_from: Option<u32>,
    pub ticket_to: Option<u32>,
    pub ticket_numbers: Vec<u32>,
    pub is_business_trip: bool,
    pub is_maternity_leave: bool,
    pub is_remote: bool,
    pub eligible: bool,
    pub status: String,
    pub won_round_no: Option<u32>,
    pub won_ticket_no: Option<u32>,
    pub won_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ParticipantInsert {
    pub employee_code: String,
    pub full_name: Option<String>,
    pub chinese_name: Option<String>,
    pub department_name: Option<String>,
    pub hire_date: Option<String>,
    pub seniority_years: u32,
    pub ticket_count: u32,
    pub is_business_trip: bool,
    pub is_maternity_leave: bool,
    pub is_remote: bool,
    pub eligible: bool,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoundRecord {
    pub id: i64,
    pub session_id: i64,
    pub round_no: u32,
    pub status: String,
    pub remaining_participants_count: u32,
    pub remaining_tickets_count: u32,
    pub prev_round_hash: String,
    pub server_seed_hash: String,
    pub server_seed: String,
    pub client_seed: Option<String>,
    pub nonce_counter: u32,
    pub result_hash: Option<String>,
    pub winning_ticket_index: Option<u64>,
    pub winning_ticket_no: Option<u32>,
    pub winner_participant_id: Option<i64>,
    pub winner_employee_code: Option<String>,
    pub winner_full_name: Option<String>,
    pub winner_chinese_name: Option<String>,
    pub winner_department_name: Option<String>,
    pub winner_is_business_trip: bool,
    pub triggered_by: Option<String>,
    pub drawn_at: Option<String>,
    pub void_reason: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct NewCommittedRound<'a> {
    pub session_id: i64,
    pub round_no: u32,
    pub remaining_participants_count: u32,
    pub remaining_tickets_count: u32,
    pub prev_round_hash: &'a str,
    pub server_seed_hash: &'a str,
    pub server_seed: &'a str,
    pub triggered_by: &'a str,
}

#[derive(Debug, Clone)]
pub struct LockAssignment<'a> {
    pub participant_id: i64,
    pub seniority_years: u32,
    pub ticket_count: u32,
    pub ticket_from: Option<u32>,
    pub ticket_to: Option<u32>,
    pub ticket_numbers: Vec<u32>,
    pub status: &'a str,
}

pub(crate) fn encode_ticket_numbers(nums: &[u32]) -> Option<String> {
    if nums.is_empty() {
        return None;
    }

    Some(
        nums.iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(","),
    )
}

pub(crate) fn decode_ticket_numbers(raw: Option<&str>) -> Vec<u32> {
    raw.unwrap_or("")
        .split(',')
        .filter_map(|s| s.trim().parse::<u32>().ok())
        .collect()
}

#[derive(Debug, Clone)]
pub struct CompleteRoundUpdate<'a> {
    pub session_id: i64,
    pub round_no: u32,
    pub remaining_participants_count: u32,
    pub remaining_tickets_count: u32,
    pub client_seed: &'a str,
    pub nonce_counter: u32,
    pub result_hash: &'a str,
    pub winning_ticket_index: u64,
    pub winning_ticket_no: u32,
    pub winner: &'a ParticipantRecord,
    pub triggered_by: &'a str,
    pub drawn_at: &'a str,
}
