//! PostgreSQL backend: r2d2 pool of synchronous `postgres` clients wrapped in
//! `tokio::task::spawn_blocking` so calls never block or panic on Tokio worker threads.

use std::time::Duration;

use postgres::error::SqlState;
use postgres::{Client, Row};
use r2d2_postgres::PostgresConnectionManager;
use tokio_postgres_rustls::MakeRustlsConnect;

use crate::error::{StoreError, StoreResult};
use crate::migrations;
use crate::model::{
    decode_ticket_numbers, encode_ticket_numbers, AuthSessionRecord, BranchRecord,
    CompleteRoundUpdate, DrawSessionRecord, LockAssignment, NewCommittedRound, NewDrawSession,
    ParticipantInsert, ParticipantRecord, PostgresConfig, RoundRecord, UpdateDrawSession,
    UserRecord,
};
use crate::{now_14, now_utc};

type Pool = r2d2_postgres::r2d2::Pool<PostgresConnectionManager<MakeRustlsConnect>>;

fn tls_connector() -> MakeRustlsConnect {
    #[allow(deprecated)] // ring provider avoids requiring an aws-lc CMake toolchain
    let _ = rustls::crypto::ring::default_provider().install_default();
    MakeRustlsConnect::with_webpki_roots()
}

fn map_err(e: postgres::Error) -> StoreError {
    StoreError::InvalidState(format!("PostgreSQL error: {e}"))
}

fn map_pool_err(e: r2d2_postgres::r2d2::Error) -> StoreError {
    StoreError::InvalidState(format!("PostgreSQL pool error: {e}"))
}

fn map_join_err(e: tokio::task::JoinError) -> StoreError {
    StoreError::InvalidState(format!("PostgreSQL task error: {e}"))
}

fn is_unique_violation(e: &postgres::Error) -> bool {
    e.as_db_error()
        .is_some_and(|db| db.code() == &SqlState::UNIQUE_VIOLATION)
}

async fn run_blocking<T, F>(pool: Pool, f: F) -> StoreResult<T>
where
    T: Send + 'static,
    F: FnOnce(&mut Client) -> StoreResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let mut client = pool.get().map_err(map_pool_err)?;
        f(&mut client)
    })
    .await
    .map_err(map_join_err)?
}

/// Probes a PostgreSQL server and verifies the account can create temporary tables.
pub async fn test_postgres_connection(cfg: &PostgresConfig) -> StoreResult<String> {
    let pg_cfg = cfg.to_pg_config()?;
    let desc = cfg.describe();
    tokio::task::spawn_blocking(move || {
        let mut client = pg_cfg
            .connect(tls_connector())
            .map_err(|e| StoreError::InvalidState(format!("Failed to connect to {desc}: {e}")))?;
        client
            .batch_execute("BEGIN; CREATE TEMP TABLE ld_setup_probe (id INTEGER); ROLLBACK;")
            .map_err(|e| {
                StoreError::InvalidState(format!(
                    "Connected to {desc}, but account lacks table creation privileges: {e}"
                ))
            })?;
        Ok(desc)
    })
    .await
    .map_err(map_join_err)?
}

pub(crate) struct PostgresBackend {
    pool: Pool,
    description: String,
}

impl PostgresBackend {
    pub async fn open(config: PostgresConfig) -> StoreResult<Self> {
        let pg_cfg = config.to_pg_config()?;
        let description = config.describe();
        let desc_for_err = description.clone();
        let pool = tokio::task::spawn_blocking(move || {
            let manager = PostgresConnectionManager::new(pg_cfg, tls_connector());
            let pool = r2d2_postgres::r2d2::Pool::builder()
                .max_size(16)
                .min_idle(Some(1))
                .connection_timeout(Duration::from_secs(10))
                .build(manager)
                .map_err(|e| {
                    StoreError::InvalidState(format!("Failed to connect to {desc_for_err}: {e}"))
                })?;
            let mut client = pool.get().map_err(map_pool_err)?;
            migrations::migrate_postgres(&mut client)?;
            backfill_missing_public_ids_pg(&mut client)?;
            Ok::<Pool, StoreError>(pool)
        })
        .await
        .map_err(map_join_err)??;

        Ok(Self { pool, description })
    }

    pub fn describe(&self) -> &str {
        &self.description
    }

    // ---- Users & Auth Sessions ----

    pub async fn count_users(&self) -> StoreResult<i64> {
        run_blocking(self.pool.clone(), |client| {
            let row = client
                .query_one("SELECT COUNT(*)::bigint FROM ld_users", &[])
                .map_err(map_err)?;
            Ok(row.get::<_, i64>(0))
        })
        .await
    }

