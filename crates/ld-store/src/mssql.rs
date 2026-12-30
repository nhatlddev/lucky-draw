//! Microsoft SQL Server backend powered by pure-Rust `tiberius` (TDS 7.3 + rustls).

use std::time::Duration;

use tiberius::{AuthMethod, Client, Config, EncryptionLevel, Row};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio_util::compat::{Compat, TokioAsyncWriteCompatExt};

use crate::error::{StoreError, StoreResult};
use crate::migrations;
use crate::model::{
    decode_ticket_numbers, encode_ticket_numbers, AuthSessionRecord, BranchRecord,
    CompleteRoundUpdate, DrawSessionRecord, LockAssignment, MssqlConfig, NewCommittedRound,
    NewDrawSession, ParticipantInsert, ParticipantRecord, RoundRecord, UpdateDrawSession,
    UserRecord,
};
use crate::{now_14, now_utc};

type MssqlClient = Client<Compat<TcpStream>>;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

fn build_tiberius_config(cfg: &MssqlConfig) -> Config {
    let mut config = Config::new();
    config.host(&cfg.host);
    config.port(cfg.port);
    config.database(&cfg.database);
    config.authentication(AuthMethod::sql_server(&cfg.username, &cfg.password));
    let encryption = match cfg.encrypt.to_ascii_lowercase().as_str() {
        "off" => EncryptionLevel::Off,
        "not_supported" | "not-supported" | "notsupported" => EncryptionLevel::NotSupported,
        _ => EncryptionLevel::Required,
    };
    config.encryption(encryption);
    if cfg.trust_cert {
        config.trust_cert();
    }

    config
}

async fn connect_client(cfg: &MssqlConfig) -> StoreResult<MssqlClient> {
    cfg.validate()?;
    let config = build_tiberius_config(cfg);
    let addr = config.get_addr();
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&addr))
        .await
        .map_err(|_| StoreError::InvalidState(format!("MSSQL connection timed out ({addr}).")))?
        .map_err(|e| StoreError::InvalidState(format!("Failed to connect to MSSQL ({addr}): {e}")))?;
    let _ = tcp.set_nodelay(true);
    let client = tokio::time::timeout(CONNECT_TIMEOUT, Client::connect(config, tcp.compat_write()))
        .await
        .map_err(|_| StoreError::InvalidState("MSSQL authentication timed out.".to_string()))?
        .map_err(|e| StoreError::InvalidState(format!("MSSQL authentication/TLS error: {e}")))?;
    Ok(client)
}

/// Probes an MSSQL server (`SELECT 1`) without mutating schema or persisting config.
pub async fn test_mssql_connection(cfg: &MssqlConfig) -> StoreResult<String> {
    let mut client = connect_client(cfg).await?;
    let _ = client
        .simple_query("SELECT 1")
        .await
        .map_err(|e| StoreError::InvalidState(format!("MSSQL probe query failed: {e}")))?
        .into_first_result()
        .await
        .map_err(|e| StoreError::InvalidState(format!("Failed to read MSSQL probe result: {e}")))?;
    Ok(cfg.describe())
}

fn map_err(e: tiberius::error::Error) -> StoreError {
    StoreError::InvalidState(format!("MSSQL error: {e}"))
}

fn is_unique_violation(e: &tiberius::error::Error) -> bool {
    let s = e.to_string();
    s.contains("2627") || s.contains("2601") || s.to_ascii_lowercase().contains("unique")
}

pub(crate) struct MssqlBackend {
    config: MssqlConfig,
    client: Mutex<Option<MssqlClient>>,
    description: String,
}

impl MssqlBackend {
    pub async fn open(config: MssqlConfig) -> StoreResult<Self> {
        let mut client = connect_client(&config).await?;
        migrations::migrate_mssql(&mut client).await?;
        backfill_missing_public_ids_mssql(&mut client).await?;

        let description = config.describe();
        Ok(Self {
            config,
            client: Mutex::new(Some(client)),
            description,
        })
    }

    pub fn describe(&self) -> &str {
        &self.description
    }

    async fn get_client(&self) -> StoreResult<tokio::sync::MutexGuard<'_, Option<MssqlClient>>> {
        let mut guard = self.client.lock().await;
        if guard.is_none() {
            *guard = Some(connect_client(&self.config).await?);
        }

        Ok(guard)
    }

    // ---- Users & Auth Sessions ----

    pub async fn count_users(&self) -> StoreResult<i64> {
        let mut guard = self.get_client().await?;
        let first_attempt = match guard.as_mut().unwrap().simple_query("SELECT COUNT_BIG(*) FROM dbo.ld_users").await {
            Ok(s) => s.into_row().await,
            Err(e) => Err(e),
        };
        let row = match first_attempt {
            Ok(r) => r,
            Err(_) => {
                *guard = Some(connect_client(&self.config).await?);
                guard
                    .as_mut()
                    .unwrap()
                    .simple_query("SELECT COUNT_BIG(*) FROM dbo.ld_users")
                    .await
                    .map_err(map_err)?
                    .into_row()
                    .await
                    .map_err(map_err)?
            }
        };
        Ok(row.and_then(|r| r.get::<i64, _>(0)).unwrap_or(0))
    }

    pub async fn create_user(
        &self,
        username: &str,
        password_hash: &str,
        role: &str,
        branch_id: Option<i64>,
    ) -> StoreResult<UserRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let now = now_utc();
        let row = client
            .query(
                "INSERT INTO dbo.ld_users (username, password_hash, role, branch_id, created_at)
                 OUTPUT INSERTED.id
                 VALUES (@P1, @P2, @P3, @P4, @P5)",
                &[&username, &password_hash, &role, &branch_id, &now.as_str()],
            )
            .await
            .map_err(|e| {
                if is_unique_violation(&e) {
                    StoreError::Conflict(format!("User '{username}' already exists."))
                } else {
                    map_err(e)
                }
            })?
            .into_row()
            .await
            .map_err(|e| {
                if is_unique_violation(&e) {
                    StoreError::Conflict(format!("User '{username}' already exists."))
                } else {
                    map_err(e)
                }
            })?
            .ok_or_else(|| StoreError::InvalidState("Did not receive user ID after insert.".to_string()))?;
        let id = row.get::<i64, _>(0).unwrap_or(0);
        let loaded = client
            .query(
                "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
                 FROM dbo.ld_users u
                 LEFT JOIN dbo.ld_branches b ON b.id = u.branch_id
                 WHERE u.id = @P1",
                &[&id],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?
            .ok_or_else(|| StoreError::NotFound("Newly created user not found.".to_string()))?;
        Ok(map_user(&loaded))
    }

    pub async fn list_users(&self) -> StoreResult<Vec<UserRecord>> {
        let mut guard = self.get_client().await?;
        let rows = guard
            .as_mut()
            .unwrap()
            .simple_query(
                "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
                 FROM dbo.ld_users u
                 LEFT JOIN dbo.ld_branches b ON b.id = u.branch_id
                 ORDER BY CASE WHEN u.role = 'admin' AND u.branch_id IS NULL THEN 0 ELSE 1 END, LOWER(u.username) ASC",
            )
            .await
            .map_err(map_err)?
            .into_first_result()
            .await
            .map_err(map_err)?;
        Ok(rows.iter().map(map_user).collect())
    }

    pub async fn find_user_by_id(&self, user_id: i64) -> StoreResult<Option<UserRecord>> {
        let mut guard = self.get_client().await?;
        let row = guard
            .as_mut()
            .unwrap()
            .query(
                "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
                 FROM dbo.ld_users u
                 LEFT JOIN dbo.ld_branches b ON b.id = u.branch_id
                 WHERE u.id = @P1",
                &[&user_id],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(map_user))
    }

    pub async fn find_user_by_username(&self, username: &str) -> StoreResult<Option<UserRecord>> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let row = client
            .query(
                "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
                 FROM dbo.ld_users u
                 LEFT JOIN dbo.ld_branches b ON b.id = u.branch_id
                 WHERE LOWER(u.username) = LOWER(@P1)",
                &[&username],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(map_user))
    }

    pub async fn update_user_password(&self, user_id: i64, password_hash: &str) -> StoreResult<()> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let res = client
            .execute(
                "UPDATE dbo.ld_users SET password_hash = @P1 WHERE id = @P2",
                &[&password_hash, &user_id],
            )
            .await
            .map_err(map_err)?;
        if res.rows_affected().iter().sum::<u64>() == 0 {
            return Err(StoreError::NotFound("User not found.".to_string()));
        }

        client
            .execute("DELETE FROM dbo.ld_auth_sessions WHERE user_id = @P1", &[&user_id])
            .await
            .map_err(map_err)?;
        Ok(())
    }

    pub async fn delete_user(&self, user_id: i64) -> StoreResult<()> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        client
            .execute("DELETE FROM dbo.ld_auth_sessions WHERE user_id = @P1", &[&user_id])
            .await
            .map_err(map_err)?;
        let res = client
            .execute("DELETE FROM dbo.ld_users WHERE id = @P1", &[&user_id])
            .await
            .map_err(map_err)?;
        if res.rows_affected().iter().sum::<u64>() == 0 {
            return Err(StoreError::NotFound("User not found.".to_string()));
        }

        Ok(())
    }

    pub async fn create_auth_session(&self, token_hash: &str, user_id: i64, expires_at: &str) -> StoreResult<()> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let now = now_utc();
        client
            .execute(
                "INSERT INTO dbo.ld_auth_sessions (token_hash, user_id, expires_at, created_at)
                 VALUES (@P1, @P2, @P3, @P4)",
                &[&token_hash, &user_id, &expires_at, &now.as_str()],
            )
            .await
            .map_err(map_err)?;
        Ok(())
    }

    pub async fn find_auth_session(&self, token_hash: &str, now_iso: &str) -> StoreResult<Option<AuthSessionRecord>> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let row = client
            .query(
                "SELECT s.token_hash, s.user_id, u.username, u.role, u.branch_id, b.name, s.expires_at
                 FROM dbo.ld_auth_sessions s
                 INNER JOIN dbo.ld_users u ON u.id = s.user_id
                 LEFT JOIN dbo.ld_branches b ON b.id = u.branch_id
                 WHERE s.token_hash = @P1 AND s.expires_at > @P2",
                &[&token_hash, &now_iso],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?;
        Ok(row.map(|r| AuthSessionRecord {
            token_hash: r.get::<&str, _>(0).unwrap_or("").to_string(),
            user_id: r.get::<i64, _>(1).unwrap_or(0),
            username: r.get::<&str, _>(2).unwrap_or("").to_string(),
            role: r.get::<&str, _>(3).unwrap_or("admin").to_string(),
            branch_id: r.get::<i64, _>(4),
            branch_name: r.get::<&str, _>(5).map(str::to_string),
            expires_at: r.get::<&str, _>(6).unwrap_or("").to_string(),
        }))
    }

    pub async fn delete_auth_session(&self, token_hash: &str) -> StoreResult<()> {
        let mut guard = self.get_client().await?;
        guard
            .as_mut()
            .unwrap()
            .execute("DELETE FROM dbo.ld_auth_sessions WHERE token_hash = @P1", &[&token_hash])
            .await
            .map_err(map_err)?;
        Ok(())
    }

    pub async fn delete_expired_sessions(&self, now_iso: &str) -> StoreResult<usize> {
        let mut guard = self.get_client().await?;
        let res = guard
            .as_mut()
            .unwrap()
            .execute("DELETE FROM dbo.ld_auth_sessions WHERE expires_at <= @P1", &[&now_iso])
            .await
            .map_err(map_err)?;
        Ok(res.rows_affected().iter().sum::<u64>() as usize)
    }

    // ---- Branches ----

    pub async fn list_branches(&self) -> StoreResult<Vec<BranchRecord>> {
        let mut guard = self.get_client().await?;
        let rows = guard
            .as_mut()
            .unwrap()
            .simple_query("SELECT id, name, created_at FROM dbo.ld_branches ORDER BY name ASC")
            .await
            .map_err(map_err)?
            .into_first_result()
            .await
            .map_err(map_err)?;
        Ok(rows
            .into_iter()
            .map(|r| BranchRecord {
                id: r.get::<i64, _>(0).unwrap_or(0),
                name: r.get::<&str, _>(1).unwrap_or("").to_string(),
                created_at: r.get::<&str, _>(2).unwrap_or("").to_string(),
            })
            .collect())
    }

    pub async fn get_branch(&self, branch_id: i64) -> StoreResult<BranchRecord> {
        let mut guard = self.get_client().await?;
        let row = guard
            .as_mut()
            .unwrap()
            .query(
                "SELECT id, name, created_at FROM dbo.ld_branches WHERE id = @P1",
                &[&branch_id],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?
            .ok_or_else(|| StoreError::NotFound(format!("Branch #{branch_id} not found.")))?;
        Ok(BranchRecord {
            id: row.get::<i64, _>(0).unwrap_or(0),
            name: row.get::<&str, _>(1).unwrap_or("").to_string(),
            created_at: row.get::<&str, _>(2).unwrap_or("").to_string(),
        })
    }

    pub async fn ensure_branch(&self, name: &str) -> StoreResult<BranchRecord> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(StoreError::InvalidState("Branch name cannot be empty.".to_string()));
        }

        let mut guard = self.get_client().await?;
        ensure_branch_conn(guard.as_mut().unwrap(), trimmed).await
    }

    // ---- Draw Sessions ----

    pub async fn list_sessions(&self, branch_id: Option<i64>) -> StoreResult<Vec<DrawSessionRecord>> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let rows = if let Some(bid) = branch_id {
            client
                .query(
                    "SELECT s.id, s.name, s.branch_id, b.name, s.cutoff_date, s.years_per_bonus_ticket,
                            s.max_tickets_per_person, s.min_months_eligible, s.status, s.mc_pin,
                            s.excel_filename, s.imported_at, s.pool_hash, s.total_participants,
                            s.total_tickets, s.exclude_maternity_remote, s.locked_at, s.locked_by,
                            s.created_at, s.updated_at, s.public_id
                     FROM dbo.ld_draw_sessions s
                     INNER JOIN dbo.ld_branches b ON b.id = s.branch_id
                     WHERE s.branch_id = @P1
                     ORDER BY s.created_at DESC, s.id DESC",
                    &[&bid],
                )
                .await
                .map_err(map_err)?
                .into_first_result()
                .await
                .map_err(map_err)?
        } else {
            client
                .simple_query(
                    "SELECT s.id, s.name, s.branch_id, b.name, s.cutoff_date, s.years_per_bonus_ticket,
                            s.max_tickets_per_person, s.min_months_eligible, s.status, s.mc_pin,
                            s.excel_filename, s.imported_at, s.pool_hash, s.total_participants,
                            s.total_tickets, s.exclude_maternity_remote, s.locked_at, s.locked_by,
                            s.created_at, s.updated_at, s.public_id
                     FROM dbo.ld_draw_sessions s
                     INNER JOIN dbo.ld_branches b ON b.id = s.branch_id
                     ORDER BY s.created_at DESC, s.id DESC",
                )
                .await
                .map_err(map_err)?
                .into_first_result()
                .await
                .map_err(map_err)?
        };
        Ok(rows.iter().map(map_session).collect())
    }

    pub async fn get_session(&self, session_id: i64) -> StoreResult<DrawSessionRecord> {
        let mut guard = self.get_client().await?;
        get_session_conn(guard.as_mut().unwrap(), session_id).await
    }

    pub async fn get_session_by_public_id(&self, public_id: &str) -> StoreResult<DrawSessionRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let trimmed = public_id.trim();
        let row = client
            .query(
                "SELECT s.id, s.name, s.branch_id, b.name, s.cutoff_date, s.years_per_bonus_ticket,
                        s.max_tickets_per_person, s.min_months_eligible, s.status, s.mc_pin,
                        s.excel_filename, s.imported_at, s.pool_hash, s.total_participants,
                        s.total_tickets, s.exclude_maternity_remote, s.locked_at, s.locked_by,
                        s.created_at, s.updated_at, s.public_id
                 FROM dbo.ld_draw_sessions s
                 INNER JOIN dbo.ld_branches b ON b.id = s.branch_id
                 WHERE LOWER(s.public_id) = LOWER(@P1)",
                &[&trimmed],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?
            .ok_or_else(|| StoreError::NotFound(format!("Session '{trimmed}' not found.")))?;
        Ok(map_session(&row))
    }

    pub async fn create_session(&self, input: &NewDrawSession<'_>) -> StoreResult<DrawSessionRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let branch = ensure_branch_conn(client, input.branch_name.trim()).await?;
        let now = now_14();
        let public_id = input.public_id.trim();
        let name = input.name.trim();
        let years = input.years_per_bonus_ticket as i32;
        let max_t: Option<i32> = input.max_tickets_per_person.map(|v| v as i32);
        let min_m = input.min_months_eligible as i32;
        let row = client
            .query(
                "INSERT INTO dbo.ld_draw_sessions (
                    public_id, name, branch_id, cutoff_date, years_per_bonus_ticket, max_tickets_per_person,
                    min_months_eligible, status, mc_pin, total_participants, total_tickets,
                    created_at, updated_at
                ) OUTPUT INSERTED.id
                VALUES (@P1, @P2, @P3, @P4, @P5, @P6, @P7, 'DRAFT', @P8, 0, 0, @P9, @P9)",
                &[&public_id, &name, &branch.id, &input.cutoff_date, &years, &max_t, &min_m, &input.mc_pin, &now.as_str()],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?
            .ok_or_else(|| StoreError::InvalidState("Did not receive session ID after insert.".to_string()))?;
        let id = row.get::<i64, _>(0).unwrap_or(0);
        get_session_conn(client, id).await
    }

    pub async fn update_session(&self, session_id: i64, input: &UpdateDrawSession<'_>) -> StoreResult<DrawSessionRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let existing = get_session_conn(client, session_id).await?;
        if existing.status != "DRAFT" {
            return Err(StoreError::InvalidState("Session is locked and cannot be modified.".to_string()));
        }

        let branch = ensure_branch_conn(client, input.branch_name.trim()).await?;
        let now = now_14();
        let name = input.name.trim();
        let years = input.years_per_bonus_ticket as i32;
        let max_t: Option<i32> = input.max_tickets_per_person.map(|v| v as i32);
        let min_m = input.min_months_eligible as i32;
        client
            .execute(
                "UPDATE dbo.ld_draw_sessions
                 SET name = @P1, branch_id = @P2, cutoff_date = @P3, years_per_bonus_ticket = @P4,
                     max_tickets_per_person = @P5, min_months_eligible = @P6, updated_at = @P7
                 WHERE id = @P8",
                &[&name, &branch.id, &input.cutoff_date, &years, &max_t, &min_m, &now.as_str(), &session_id],
            )
            .await
            .map_err(map_err)?;
        get_session_conn(client, session_id).await
    }

    pub async fn delete_session(&self, session_id: i64) -> StoreResult<()> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let _ = get_session_conn(client, session_id).await?;
        client.simple_query("BEGIN TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
        let res: StoreResult<()> = async {
            client
                .execute("DELETE FROM dbo.ld_rounds WHERE session_id = @P1", &[&session_id])
                .await
                .map_err(map_err)?;
            client
                .execute("DELETE FROM dbo.ld_participants WHERE session_id = @P1", &[&session_id])
                .await
                .map_err(map_err)?;
            client
                .execute("DELETE FROM dbo.ld_draw_sessions WHERE id = @P1", &[&session_id])
                .await
                .map_err(map_err)?;
            Ok(())
        }
        .await;
        match res {
            Ok(()) => {
                client.simple_query("COMMIT TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
                Ok(())
            }
            Err(err) => {
                let _ = client.simple_query("ROLLBACK TRANSACTION").await;
                Err(err)
            }
        }
    }

    pub async fn rotate_mc_pin(&self, session_id: i64, new_pin: &str) -> StoreResult<DrawSessionRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let _ = get_session_conn(client, session_id).await?;
        let now = now_14();
        client
            .execute(
                "UPDATE dbo.ld_draw_sessions SET mc_pin = @P1, updated_at = @P2 WHERE id = @P3",
                &[&new_pin, &now.as_str(), &session_id],
            )
            .await
            .map_err(map_err)?;
        get_session_conn(client, session_id).await
    }

    pub async fn replace_session_participants(
        &self,
        session_id: i64,
        branch_name: Option<&str>,
        excel_filename: &str,
        allow_replace: bool,
        rows: &[ParticipantInsert],
    ) -> StoreResult<DrawSessionRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let existing = get_session_conn(client, session_id).await?;
        if existing.status != "DRAFT" {
            return Err(StoreError::InvalidState("Session is locked and cannot be re-imported.".to_string()));
        }

        if existing.excel_filename.is_some() && !allow_replace {
            return Err(StoreError::Conflict(
                "Excel has already been imported for this session. Enable replace to overwrite.".to_string(),
            ));
        }

        let branch_id = if let Some(bn) = branch_name {
            let trimmed = bn.trim();
            if !trimmed.is_empty() {
                ensure_branch_conn(client, trimmed).await?.id
            } else {
                existing.branch_id
            }
        } else {
            existing.branch_id
        };

        client.simple_query("BEGIN TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
        let res: StoreResult<()> = async {
            client
                .execute("DELETE FROM dbo.ld_participants WHERE session_id = @P1", &[&session_id])
                .await
                .map_err(map_err)?;
            let mut eligible_count: i32 = 0;
            let mut total_tickets: i32 = 0;
            for p in rows {
                let years = p.seniority_years as i32;
                let tickets = p.ticket_count as i32;
                client
                    .execute(
                        "INSERT INTO dbo.ld_participants (
                            session_id, employee_code, full_name, chinese_name, department_name,
                            hire_date, seniority_years, ticket_count, is_business_trip,
                            is_maternity_leave, is_remote, eligible, status
                        ) VALUES (@P1, @P2, @P3, @P4, @P5, @P6, @P7, @P8, @P9, @P10, @P11, @P12, @P13)",
                        &[
                            &session_id,
                            &p.employee_code.as_str(),
                            &p.full_name.as_deref(),
                            &p.chinese_name.as_deref(),
                            &p.department_name.as_deref(),
                            &p.hire_date.as_deref(),
                            &years,
                            &tickets,
                            &p.is_business_trip,
                            &p.is_maternity_leave,
                            &p.is_remote,
                            &p.eligible,
                            &p.status.as_str(),
                        ],
                    )
                    .await
                    .map_err(map_err)?;
                if p.eligible && p.ticket_count > 0 {
                    eligible_count += 1;
                    total_tickets += tickets;
                }
            }

            let now = now_14();
            client
                .execute(
                    "UPDATE dbo.ld_draw_sessions
                     SET branch_id = @P1, excel_filename = @P2, imported_at = @P3,
                         total_participants = @P4, total_tickets = @P5, updated_at = @P3
                     WHERE id = @P6",
                    &[&branch_id, &excel_filename, &now.as_str(), &eligible_count, &total_tickets, &session_id],
                )
                .await
                .map_err(map_err)?;
            Ok(())
        }
        .await;

        match res {
            Ok(()) => {
                client.simple_query("COMMIT TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
                get_session_conn(client, session_id).await
            }
            Err(err) => {
                let _ = client.simple_query("ROLLBACK TRANSACTION").await;
                Err(err)
            }
        }
    }

    pub async fn recalculate_session_participants(
        &self,
        session_id: i64,
        updates: &[(i64, u32, u32, &str)],
        eligible_count: u32,
        total_tickets: u32,
    ) -> StoreResult<()> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        client.simple_query("BEGIN TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
        let res: StoreResult<()> = async {
            for &(pid, years, tickets, status) in updates {
                let y = years as i32;
                let t = tickets as i32;
                client
                    .execute(
                        "UPDATE dbo.ld_participants SET seniority_years = @P1, ticket_count = @P2, status = @P3
                         WHERE id = @P4 AND session_id = @P5",
                        &[&y, &t, &status, &pid, &session_id],
                    )
                    .await
                    .map_err(map_err)?;
            }

            let now = now_14();
            let ec = eligible_count as i32;
            let tt = total_tickets as i32;
            client
                .execute(
                    "UPDATE dbo.ld_draw_sessions SET total_participants = @P1, total_tickets = @P2, updated_at = @P3 WHERE id = @P4",
                    &[&ec, &tt, &now.as_str(), &session_id],
                )
                .await
                .map_err(map_err)?;
            Ok(())
        }
        .await;
        match res {
            Ok(()) => {
                client.simple_query("COMMIT TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
                Ok(())
            }
            Err(err) => {
                let _ = client.simple_query("ROLLBACK TRANSACTION").await;
                Err(err)
            }
        }
    }

    pub async fn list_participants(&self, session_id: i64) -> StoreResult<Vec<ParticipantRecord>> {
        let mut guard = self.get_client().await?;
        let rows = guard
            .as_mut()
            .unwrap()
            .query(
                "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                        hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                        ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                        eligible, status, won_round_no, won_ticket_no, won_at
                 FROM dbo.ld_participants
                 WHERE session_id = @P1
                 ORDER BY employee_code ASC",
                &[&session_id],
            )
            .await
            .map_err(map_err)?
            .into_first_result()
            .await
            .map_err(map_err)?;
        Ok(rows.iter().map(map_participant).collect())
    }

    pub async fn list_eligible_participants(&self, session_id: i64) -> StoreResult<Vec<ParticipantRecord>> {
        let mut guard = self.get_client().await?;
        let rows = guard
            .as_mut()
            .unwrap()
            .query(
                "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                        hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                        ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                        eligible, status, won_round_no, won_ticket_no, won_at
                 FROM dbo.ld_participants
                 WHERE session_id = @P1 AND status = 'ELIGIBLE'
                 ORDER BY employee_code ASC",
                &[&session_id],
            )
            .await
            .map_err(map_err)?
            .into_first_result()
            .await
            .map_err(map_err)?;
        Ok(rows.iter().map(map_participant).collect())
    }

    pub async fn find_participant_by_code(&self, session_id: i64, employee_code: &str) -> StoreResult<Option<ParticipantRecord>> {
        let mut guard = self.get_client().await?;
        let trimmed = employee_code.trim();
        let row = guard
            .as_mut()
            .unwrap()
            .query(
                "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                        hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                        ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                        eligible, status, won_round_no, won_ticket_no, won_at
                 FROM dbo.ld_participants
                 WHERE session_id = @P1 AND LOWER(employee_code) = LOWER(@P2)",
                &[&session_id, &trimmed],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(map_participant))
    }

    pub async fn set_participant_eligibility(
        &self,
        session_id: i64,
        participant_id: i64,
        eligible: bool,
        seniority_years: u32,
        ticket_count: u32,
        status: &str,
    ) -> StoreResult<ParticipantRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let y = seniority_years as i32;
        let t = ticket_count as i32;
        let res = client
            .execute(
                "UPDATE dbo.ld_participants
                 SET eligible = @P1, seniority_years = @P2, ticket_count = @P3, status = @P4
                 WHERE id = @P5 AND session_id = @P6",
                &[&eligible, &y, &t, &status, &participant_id, &session_id],
            )
            .await
            .map_err(map_err)?;
        if res.rows_affected().iter().sum::<u64>() == 0 {
            return Err(StoreError::NotFound("Participant not found in this session.".to_string()));
        }

        let stats_row = client
            .query(
                "SELECT COUNT(*), COALESCE(SUM(ticket_count), 0)
                 FROM dbo.ld_participants
                 WHERE session_id = @P1 AND eligible = 1 AND ticket_count > 0",
                &[&session_id],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?;
        let (ec, tt) = stats_row
            .map(|r| (r.get::<i32, _>(0).unwrap_or(0), r.get::<i32, _>(1).unwrap_or(0)))
            .unwrap_or((0, 0));
        let now = now_14();
        client
            .execute(
                "UPDATE dbo.ld_draw_sessions SET total_participants = @P1, total_tickets = @P2, updated_at = @P3 WHERE id = @P4",
                &[&ec, &tt, &now.as_str(), &session_id],
            )
            .await
            .map_err(map_err)?;
        let row = client
            .query(
                "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                        hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                        ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                        eligible, status, won_round_no, won_ticket_no, won_at
                 FROM dbo.ld_participants WHERE id = @P1",
                &[&participant_id],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?
            .ok_or_else(|| StoreError::NotFound("Participant not found.".to_string()))?;
        Ok(map_participant(&row))
    }

    pub async fn lock_session(
        &self,
        session_id: i64,
        assignments: &[LockAssignment<'_>],
        pool_hash: &str,
        eligible_count: u32,
        total_tickets: u32,
        locked_by: &str,
    ) -> StoreResult<DrawSessionRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        client.simple_query("BEGIN TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
        let res: StoreResult<()> = async {
            for a in assignments {
                let y = a.seniority_years as i32;
                let t = a.ticket_count as i32;
                let from: Option<i32> = a.ticket_from.map(|v| v as i32);
                let to: Option<i32> = a.ticket_to.map(|v| v as i32);
                let encoded = encode_ticket_numbers(&a.ticket_numbers);
                client
                    .execute(
                        "UPDATE dbo.ld_participants
                         SET seniority_years = @P1, ticket_count = @P2, ticket_from = @P3, ticket_to = @P4,
                             ticket_numbers = @P5, status = @P6
                         WHERE id = @P7 AND session_id = @P8",
                        &[&y, &t, &from, &to, &encoded.as_deref(), &a.status, &a.participant_id, &session_id],
                    )
                    .await
                    .map_err(map_err)?;
            }

            let now = now_14();
            let ec = eligible_count as i32;
            let tt = total_tickets as i32;
            client
                .execute(
                    "UPDATE dbo.ld_draw_sessions
                     SET pool_hash = @P1, total_participants = @P2, total_tickets = @P3,
                         status = 'LOCKED', locked_at = @P4, locked_by = @P5, updated_at = @P4
                     WHERE id = @P6",
                    &[&pool_hash, &ec, &tt, &now.as_str(), &locked_by, &session_id],
                )
                .await
                .map_err(map_err)?;
            Ok(())
        }
        .await;
        match res {
            Ok(()) => {
                client.simple_query("COMMIT TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
                get_session_conn(client, session_id).await
            }
            Err(err) => {
                let _ = client.simple_query("ROLLBACK TRANSACTION").await;
                Err(err)
            }
        }
    }

    pub async fn set_session_status(&self, session_id: i64, status: &str) -> StoreResult<DrawSessionRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let now = now_14();
        client
            .execute(
                "UPDATE dbo.ld_draw_sessions SET status = @P1, updated_at = @P2 WHERE id = @P3",
                &[&status, &now.as_str(), &session_id],
            )
            .await
            .map_err(map_err)?;
        get_session_conn(client, session_id).await
    }

    pub async fn set_exclude_maternity_remote(
        &self,
        session_id: i64,
        exclude: bool,
    ) -> StoreResult<DrawSessionRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let now = now_14();
        client
            .execute(
                "UPDATE dbo.ld_draw_sessions SET exclude_maternity_remote = @P1, updated_at = @P2 WHERE id = @P3",
                &[&exclude, &now.as_str(), &session_id],
            )
            .await
            .map_err(map_err)?;
        get_session_conn(client, session_id).await
    }

    pub async fn remaining_counts(&self, session_id: i64) -> StoreResult<(u32, u32)> {
        let mut guard = self.get_client().await?;
        let row = guard
            .as_mut()
            .unwrap()
            .query(
                "SELECT COUNT(*), COALESCE(SUM(ticket_count), 0)
                 FROM dbo.ld_participants WHERE session_id = @P1 AND status = 'ELIGIBLE'",
                &[&session_id],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?;
        Ok(row
            .map(|r| (r.get::<i32, _>(0).unwrap_or(0) as u32, r.get::<i32, _>(1).unwrap_or(0) as u32))
            .unwrap_or((0, 0)))
    }

    // ---- Rounds ----

    pub async fn list_rounds(&self, session_id: i64) -> StoreResult<Vec<RoundRecord>> {
        let mut guard = self.get_client().await?;
        let rows = guard
            .as_mut()
            .unwrap()
            .query(
                "SELECT id, session_id, round_no, status, remaining_participants_count,
                        remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                        client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                        winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                        winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                 FROM dbo.ld_rounds WHERE session_id = @P1 ORDER BY round_no ASC",
                &[&session_id],
            )
            .await
            .map_err(map_err)?
            .into_first_result()
            .await
            .map_err(map_err)?;
        Ok(rows.iter().map(map_round).collect())
    }

    pub async fn get_round(&self, session_id: i64, round_no: u32) -> StoreResult<RoundRecord> {
        let mut guard = self.get_client().await?;
        let rn = round_no as i32;
        let row = guard
            .as_mut()
            .unwrap()
            .query(
                "SELECT id, session_id, round_no, status, remaining_participants_count,
                        remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                        client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                        winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                        winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                 FROM dbo.ld_rounds WHERE session_id = @P1 AND round_no = @P2",
                &[&session_id, &rn],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?
            .ok_or_else(|| StoreError::NotFound(format!("Round #{round_no} not found.")))?;
        Ok(map_round(&row))
    }

    pub async fn get_latest_round(&self, session_id: i64) -> StoreResult<Option<RoundRecord>> {
        let mut guard = self.get_client().await?;
        let row = guard
            .as_mut()
            .unwrap()
            .query(
                "SELECT TOP 1 id, session_id, round_no, status, remaining_participants_count,
                        remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                        client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                        winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                        winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                 FROM dbo.ld_rounds WHERE session_id = @P1 ORDER BY round_no DESC",
                &[&session_id],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?;
        Ok(row.as_ref().map(map_round))
    }

    pub async fn insert_committed_round(&self, input: &NewCommittedRound<'_>) -> StoreResult<RoundRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let now = now_14();
        let rn = input.round_no as i32;
        let rem_p = input.remaining_participants_count as i32;
        let rem_t = input.remaining_tickets_count as i32;
        let id_row = client
            .query(
                "INSERT INTO dbo.ld_rounds (
                    session_id, round_no, status, remaining_participants_count, remaining_tickets_count,
                    prev_round_hash, server_seed_hash, server_seed, nonce_counter, triggered_by, created_at
                ) OUTPUT INSERTED.id
                VALUES (@P1, @P2, 'COMMITTED', @P3, @P4, @P5, @P6, @P7, 0, @P8, @P9)",
                &[
                    &input.session_id,
                    &rn,
                    &rem_p,
                    &rem_t,
                    &input.prev_round_hash,
                    &input.server_seed_hash,
                    &input.server_seed,
                    &input.triggered_by,
                    &now.as_str(),
                ],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?
            .ok_or_else(|| StoreError::InvalidState("Did not receive round ID after insert.".to_string()))?;
        client
            .execute(
                "UPDATE dbo.ld_draw_sessions SET status = 'RUNNING', updated_at = @P1 WHERE id = @P2 AND status = 'LOCKED'",
                &[&now.as_str(), &input.session_id],
            )
            .await
            .map_err(map_err)?;
        let id = id_row.get::<i64, _>(0).unwrap_or(0);
        let row = client
            .query(
                "SELECT id, session_id, round_no, status, remaining_participants_count,
                        remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                        client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                        winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                        winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                 FROM dbo.ld_rounds WHERE id = @P1",
                &[&id],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?
            .ok_or_else(|| StoreError::NotFound("Newly created round not found.".to_string()))?;
        Ok(map_round(&row))
    }

    pub async fn set_round_spinning(&self, session_id: i64, round_no: u32, triggered_by: &str) -> StoreResult<RoundRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let rn = round_no as i32;
        client
            .execute(
                "UPDATE dbo.ld_rounds SET status = 'SPINNING', triggered_by = @P1 WHERE session_id = @P2 AND round_no = @P3",
                &[&triggered_by, &session_id, &rn],
            )
            .await
            .map_err(map_err)?;
        let row = client
            .query(
                "SELECT id, session_id, round_no, status, remaining_participants_count,
                        remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                        client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                        winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                        winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                 FROM dbo.ld_rounds WHERE session_id = @P1 AND round_no = @P2",
                &[&session_id, &rn],
            )
            .await
            .map_err(map_err)?
            .into_row()
            .await
            .map_err(map_err)?
            .ok_or_else(|| StoreError::NotFound(format!("Round #{round_no} not found.")))?;
        Ok(map_round(&row))
    }

    pub async fn complete_round(&self, u: &CompleteRoundUpdate<'_>) -> StoreResult<RoundRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        client.simple_query("BEGIN TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
        let rn = u.round_no as i32;
        let win_tno = u.winning_ticket_no as i32;
        let rem_p = u.remaining_participants_count as i32;
        let rem_t = u.remaining_tickets_count as i32;
        let nonce = u.nonce_counter as i32;
        let win_idx = u.winning_ticket_index as i64;
        let res: StoreResult<()> = async {
            client
                .execute(
                    "UPDATE dbo.ld_participants
                     SET status = 'WON', won_round_no = @P1, won_ticket_no = @P2, won_at = @P3
                     WHERE id = @P4 AND session_id = @P5",
                    &[&rn, &win_tno, &u.drawn_at, &u.winner.id, &u.session_id],
                )
                .await
                .map_err(map_err)?;
            client
                .execute(
                    "UPDATE dbo.ld_rounds
                     SET status = 'WON',
                         remaining_participants_count = @P1,
                         remaining_tickets_count = @P2,
                         client_seed = @P3,
                         nonce_counter = @P4,
                         result_hash = @P5,
                         winning_ticket_index = @P6,
                         winning_ticket_no = @P7,
                         winner_participant_id = @P8,
                         winner_employee_code = @P9,
                         winner_full_name = @P10,
                         winner_chinese_name = @P11,
                         winner_department_name = @P12,
                         winner_is_business_trip = @P13,
                         triggered_by = @P14,
                         drawn_at = @P15
                     WHERE session_id = @P16 AND round_no = @P17",
                    &[
                        &rem_p,
                        &rem_t,
                        &u.client_seed,
                        &nonce,
                        &u.result_hash,
                        &win_idx,
                        &win_tno,
                        &u.winner.id,
                        &u.winner.employee_code.as_str(),
                        &u.winner.full_name.as_deref(),
                        &u.winner.chinese_name.as_deref(),
                        &u.winner.department_name.as_deref(),
                        &u.winner.is_business_trip,
                        &u.triggered_by,
                        &u.drawn_at,
                        &u.session_id,
                        &rn,
                    ],
                )
                .await
                .map_err(map_err)?;
            Ok(())
        }
        .await;
        match res {
            Ok(()) => {
                client.simple_query("COMMIT TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
                let row = client
                    .query(
                        "SELECT id, session_id, round_no, status, remaining_participants_count,
                                remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                                client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                                winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                                winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                         FROM dbo.ld_rounds WHERE session_id = @P1 AND round_no = @P2",
                        &[&u.session_id, &rn],
                    )
                    .await
                    .map_err(map_err)?
                    .into_row()
                    .await
                    .map_err(map_err)?
                    .ok_or_else(|| StoreError::NotFound("Round not found.".to_string()))?;
                Ok(map_round(&row))
            }
            Err(err) => {
                let _ = client.simple_query("ROLLBACK TRANSACTION").await;
                Err(err)
            }
        }
    }

    pub async fn void_absent_round(&self, session_id: i64, round_no: u32, reason: &str) -> StoreResult<RoundRecord> {
        let mut guard = self.get_client().await?;
        let client = guard.as_mut().unwrap();
        let rn = round_no as i32;
        client.simple_query("BEGIN TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
        let res: StoreResult<()> = async {
            let pid_row = client
                .query(
                    "SELECT winner_participant_id FROM dbo.ld_rounds WHERE session_id = @P1 AND round_no = @P2",
                    &[&session_id, &rn],
                )
                .await
                .map_err(map_err)?
                .into_row()
                .await
                .map_err(map_err)?;
            if let Some(pid) = pid_row.and_then(|r| r.get::<i64, _>(0)) {
                client
                    .execute(
                        "UPDATE dbo.ld_participants SET status = 'ABSENT' WHERE id = @P1 AND session_id = @P2",
                        &[&pid, &session_id],
                    )
                    .await
                    .map_err(map_err)?;
            }

            client
                .execute(
                    "UPDATE dbo.ld_rounds SET status = 'VOIDED_ABSENT', void_reason = @P1 WHERE session_id = @P2 AND round_no = @P3",
                    &[&reason, &session_id, &rn],
                )
                .await
                .map_err(map_err)?;
            Ok(())
        }
        .await;
        match res {
            Ok(()) => {
                client.simple_query("COMMIT TRANSACTION").await.map_err(map_err)?.into_results().await.map_err(map_err)?;
                let row = client
                    .query(
                        "SELECT id, session_id, round_no, status, remaining_participants_count,
                                remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                                client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                                winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                                winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                         FROM dbo.ld_rounds WHERE session_id = @P1 AND round_no = @P2",
                        &[&session_id, &rn],
                    )
                    .await
                    .map_err(map_err)?
                    .into_row()
                    .await
                    .map_err(map_err)?
                    .ok_or_else(|| StoreError::NotFound("Round not found.".to_string()))?;
                Ok(map_round(&row))
            }
            Err(err) => {
                let _ = client.simple_query("ROLLBACK TRANSACTION").await;
                Err(err)
            }
        }
    }
}

fn map_user(r: &Row) -> UserRecord {
    UserRecord {
        id: r.get::<i64, _>(0).unwrap_or(0),
        username: r.get::<&str, _>(1).unwrap_or("").to_string(),
        password_hash: r.get::<&str, _>(2).unwrap_or("").to_string(),
        role: r.get::<&str, _>(3).unwrap_or("admin").to_string(),
        branch_id: r.get::<i64, _>(4),
        branch_name: r.get::<&str, _>(5).map(str::to_string),
        created_at: r.get::<&str, _>(6).unwrap_or("").to_string(),
    }
}

async fn ensure_branch_conn(client: &mut MssqlClient, name: &str) -> StoreResult<BranchRecord> {
    if let Some(r) = client
        .query(
            "SELECT id, name, created_at FROM dbo.ld_branches WHERE LOWER(name) = LOWER(@P1)",
            &[&name],
        )
        .await
        .map_err(map_err)?
        .into_row()
        .await
        .map_err(map_err)?
    {
        return Ok(BranchRecord {
            id: r.get::<i64, _>(0).unwrap_or(0),
            name: r.get::<&str, _>(1).unwrap_or("").to_string(),
            created_at: r.get::<&str, _>(2).unwrap_or("").to_string(),
        });
    }

    let now = now_14();
    let id_row = client
        .query(
            "INSERT INTO dbo.ld_branches (name, created_at) OUTPUT INSERTED.id VALUES (@P1, @P2)",
            &[&name, &now.as_str()],
        )
        .await
        .map_err(map_err)?
        .into_row()
        .await
        .map_err(map_err)?
        .ok_or_else(|| StoreError::InvalidState("Did not receive branch ID after insert.".to_string()))?;
    Ok(BranchRecord {
        id: id_row.get::<i64, _>(0).unwrap_or(0),
        name: name.to_string(),
        created_at: now,
    })
}

async fn backfill_missing_public_ids_mssql(client: &mut MssqlClient) -> StoreResult<()> {
    let rows = client
        .simple_query(
            "SELECT id FROM dbo.ld_draw_sessions WHERE public_id IS NULL OR LTRIM(RTRIM(public_id)) = ''",
        )
        .await
        .map_err(map_err)?
        .into_first_result()
        .await
        .map_err(map_err)?;
    let ids: Vec<i64> = rows
        .into_iter()
        .map(|r| r.get::<i64, _>(0).unwrap_or(0))
        .filter(|&id| id > 0)
        .collect();
    for id in ids {
        let uuid = ld_core::generate_uuid_v4();
        client
            .execute(
                "UPDATE dbo.ld_draw_sessions SET public_id = @P1 WHERE id = @P2",
                &[&uuid.as_str(), &id],
            )
            .await
            .map_err(map_err)?;
    }

    Ok(())
}

async fn get_session_conn(client: &mut MssqlClient, session_id: i64) -> StoreResult<DrawSessionRecord> {
    let row = client
        .query(
            "SELECT s.id, s.name, s.branch_id, b.name, s.cutoff_date, s.years_per_bonus_ticket,
                    s.max_tickets_per_person, s.min_months_eligible, s.status, s.mc_pin,
                    s.excel_filename, s.imported_at, s.pool_hash, s.total_participants,
                    s.total_tickets, s.exclude_maternity_remote, s.locked_at, s.locked_by,
                    s.created_at, s.updated_at, s.public_id
             FROM dbo.ld_draw_sessions s
             INNER JOIN dbo.ld_branches b ON b.id = s.branch_id
             WHERE s.id = @P1",
            &[&session_id],
        )
        .await
        .map_err(map_err)?
        .into_row()
        .await
        .map_err(map_err)?
        .ok_or_else(|| StoreError::NotFound(format!("Session #{session_id} not found.")))?;
    Ok(map_session(&row))
}

fn map_session(r: &Row) -> DrawSessionRecord {
    DrawSessionRecord {
        id: r.get::<i64, _>(0).unwrap_or(0),
        public_id: r.get::<&str, _>(20).unwrap_or("").to_string(),
        name: r.get::<&str, _>(1).unwrap_or("").to_string(),
        branch_id: r.get::<i64, _>(2).unwrap_or(0),
        branch_name: r.get::<&str, _>(3).unwrap_or("").to_string(),
        cutoff_date: r.get::<&str, _>(4).unwrap_or("").to_string(),
        years_per_bonus_ticket: r.get::<i32, _>(5).unwrap_or(5) as u32,
        max_tickets_per_person: r.get::<i32, _>(6).map(|v| v as u32),
        min_months_eligible: r.get::<i32, _>(7).unwrap_or(0) as u32,
        status: r.get::<&str, _>(8).unwrap_or("DRAFT").to_string(),
        mc_pin: r.get::<&str, _>(9).unwrap_or("").to_string(),
        excel_filename: r.get::<&str, _>(10).map(str::to_string),
        imported_at: r.get::<&str, _>(11).map(str::to_string),
        pool_hash: r.get::<&str, _>(12).map(str::to_string),
        total_participants: r.get::<i32, _>(13).unwrap_or(0) as u32,
        total_tickets: r.get::<i32, _>(14).unwrap_or(0) as u32,
        exclude_maternity_remote: r.get::<bool, _>(15).unwrap_or(false),
        locked_at: r.get::<&str, _>(16).map(str::to_string),
        locked_by: r.get::<&str, _>(17).map(str::to_string),
        created_at: r.get::<&str, _>(18).unwrap_or("").to_string(),
        updated_at: r.get::<&str, _>(19).unwrap_or("").to_string(),
    }
}

fn map_participant(r: &Row) -> ParticipantRecord {
    ParticipantRecord {
        id: r.get::<i64, _>(0).unwrap_or(0),
        session_id: r.get::<i64, _>(1).unwrap_or(0),
        employee_code: r.get::<&str, _>(2).unwrap_or("").to_string(),
        full_name: r.get::<&str, _>(3).map(str::to_string),
        chinese_name: r.get::<&str, _>(4).map(str::to_string),
        department_name: r.get::<&str, _>(5).map(str::to_string),
        hire_date: r.get::<&str, _>(6).map(str::to_string),
        seniority_years: r.get::<i32, _>(7).unwrap_or(0) as u32,
        ticket_count: r.get::<i32, _>(8).unwrap_or(0) as u32,
        ticket_from: r.get::<i32, _>(9).map(|v| v as u32),
        ticket_to: r.get::<i32, _>(10).map(|v| v as u32),
        ticket_numbers: decode_ticket_numbers(r.get::<&str, _>(11)),
        is_business_trip: r.get::<bool, _>(12).unwrap_or(false),
        is_maternity_leave: r.get::<bool, _>(13).unwrap_or(false),
        is_remote: r.get::<bool, _>(14).unwrap_or(false),
        eligible: r.get::<bool, _>(15).unwrap_or(true),
        status: r.get::<&str, _>(16).unwrap_or("ELIGIBLE").to_string(),
        won_round_no: r.get::<i32, _>(17).map(|v| v as u32),
        won_ticket_no: r.get::<i32, _>(18).map(|v| v as u32),
        won_at: r.get::<&str, _>(19).map(str::to_string),
    }
}

fn map_round(r: &Row) -> RoundRecord {
    RoundRecord {
        id: r.get::<i64, _>(0).unwrap_or(0),
        session_id: r.get::<i64, _>(1).unwrap_or(0),
        round_no: r.get::<i32, _>(2).unwrap_or(0) as u32,
        status: r.get::<&str, _>(3).unwrap_or("").to_string(),
        remaining_participants_count: r.get::<i32, _>(4).unwrap_or(0) as u32,
        remaining_tickets_count: r.get::<i32, _>(5).unwrap_or(0) as u32,
        prev_round_hash: r.get::<&str, _>(6).unwrap_or("").to_string(),
        server_seed_hash: r.get::<&str, _>(7).unwrap_or("").to_string(),
        server_seed: r.get::<&str, _>(8).unwrap_or("").to_string(),
        client_seed: r.get::<&str, _>(9).map(str::to_string),
        nonce_counter: r.get::<i32, _>(10).unwrap_or(0) as u32,
        result_hash: r.get::<&str, _>(11).map(str::to_string),
        winning_ticket_index: r.get::<i64, _>(12).map(|v| v as u64),
        winning_ticket_no: r.get::<i32, _>(13).map(|v| v as u32),
        winner_participant_id: r.get::<i64, _>(14),
        winner_employee_code: r.get::<&str, _>(15).map(str::to_string),
        winner_full_name: r.get::<&str, _>(16).map(str::to_string),
        winner_chinese_name: r.get::<&str, _>(17).map(str::to_string),
        winner_department_name: r.get::<&str, _>(18).map(str::to_string),
        winner_is_business_trip: r.get::<bool, _>(19).unwrap_or(false),
        triggered_by: r.get::<&str, _>(20).map(str::to_string),
        drawn_at: r.get::<&str, _>(21).map(str::to_string),
        void_reason: r.get::<&str, _>(22).map(str::to_string),
        created_at: r.get::<&str, _>(23).unwrap_or("").to_string(),
    }
}