    pub async fn create_user(
        &self,
        username: &str,
        password_hash: &str,
        role: &str,
        branch_id: Option<i64>,
    ) -> StoreResult<UserRecord> {
        let username = username.to_string();
        let password_hash = password_hash.to_string();
        let role = role.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let now = now_utc();
            let row = client
                .query_one(
                    "INSERT INTO ld_users (username, password_hash, role, branch_id, created_at)
                     VALUES ($1, $2, $3, $4, $5)
                     RETURNING id",
                    &[&username, &password_hash, &role, &branch_id, &now],
                )
                .map_err(|e| {
                    if is_unique_violation(&e) {
                        StoreError::Conflict(format!("User '{username}' already exists."))
                    } else {
                        map_err(e)
                    }
                })?;
            let id = row.get::<_, i64>(0);
            let loaded = client
                .query_one(
                    "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
                     FROM ld_users u
                     LEFT JOIN ld_branches b ON b.id = u.branch_id
                     WHERE u.id = $1",
                    &[&id],
                )
                .map_err(map_err)?;
            Ok(map_user(&loaded))
        })
        .await
    }

    pub async fn list_users(&self) -> StoreResult<Vec<UserRecord>> {
        run_blocking(self.pool.clone(), |client| {
            let rows = client
                .query(
                    "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
                     FROM ld_users u
                     LEFT JOIN ld_branches b ON b.id = u.branch_id
                     ORDER BY CASE WHEN u.role = 'admin' AND u.branch_id IS NULL THEN 0 ELSE 1 END, LOWER(u.username) ASC",
                    &[],
                )
                .map_err(map_err)?;
            Ok(rows.iter().map(map_user).collect())
        })
        .await
    }

    pub async fn find_user_by_id(&self, user_id: i64) -> StoreResult<Option<UserRecord>> {
        run_blocking(self.pool.clone(), move |client| {
            let row = client
                .query_opt(
                    "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
                     FROM ld_users u
                     LEFT JOIN ld_branches b ON b.id = u.branch_id
                     WHERE u.id = $1",
                    &[&user_id],
                )
                .map_err(map_err)?;
            Ok(row.as_ref().map(map_user))
        })
        .await
    }

    pub async fn find_user_by_username(&self, username: &str) -> StoreResult<Option<UserRecord>> {
        let username = username.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let row = client
                .query_opt(
                    "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
                     FROM ld_users u
                     LEFT JOIN ld_branches b ON b.id = u.branch_id
                     WHERE LOWER(u.username) = LOWER($1)",
                    &[&username],
                )
                .map_err(map_err)?;
            Ok(row.as_ref().map(map_user))
        })
        .await
    }

    pub async fn update_user_password(&self, user_id: i64, password_hash: &str) -> StoreResult<()> {
        let password_hash = password_hash.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let mut tx = client.transaction().map_err(map_err)?;
            let changed = tx
                .execute(
                    "UPDATE ld_users SET password_hash = $1 WHERE id = $2",
                    &[&password_hash, &user_id],
                )
                .map_err(map_err)?;
            if changed == 0 {
                return Err(StoreError::NotFound("User not found.".to_string()));
            }

            tx.execute(
                "DELETE FROM ld_auth_sessions WHERE user_id = $1",
                &[&user_id],
            )
            .map_err(map_err)?;
            tx.commit().map_err(map_err)?;
            Ok(())
        })
        .await
    }

    pub async fn delete_user(&self, user_id: i64) -> StoreResult<()> {
        run_blocking(self.pool.clone(), move |client| {
            let mut tx = client.transaction().map_err(map_err)?;
            tx.execute(
                "DELETE FROM ld_auth_sessions WHERE user_id = $1",
                &[&user_id],
            )
            .map_err(map_err)?;
            let changed = tx
                .execute("DELETE FROM ld_users WHERE id = $1", &[&user_id])
                .map_err(map_err)?;
            if changed == 0 {
                return Err(StoreError::NotFound("User not found.".to_string()));
            }

            tx.commit().map_err(map_err)?;
            Ok(())
        })
        .await
    }

    pub async fn create_auth_session(
        &self,
        token_hash: &str,
        user_id: i64,
        expires_at: &str,
    ) -> StoreResult<()> {
        let token_hash = token_hash.to_string();
        let expires_at = expires_at.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let now = now_utc();
            client
                .execute(
                    "INSERT INTO ld_auth_sessions (token_hash, user_id, expires_at, created_at)
                     VALUES ($1, $2, $3, $4)",
                    &[&token_hash, &user_id, &expires_at, &now],
                )
                .map_err(map_err)?;
            Ok(())
        })
        .await
    }

    pub async fn find_auth_session(
        &self,
        token_hash: &str,
        now_iso: &str,
    ) -> StoreResult<Option<AuthSessionRecord>> {
        let token_hash = token_hash.to_string();
        let now_iso = now_iso.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let row = client
                .query_opt(
                    "SELECT s.token_hash, s.user_id, u.username, u.role, u.branch_id, b.name, s.expires_at
                     FROM ld_auth_sessions s
                     INNER JOIN ld_users u ON u.id = s.user_id
                     LEFT JOIN ld_branches b ON b.id = u.branch_id
                     WHERE s.token_hash = $1 AND s.expires_at > $2",
                    &[&token_hash, &now_iso],
                )
                .map_err(map_err)?;
            Ok(row.map(|r| AuthSessionRecord {
                token_hash: r.get::<_, String>(0),
                user_id: r.get::<_, i64>(1),
                username: r.get::<_, String>(2),
                role: r.get::<_, String>(3),
                branch_id: r.get::<_, Option<i64>>(4),
                branch_name: r.get::<_, Option<String>>(5),
                expires_at: r.get::<_, String>(6),
            }))
        })
        .await
    }

    pub async fn delete_auth_session(&self, token_hash: &str) -> StoreResult<()> {
        let token_hash = token_hash.to_string();
        run_blocking(self.pool.clone(), move |client| {
            client
                .execute(
                    "DELETE FROM ld_auth_sessions WHERE token_hash = $1",
                    &[&token_hash],
                )
                .map_err(map_err)?;
            Ok(())
        })
        .await
    }

    pub async fn delete_expired_sessions(&self, now_iso: &str) -> StoreResult<usize> {
        let now_iso = now_iso.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let count = client
                .execute(
                    "DELETE FROM ld_auth_sessions WHERE expires_at <= $1",
                    &[&now_iso],
                )
                .map_err(map_err)?;
            Ok(count as usize)
        })
        .await
    }

    // ---- Branches ----

    pub async fn list_branches(&self) -> StoreResult<Vec<BranchRecord>> {
        run_blocking(self.pool.clone(), |client| {
            let rows = client
                .query("SELECT id, name, created_at FROM ld_branches ORDER BY name ASC", &[])
                .map_err(map_err)?;
            Ok(rows
                .into_iter()
                .map(|r| BranchRecord {
                    id: r.get::<_, i64>(0),
                    name: r.get::<_, String>(1),
                    created_at: r.get::<_, String>(2),
                })
                .collect())
        })
        .await
    }

    pub async fn get_branch(&self, branch_id: i64) -> StoreResult<BranchRecord> {
        run_blocking(self.pool.clone(), move |client| {
            let r = client
                .query_opt(
                    "SELECT id, name, created_at FROM ld_branches WHERE id = $1",
                    &[&branch_id],
                )
                .map_err(map_err)?
                .ok_or_else(|| StoreError::NotFound(format!("Branch #{branch_id} not found.")))?;
            Ok(BranchRecord {
                id: r.get::<_, i64>(0),
                name: r.get::<_, String>(1),
                created_at: r.get::<_, String>(2),
            })
        })
        .await
    }

    pub async fn ensure_branch(&self, name: &str) -> StoreResult<BranchRecord> {
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            return Err(StoreError::InvalidState(
                "Branch name cannot be empty.".to_string(),
            ));
        }

        run_blocking(self.pool.clone(), move |client| {
            ensure_branch_conn(client, &trimmed)
        })
        .await
    }

    // ---- Draw Sessions ----

    pub async fn list_sessions(&self, branch_id: Option<i64>) -> StoreResult<Vec<DrawSessionRecord>> {
        run_blocking(self.pool.clone(), move |client| {
            let rows = if let Some(bid) = branch_id {
                client
                    .query(
                        "SELECT s.id, s.name, s.branch_id, b.name, s.cutoff_date, s.years_per_bonus_ticket,
                                s.max_tickets_per_person, s.min_months_eligible, s.status, s.mc_pin,
                                s.excel_filename, s.imported_at, s.pool_hash, s.total_participants,
                                s.total_tickets, s.exclude_maternity_remote, s.locked_at, s.locked_by,
                                s.created_at, s.updated_at, s.public_id
                         FROM ld_draw_sessions s
                         INNER JOIN ld_branches b ON b.id = s.branch_id
                         WHERE s.branch_id = $1
                         ORDER BY s.created_at DESC, s.id DESC",
                        &[&bid],
                    )
                    .map_err(map_err)?
            } else {
                client
                    .query(
                        "SELECT s.id, s.name, s.branch_id, b.name, s.cutoff_date, s.years_per_bonus_ticket,
                                s.max_tickets_per_person, s.min_months_eligible, s.status, s.mc_pin,
                                s.excel_filename, s.imported_at, s.pool_hash, s.total_participants,
                                s.total_tickets, s.exclude_maternity_remote, s.locked_at, s.locked_by,
                                s.created_at, s.updated_at, s.public_id
                         FROM ld_draw_sessions s
                         INNER JOIN ld_branches b ON b.id = s.branch_id
                         ORDER BY s.created_at DESC, s.id DESC",
                        &[],
                    )
                    .map_err(map_err)?
            };
            Ok(rows.iter().map(map_session).collect())
        })
        .await
    }

    pub async fn get_session(&self, session_id: i64) -> StoreResult<DrawSessionRecord> {
        run_blocking(self.pool.clone(), move |client| {
            get_session_conn(client, session_id)
        })
        .await
    }

    pub async fn get_session_by_public_id(&self, public_id: &str) -> StoreResult<DrawSessionRecord> {
        let public_id = public_id.trim().to_string();
        run_blocking(self.pool.clone(), move |client| {
            let row = client
                .query_opt(
                    "SELECT s.id, s.name, s.branch_id, b.name, s.cutoff_date, s.years_per_bonus_ticket,
                            s.max_tickets_per_person, s.min_months_eligible, s.status, s.mc_pin,
                            s.excel_filename, s.imported_at, s.pool_hash, s.total_participants,
                            s.total_tickets, s.exclude_maternity_remote, s.locked_at, s.locked_by,
                            s.created_at, s.updated_at, s.public_id
                     FROM ld_draw_sessions s
                     INNER JOIN ld_branches b ON b.id = s.branch_id
                     WHERE LOWER(s.public_id) = LOWER($1)",
                    &[&public_id],
                )
                .map_err(map_err)?
                .ok_or_else(|| StoreError::NotFound(format!("Session '{public_id}' not found.")))?;
            Ok(map_session(&row))
        })
        .await
    }

    pub async fn create_session(&self, input: &NewDrawSession<'_>) -> StoreResult<DrawSessionRecord> {
        let public_id = input.public_id.trim().to_string();
        let name = input.name.trim().to_string();
        let branch_name = input.branch_name.trim().to_string();
        let cutoff_date = input.cutoff_date.to_string();
        let years = input.years_per_bonus_ticket as i32;
        let max_t: Option<i32> = input.max_tickets_per_person.map(|v| v as i32);
        let min_m = input.min_months_eligible as i32;
        let mc_pin = input.mc_pin.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let branch = ensure_branch_conn(client, &branch_name)?;
            let now = now_14();
            let row = client
                .query_one(
                    "INSERT INTO ld_draw_sessions (
                        public_id, name, branch_id, cutoff_date, years_per_bonus_ticket, max_tickets_per_person,
                        min_months_eligible, status, mc_pin, total_participants, total_tickets,
                        created_at, updated_at
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, 'DRAFT', $8, 0, 0, $9, $9)
                    RETURNING id",
                    &[&public_id, &name, &branch.id, &cutoff_date, &years, &max_t, &min_m, &mc_pin, &now],
                )
                .map_err(map_err)?;
            let id = row.get::<_, i64>(0);
            get_session_conn(client, id)
        })
        .await
    }

    pub async fn update_session(
        &self,
        session_id: i64,
        input: &UpdateDrawSession<'_>,
    ) -> StoreResult<DrawSessionRecord> {
        let name = input.name.trim().to_string();
        let branch_name = input.branch_name.trim().to_string();
        let cutoff_date = input.cutoff_date.to_string();
        let years = input.years_per_bonus_ticket as i32;
        let max_t: Option<i32> = input.max_tickets_per_person.map(|v| v as i32);
        let min_m = input.min_months_eligible as i32;
        run_blocking(self.pool.clone(), move |client| {
            let existing = get_session_conn(client, session_id)?;
            if existing.status != "DRAFT" {
                return Err(StoreError::InvalidState(
                    "Session is locked and cannot be modified.".to_string(),
                ));
            }

            let branch = ensure_branch_conn(client, &branch_name)?;
            let now = now_14();
            client
                .execute(
                    "UPDATE ld_draw_sessions
                     SET name = $1, branch_id = $2, cutoff_date = $3, years_per_bonus_ticket = $4,
                         max_tickets_per_person = $5, min_months_eligible = $6, updated_at = $7
                     WHERE id = $8",
                    &[&name, &branch.id, &cutoff_date, &years, &max_t, &min_m, &now, &session_id],
                )
                .map_err(map_err)?;
            get_session_conn(client, session_id)
        })
        .await
    }

    pub async fn delete_session(&self, session_id: i64) -> StoreResult<()> {
        run_blocking(self.pool.clone(), move |client| {
            let _ = get_session_conn(client, session_id)?;
            let mut tx = client.transaction().map_err(map_err)?;
            tx.execute("DELETE FROM ld_rounds WHERE session_id = $1", &[&session_id])
                .map_err(map_err)?;
            tx.execute("DELETE FROM ld_participants WHERE session_id = $1", &[&session_id])
                .map_err(map_err)?;
            tx.execute("DELETE FROM ld_draw_sessions WHERE id = $1", &[&session_id])
                .map_err(map_err)?;
            tx.commit().map_err(map_err)?;
            Ok(())
        })
        .await
    }

    pub async fn rotate_mc_pin(&self, session_id: i64, new_pin: &str) -> StoreResult<DrawSessionRecord> {
        let new_pin = new_pin.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let _ = get_session_conn(client, session_id)?;
            let now = now_14();
            client
                .execute(
                    "UPDATE ld_draw_sessions SET mc_pin = $1, updated_at = $2 WHERE id = $3",
                    &[&new_pin, &now, &session_id],
                )
                .map_err(map_err)?;
            get_session_conn(client, session_id)
        })
        .await
    }

    pub async fn replace_session_participants(
        &self,
        session_id: i64,
        branch_name: Option<&str>,
        excel_filename: &str,
        allow_replace: bool,
        rows: &[ParticipantInsert],
    ) -> StoreResult<DrawSessionRecord> {
        let branch_name = branch_name.map(|s| s.trim().to_string());
        let excel_filename = excel_filename.to_string();
        let rows = rows.to_vec();
        run_blocking(self.pool.clone(), move |client| {
            let existing = get_session_conn(client, session_id)?;
            if existing.status != "DRAFT" {
                return Err(StoreError::InvalidState(
                    "Session is locked and cannot be re-imported.".to_string(),
                ));
            }

            if existing.excel_filename.is_some() && !allow_replace {
                return Err(StoreError::Conflict(
                    "Excel has already been imported for this session. Enable replace to overwrite.".to_string(),
                ));
            }

            let branch_id = match branch_name.as_deref() {
                Some(bn) if !bn.is_empty() => ensure_branch_conn(client, bn)?.id,
                _ => existing.branch_id,
            };

            let mut tx = client.transaction().map_err(map_err)?;
            tx.execute("DELETE FROM ld_participants WHERE session_id = $1", &[&session_id])
                .map_err(map_err)?;
            let mut eligible_count: i32 = 0;
            let mut total_tickets: i32 = 0;
            let stmt = tx
                .prepare(
                    "INSERT INTO ld_participants (
                        session_id, employee_code, full_name, chinese_name, department_name,
                        hire_date, seniority_years, ticket_count, is_business_trip,
                        is_maternity_leave, is_remote, eligible, status
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
                )
                .map_err(map_err)?;
            for p in &rows {
                let years = p.seniority_years as i32;
                let tickets = p.ticket_count as i32;
                tx.execute(
                    &stmt,
                    &[
                        &session_id,
                        &p.employee_code,
                        &p.full_name,
                        &p.chinese_name,
                        &p.department_name,
                        &p.hire_date,
                        &years,
                        &tickets,
                        &p.is_business_trip,
                        &p.is_maternity_leave,
                        &p.is_remote,
                        &p.eligible,
                        &p.status,
                    ],
                )
                .map_err(map_err)?;
                if p.eligible && p.ticket_count > 0 {
                    eligible_count += 1;
                    total_tickets += tickets;
                }
            }

            let now = now_14();
            tx.execute(
                "UPDATE ld_draw_sessions
                 SET branch_id = $1, excel_filename = $2, imported_at = $3,
                     total_participants = $4, total_tickets = $5, updated_at = $3
                 WHERE id = $6",
                &[&branch_id, &excel_filename, &now, &eligible_count, &total_tickets, &session_id],
            )
            .map_err(map_err)?;
            tx.commit().map_err(map_err)?;
            get_session_conn(client, session_id)
        })
        .await
    }

    pub async fn recalculate_session_participants(
        &self,
        session_id: i64,
        updates: &[(i64, u32, u32, &str)],
        eligible_count: u32,
        total_tickets: u32,
    ) -> StoreResult<()> {
        let updates: Vec<(i64, i32, i32, String)> = updates
            .iter()
            .map(|&(pid, y, t, s)| (pid, y as i32, t as i32, s.to_string()))
            .collect();
        let ec = eligible_count as i32;
        let tt = total_tickets as i32;
        run_blocking(self.pool.clone(), move |client| {
            let mut tx = client.transaction().map_err(map_err)?;
            let stmt = tx
                .prepare(
                    "UPDATE ld_participants
                     SET seniority_years = $1, ticket_count = $2, status = $3
                     WHERE id = $4 AND session_id = $5",
                )
                .map_err(map_err)?;
            for (pid, y, t, status) in &updates {
                tx.execute(&stmt, &[y, t, status, pid, &session_id])
                    .map_err(map_err)?;
            }

            let now = now_14();
            tx.execute(
                "UPDATE ld_draw_sessions SET total_participants = $1, total_tickets = $2, updated_at = $3 WHERE id = $4",
                &[&ec, &tt, &now, &session_id],
            )
            .map_err(map_err)?;
            tx.commit().map_err(map_err)?;
            Ok(())
        })
        .await
    }

    pub async fn list_participants(&self, session_id: i64) -> StoreResult<Vec<ParticipantRecord>> {
        run_blocking(self.pool.clone(), move |client| {
            let rows = client
                .query(
                    "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                            hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                            ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                            eligible, status, won_round_no, won_ticket_no, won_at
                     FROM ld_participants
                     WHERE session_id = $1
                     ORDER BY employee_code ASC",
                    &[&session_id],
                )
                .map_err(map_err)?;
            Ok(rows.iter().map(map_participant).collect())
        })
        .await
    }

    pub async fn list_eligible_participants(
        &self,
        session_id: i64,
    ) -> StoreResult<Vec<ParticipantRecord>> {
        run_blocking(self.pool.clone(), move |client| {
            let rows = client
                .query(
                    "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                            hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                            ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                            eligible, status, won_round_no, won_ticket_no, won_at
                     FROM ld_participants
                     WHERE session_id = $1 AND status = 'ELIGIBLE'
                     ORDER BY employee_code ASC",
                    &[&session_id],
                )
                .map_err(map_err)?;
            Ok(rows.iter().map(map_participant).collect())
        })
        .await
    }

    pub async fn find_participant_by_code(
        &self,
        session_id: i64,
        employee_code: &str,
    ) -> StoreResult<Option<ParticipantRecord>> {
        let trimmed = employee_code.trim().to_string();
        run_blocking(self.pool.clone(), move |client| {
            let row = client
                .query_opt(
                    "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                            hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                            ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                            eligible, status, won_round_no, won_ticket_no, won_at
                     FROM ld_participants
                     WHERE session_id = $1 AND LOWER(employee_code) = LOWER($2)",
                    &[&session_id, &trimmed],
                )
                .map_err(map_err)?;
            Ok(row.as_ref().map(map_participant))
        })
        .await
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
        let y = seniority_years as i32;
        let t = ticket_count as i32;
        let status = status.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let updated = client
                .execute(
                    "UPDATE ld_participants
                     SET eligible = $1, seniority_years = $2, ticket_count = $3, status = $4
                     WHERE id = $5 AND session_id = $6",
                    &[&eligible, &y, &t, &status, &participant_id, &session_id],
                )
                .map_err(map_err)?;
            if updated == 0 {
                return Err(StoreError::NotFound(
                    "Participant not found in this session.".to_string(),
                ));
            }

            let stats = client
                .query_one(
                    "SELECT COUNT(*)::bigint, COALESCE(SUM(ticket_count), 0)::bigint
                     FROM ld_participants
                     WHERE session_id = $1 AND eligible = TRUE AND ticket_count > 0",
                    &[&session_id],
                )
                .map_err(map_err)?;
            let ec = stats.get::<_, i64>(0) as i32;
            let tt = stats.get::<_, i64>(1) as i32;
            let now = now_14();
            client
                .execute(
                    "UPDATE ld_draw_sessions SET total_participants = $1, total_tickets = $2, updated_at = $3 WHERE id = $4",
                    &[&ec, &tt, &now, &session_id],
                )
                .map_err(map_err)?;
            let row = client
                .query_opt(
                    "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                            hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                            ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                            eligible, status, won_round_no, won_ticket_no, won_at
                     FROM ld_participants WHERE id = $1",
                    &[&participant_id],
                )
                .map_err(map_err)?
                .ok_or_else(|| StoreError::NotFound("Participant not found.".to_string()))?;
            Ok(map_participant(&row))
        })
        .await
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
        struct OwnedLockRow {
            participant_id: i64,
            seniority_years: i32,
            ticket_count: i32,
            ticket_from: Option<i32>,
            ticket_to: Option<i32>,
            ticket_numbers: Option<String>,
            status: String,
        }

        let assignments: Vec<OwnedLockRow> = assignments
            .iter()
            .map(|a| OwnedLockRow {
                participant_id: a.participant_id,
                seniority_years: a.seniority_years as i32,
                ticket_count: a.ticket_count as i32,
                ticket_from: a.ticket_from.map(|v| v as i32),
                ticket_to: a.ticket_to.map(|v| v as i32),
                ticket_numbers: encode_ticket_numbers(&a.ticket_numbers),
                status: a.status.to_string(),
            })
            .collect();
        let pool_hash = pool_hash.to_string();
        let ec = eligible_count as i32;
        let tt = total_tickets as i32;
        let locked_by = locked_by.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let mut tx = client.transaction().map_err(map_err)?;
            let stmt = tx
                .prepare(
                    "UPDATE ld_participants
                     SET seniority_years = $1, ticket_count = $2, ticket_from = $3, ticket_to = $4,
                         ticket_numbers = $5, status = $6
                     WHERE id = $7 AND session_id = $8",
                )
                .map_err(map_err)?;
            for a in &assignments {
                tx.execute(
                    &stmt,
                    &[
                        &a.seniority_years,
                        &a.ticket_count,
                        &a.ticket_from,
                        &a.ticket_to,
                        &a.ticket_numbers,
                        &a.status,
                        &a.participant_id,
                        &session_id,
                    ],
                )
                .map_err(map_err)?;
            }

            let now = now_14();
            tx.execute(
                "UPDATE ld_draw_sessions
                 SET pool_hash = $1, total_participants = $2, total_tickets = $3,
                     status = 'LOCKED', locked_at = $4, locked_by = $5, updated_at = $4
                 WHERE id = $6",
                &[&pool_hash, &ec, &tt, &now, &locked_by, &session_id],
            )
            .map_err(map_err)?;
            tx.commit().map_err(map_err)?;
            get_session_conn(client, session_id)
        })
        .await
    }

    pub async fn set_session_status(&self, session_id: i64, status: &str) -> StoreResult<DrawSessionRecord> {
        let status = status.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let now = now_14();
            client
                .execute(
                    "UPDATE ld_draw_sessions SET status = $1, updated_at = $2 WHERE id = $3",
                    &[&status, &now, &session_id],
                )
                .map_err(map_err)?;
            get_session_conn(client, session_id)
        })
        .await
    }

    pub async fn set_exclude_maternity_remote(
        &self,
        session_id: i64,
        exclude: bool,
    ) -> StoreResult<DrawSessionRecord> {
        run_blocking(self.pool.clone(), move |client| {
            let now = now_14();
            client
                .execute(
                    "UPDATE ld_draw_sessions SET exclude_maternity_remote = $1, updated_at = $2 WHERE id = $3",
                    &[&exclude, &now, &session_id],
                )
                .map_err(map_err)?;
            get_session_conn(client, session_id)
        })
        .await
    }

    pub async fn remaining_counts(&self, session_id: i64) -> StoreResult<(u32, u32)> {
        run_blocking(self.pool.clone(), move |client| {
            let row = client
                .query_one(
                    "SELECT COUNT(*)::bigint, COALESCE(SUM(ticket_count), 0)::bigint
                     FROM ld_participants WHERE session_id = $1 AND status = 'ELIGIBLE'",
                    &[&session_id],
                )
                .map_err(map_err)?;
            Ok((row.get::<_, i64>(0) as u32, row.get::<_, i64>(1) as u32))
        })
        .await
    }

    // ---- Rounds ----

    pub async fn list_rounds(&self, session_id: i64) -> StoreResult<Vec<RoundRecord>> {
        run_blocking(self.pool.clone(), move |client| {
            let rows = client
                .query(
                    "SELECT id, session_id, round_no, status, remaining_participants_count,
                            remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                            client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                            winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                            winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                     FROM ld_rounds WHERE session_id = $1 ORDER BY round_no ASC",
                    &[&session_id],
                )
                .map_err(map_err)?;
            Ok(rows.iter().map(map_round).collect())
        })
        .await
    }

    pub async fn get_round(&self, session_id: i64, round_no: u32) -> StoreResult<RoundRecord> {
        let rn = round_no as i32;
        run_blocking(self.pool.clone(), move |client| {
            let row = client
                .query_opt(
                    "SELECT id, session_id, round_no, status, remaining_participants_count,
                            remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                            client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                            winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                            winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                     FROM ld_rounds WHERE session_id = $1 AND round_no = $2",
                    &[&session_id, &rn],
                )
                .map_err(map_err)?
                .ok_or_else(|| StoreError::NotFound(format!("Round #{round_no} not found.")))?;
            Ok(map_round(&row))
        })
        .await
    }

    pub async fn get_latest_round(&self, session_id: i64) -> StoreResult<Option<RoundRecord>> {
        run_blocking(self.pool.clone(), move |client| {
            let row = client
                .query_opt(
                    "SELECT id, session_id, round_no, status, remaining_participants_count,
                            remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                            client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                            winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                            winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                     FROM ld_rounds WHERE session_id = $1 ORDER BY round_no DESC LIMIT 1",
                    &[&session_id],
                )
                .map_err(map_err)?;
            Ok(row.as_ref().map(map_round))
        })
        .await
    }

    pub async fn insert_committed_round(&self, input: &NewCommittedRound<'_>) -> StoreResult<RoundRecord> {
        let session_id = input.session_id;
        let rn = input.round_no as i32;
        let rem_p = input.remaining_participants_count as i32;
        let rem_t = input.remaining_tickets_count as i32;
        let prev_round_hash = input.prev_round_hash.to_string();
        let server_seed_hash = input.server_seed_hash.to_string();
        let server_seed = input.server_seed.to_string();
        let triggered_by = input.triggered_by.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let now = now_14();
            let row = client
                .query_one(
                    "INSERT INTO ld_rounds (
                        session_id, round_no, status, remaining_participants_count, remaining_tickets_count,
                        prev_round_hash, server_seed_hash, server_seed, nonce_counter, triggered_by, created_at
                    ) VALUES ($1, $2, 'COMMITTED', $3, $4, $5, $6, $7, 0, $8, $9)
                    RETURNING id",
                    &[
                        &session_id,
                        &rn,
                        &rem_p,
                        &rem_t,
                        &prev_round_hash,
                        &server_seed_hash,
                        &server_seed,
                        &triggered_by,
                        &now,
                    ],
                )
                .map_err(map_err)?;
            let id = row.get::<_, i64>(0);
            client
                .execute(
                    "UPDATE ld_draw_sessions SET status = 'RUNNING', updated_at = $1 WHERE id = $2 AND status = 'LOCKED'",
                    &[&now, &session_id],
                )
                .map_err(map_err)?;
            let loaded = client
                .query_opt(
                    "SELECT id, session_id, round_no, status, remaining_participants_count,
                            remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                            client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                            winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                            winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                     FROM ld_rounds WHERE id = $1",
                    &[&id],
                )
                .map_err(map_err)?
                .ok_or_else(|| StoreError::NotFound("Newly created round not found.".to_string()))?;
            Ok(map_round(&loaded))
        })
        .await
    }

    pub async fn set_round_spinning(
        &self,
        session_id: i64,
        round_no: u32,
        triggered_by: &str,
    ) -> StoreResult<RoundRecord> {
        let rn = round_no as i32;
        let triggered_by = triggered_by.to_string();
        run_blocking(self.pool.clone(), move |client| {
            client
                .execute(
                    "UPDATE ld_rounds SET status = 'SPINNING', triggered_by = $1 WHERE session_id = $2 AND round_no = $3",
                    &[&triggered_by, &session_id, &rn],
                )
                .map_err(map_err)?;
            let row = client
                .query_opt(
                    "SELECT id, session_id, round_no, status, remaining_participants_count,
                            remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                            client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                            winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                            winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                     FROM ld_rounds WHERE session_id = $1 AND round_no = $2",
                    &[&session_id, &rn],
                )
                .map_err(map_err)?
                .ok_or_else(|| StoreError::NotFound(format!("Round #{round_no} not found.")))?;
            Ok(map_round(&row))
        })
        .await
    }

    pub async fn complete_round(&self, u: &CompleteRoundUpdate<'_>) -> StoreResult<RoundRecord> {
        let session_id = u.session_id;
        let rn = u.round_no as i32;
        let win_tno = u.winning_ticket_no as i32;
        let rem_p = u.remaining_participants_count as i32;
        let rem_t = u.remaining_tickets_count as i32;
        let client_seed = u.client_seed.to_string();
        let nonce = u.nonce_counter as i32;
        let result_hash = u.result_hash.to_string();
        let win_idx = u.winning_ticket_index as i64;
        let winner = u.winner.clone();
        let triggered_by = u.triggered_by.to_string();
        let drawn_at = u.drawn_at.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let mut tx = client.transaction().map_err(map_err)?;
            tx.execute(
                "UPDATE ld_participants
                 SET status = 'WON', won_round_no = $1, won_ticket_no = $2, won_at = $3
                 WHERE id = $4 AND session_id = $5",
                &[&rn, &win_tno, &drawn_at, &winner.id, &session_id],
            )
            .map_err(map_err)?;
            tx.execute(
                "UPDATE ld_rounds
                 SET status = 'WON',
                     remaining_participants_count = $1,
                     remaining_tickets_count = $2,
                     client_seed = $3,
                     nonce_counter = $4,
                     result_hash = $5,
                     winning_ticket_index = $6,
                     winning_ticket_no = $7,
                     winner_participant_id = $8,
                     winner_employee_code = $9,
                     winner_full_name = $10,
                     winner_chinese_name = $11,
                     winner_department_name = $12,
                     winner_is_business_trip = $13,
                     triggered_by = $14,
                     drawn_at = $15
                 WHERE session_id = $16 AND round_no = $17",
                &[
                    &rem_p,
                    &rem_t,
                    &client_seed,
                    &nonce,
                    &result_hash,
                    &win_idx,
                    &win_tno,
                    &winner.id,
                    &winner.employee_code,
                    &winner.full_name,
                    &winner.chinese_name,
                    &winner.department_name,
                    &winner.is_business_trip,
                    &triggered_by,
                    &drawn_at,
                    &session_id,
                    &rn,
                ],
            )
            .map_err(map_err)?;
            tx.commit().map_err(map_err)?;
            let row = client
                .query_opt(
                    "SELECT id, session_id, round_no, status, remaining_participants_count,
                            remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                            client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                            winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                            winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                     FROM ld_rounds WHERE session_id = $1 AND round_no = $2",
                    &[&session_id, &rn],
                )
                .map_err(map_err)?
                .ok_or_else(|| StoreError::NotFound("Round not found.".to_string()))?;
            Ok(map_round(&row))
        })
        .await
    }

    pub async fn void_absent_round(
        &self,
        session_id: i64,
        round_no: u32,
        reason: &str,
    ) -> StoreResult<RoundRecord> {
        let rn = round_no as i32;
        let reason = reason.to_string();
        run_blocking(self.pool.clone(), move |client| {
            let mut tx = client.transaction().map_err(map_err)?;
            let pid_row = tx
                .query_opt(
                    "SELECT winner_participant_id FROM ld_rounds WHERE session_id = $1 AND round_no = $2",
                    &[&session_id, &rn],
                )
                .map_err(map_err)?;
            if let Some(pid) = pid_row.and_then(|r| r.get::<_, Option<i64>>(0)) {
                tx.execute(
                    "UPDATE ld_participants SET status = 'ABSENT' WHERE id = $1 AND session_id = $2",
                    &[&pid, &session_id],
                )
                .map_err(map_err)?;
            }

            tx.execute(
                "UPDATE ld_rounds SET status = 'VOIDED_ABSENT', void_reason = $1 WHERE session_id = $2 AND round_no = $3",
                &[&reason, &session_id, &rn],
            )
            .map_err(map_err)?;
            tx.commit().map_err(map_err)?;
            let row = client
                .query_opt(
                    "SELECT id, session_id, round_no, status, remaining_participants_count,
                            remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                            client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                            winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                            winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
                     FROM ld_rounds WHERE session_id = $1 AND round_no = $2",
                    &[&session_id, &rn],
                )
                .map_err(map_err)?
                .ok_or_else(|| StoreError::NotFound("Round not found.".to_string()))?;
            Ok(map_round(&row))
        })
        .await
    }
}

fn map_user(r: &Row) -> UserRecord {
    UserRecord {
        id: r.get::<_, i64>(0),
        username: r.get::<_, String>(1),
        password_hash: r.get::<_, String>(2),
        role: r.get::<_, String>(3),
        branch_id: r.get::<_, Option<i64>>(4),
        branch_name: r.get::<_, Option<String>>(5),
        created_at: r.get::<_, String>(6),
    }
}

fn ensure_branch_conn(client: &mut Client, name: &str) -> StoreResult<BranchRecord> {
    if let Some(r) = client
        .query_opt(
            "SELECT id, name, created_at FROM ld_branches WHERE LOWER(name) = LOWER($1)",
            &[&name],
        )
        .map_err(map_err)?
    {
        return Ok(BranchRecord {
            id: r.get::<_, i64>(0),
            name: r.get::<_, String>(1),
            created_at: r.get::<_, String>(2),
        });
    }

    let now = now_14();
    let row = client
        .query_one(
            "INSERT INTO ld_branches (name, created_at) VALUES ($1, $2) RETURNING id",
            &[&name, &now],
        )
        .map_err(map_err)?;
    Ok(BranchRecord {
        id: row.get::<_, i64>(0),
        name: name.to_string(),
        created_at: now,
    })
}

fn backfill_missing_public_ids_pg(client: &mut Client) -> StoreResult<()> {
    let rows = client
        .query(
            "SELECT id FROM ld_draw_sessions WHERE public_id IS NULL OR BTRIM(public_id) = ''",
            &[],
        )
        .map_err(map_err)?;
    for r in rows {
        let id = r.get::<_, i64>(0);
        let uuid = ld_core::generate_uuid_v4();
        client
            .execute(
                "UPDATE ld_draw_sessions SET public_id = $1 WHERE id = $2",
                &[&uuid, &id],
            )
            .map_err(map_err)?;
    }

    Ok(())
}

fn get_session_conn(client: &mut Client, session_id: i64) -> StoreResult<DrawSessionRecord> {
    let row = client
        .query_opt(
            "SELECT s.id, s.name, s.branch_id, b.name, s.cutoff_date, s.years_per_bonus_ticket,
                    s.max_tickets_per_person, s.min_months_eligible, s.status, s.mc_pin,
                    s.excel_filename, s.imported_at, s.pool_hash, s.total_participants,
                    s.total_tickets, s.exclude_maternity_remote, s.locked_at, s.locked_by,
                    s.created_at, s.updated_at, s.public_id
             FROM ld_draw_sessions s
             INNER JOIN ld_branches b ON b.id = s.branch_id
             WHERE s.id = $1",
            &[&session_id],
        )
        .map_err(map_err)?
        .ok_or_else(|| StoreError::NotFound(format!("Session #{session_id} not found.")))?;
    Ok(map_session(&row))
}

fn map_session(r: &Row) -> DrawSessionRecord {
    DrawSessionRecord {
        id: r.get::<_, i64>(0),
        public_id: r.get::<_, Option<String>>(20).unwrap_or_default(),
        name: r.get::<_, String>(1),
        branch_id: r.get::<_, i64>(2),
        branch_name: r.get::<_, String>(3),
        cutoff_date: r.get::<_, String>(4),
        years_per_bonus_ticket: r.get::<_, i32>(5) as u32,
        max_tickets_per_person: r.get::<_, Option<i32>>(6).map(|v| v as u32),
        min_months_eligible: r.get::<_, i32>(7) as u32,
        status: r.get::<_, String>(8),
        mc_pin: r.get::<_, String>(9),
        excel_filename: r.get::<_, Option<String>>(10),
        imported_at: r.get::<_, Option<String>>(11),
        pool_hash: r.get::<_, Option<String>>(12),
        total_participants: r.get::<_, i32>(13) as u32,
        total_tickets: r.get::<_, i32>(14) as u32,
        exclude_maternity_remote: r.get::<_, bool>(15),
        locked_at: r.get::<_, Option<String>>(16),
        locked_by: r.get::<_, Option<String>>(17),
        created_at: r.get::<_, String>(18),
        updated_at: r.get::<_, String>(19),
    }
}

fn map_participant(r: &Row) -> ParticipantRecord {
    let raw_tickets: Option<String> = r.get(11);
    ParticipantRecord {
        id: r.get::<_, i64>(0),
        session_id: r.get::<_, i64>(1),
        employee_code: r.get::<_, String>(2),
        full_name: r.get::<_, Option<String>>(3),
        chinese_name: r.get::<_, Option<String>>(4),
        department_name: r.get::<_, Option<String>>(5),
        hire_date: r.get::<_, Option<String>>(6),
        seniority_years: r.get::<_, i32>(7) as u32,
        ticket_count: r.get::<_, i32>(8) as u32,
        ticket_from: r.get::<_, Option<i32>>(9).map(|v| v as u32),
        ticket_to: r.get::<_, Option<i32>>(10).map(|v| v as u32),
        ticket_numbers: decode_ticket_numbers(raw_tickets.as_deref()),
        is_business_trip: r.get::<_, bool>(12),
        is_maternity_leave: r.get::<_, bool>(13),
        is_remote: r.get::<_, bool>(14),
        eligible: r.get::<_, bool>(15),
        status: r.get::<_, String>(16),
        won_round_no: r.get::<_, Option<i32>>(17).map(|v| v as u32),
        won_ticket_no: r.get::<_, Option<i32>>(18).map(|v| v as u32),
        won_at: r.get::<_, Option<String>>(19),
    }
}

fn map_round(r: &Row) -> RoundRecord {
    RoundRecord {
        id: r.get::<_, i64>(0),
        session_id: r.get::<_, i64>(1),
        round_no: r.get::<_, i32>(2) as u32,
        status: r.get::<_, String>(3),
        remaining_participants_count: r.get::<_, i32>(4) as u32,
        remaining_tickets_count: r.get::<_, i32>(5) as u32,
        prev_round_hash: r.get::<_, String>(6),
        server_seed_hash: r.get::<_, String>(7),
        server_seed: r.get::<_, String>(8),
        client_seed: r.get::<_, Option<String>>(9),
        nonce_counter: r.get::<_, i32>(10) as u32,
        result_hash: r.get::<_, Option<String>>(11),
        winning_ticket_index: r.get::<_, Option<i64>>(12).map(|v| v as u64),
        winning_ticket_no: r.get::<_, Option<i32>>(13).map(|v| v as u32),
        winner_participant_id: r.get::<_, Option<i64>>(14),
        winner_employee_code: r.get::<_, Option<String>>(15),
        winner_full_name: r.get::<_, Option<String>>(16),
        winner_chinese_name: r.get::<_, Option<String>>(17),
        winner_department_name: r.get::<_, Option<String>>(18),
        winner_is_business_trip: r.get::<_, bool>(19),
        triggered_by: r.get::<_, Option<String>>(20),
        drawn_at: r.get::<_, Option<String>>(21),
        void_reason: r.get::<_, Option<String>>(22),
        created_at: r.get::<_, String>(23),
    }
}
