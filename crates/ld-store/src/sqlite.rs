//! Synchronous SQLite `Store` behind a `Mutex<Connection>`.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::error::{StoreError, StoreResult};
use crate::migrations;
use crate::model::{
    decode_ticket_numbers, encode_ticket_numbers, AuthSessionRecord, BranchRecord,
    CompleteRoundUpdate, DrawSessionRecord, LockAssignment, NewCommittedRound, NewDrawSession,
    ParticipantInsert, ParticipantRecord, RoundRecord, UpdateDrawSession, UserRecord,
};
use crate::{now_14, now_utc};

pub(crate) struct SqliteBackend {
    conn: Mutex<Connection>,
    description: String,
}

impl SqliteBackend {
    pub fn open(path: &Path) -> StoreResult<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }

        let mut conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
        migrations::migrate_sqlite(&mut conn)?;
        backfill_missing_public_ids_sqlite(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            description: format!("sqlite://{}", path.display()),
        })
    }

    pub fn open_in_memory() -> StoreResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        migrations::migrate_sqlite(&mut conn)?;
        backfill_missing_public_ids_sqlite(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            description: "sqlite://:memory:".to_string(),
        })
    }

    pub fn describe(&self) -> &str {
        &self.description
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().expect("sqlite mutex poisoned")
    }

    // ---- Users & Auth Sessions ----

    pub fn count_users(&self) -> StoreResult<i64> {
        let conn = self.lock();
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
        Ok(count)
    }

    pub fn create_user(
        &self,
        username: &str,
        password_hash: &str,
        role: &str,
        branch_id: Option<i64>,
    ) -> StoreResult<UserRecord> {
        let conn = self.lock();
        let now = now_utc();
        conn.execute(
            "INSERT INTO users (username, password_hash, role, branch_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![username, password_hash, role, branch_id, now],
        )
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(err, _)
                if err.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                StoreError::Conflict(format!("User '{username}' already exists."))
            }
            other => StoreError::Sql(other),
        })?;
        let id = conn.last_insert_rowid();
        conn.query_row(
            "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
             FROM users u
             LEFT JOIN branches b ON b.id = u.branch_id
             WHERE u.id = ?1",
            params![id],
            map_user,
        )
        .map_err(Into::into)
    }

    pub fn list_users(&self) -> StoreResult<Vec<UserRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
             FROM users u
             LEFT JOIN branches b ON b.id = u.branch_id
             ORDER BY CASE WHEN u.role = 'admin' AND u.branch_id IS NULL THEN 0 ELSE 1 END, LOWER(u.username) ASC",
        )?;
        let rows = stmt
            .query_map([], map_user)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn find_user_by_id(&self, user_id: i64) -> StoreResult<Option<UserRecord>> {
        let conn = self.lock();
        conn.query_row(
            "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
             FROM users u
             LEFT JOIN branches b ON b.id = u.branch_id
             WHERE u.id = ?1",
            params![user_id],
            map_user,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn find_user_by_username(&self, username: &str) -> StoreResult<Option<UserRecord>> {
        let conn = self.lock();
        conn.query_row(
            "SELECT u.id, u.username, u.password_hash, u.role, u.branch_id, b.name, u.created_at
             FROM users u
             LEFT JOIN branches b ON b.id = u.branch_id
             WHERE LOWER(u.username) = LOWER(?1)",
            params![username],
            map_user,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn update_user_password(&self, user_id: i64, password_hash: &str) -> StoreResult<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE users SET password_hash = ?1 WHERE id = ?2",
            params![password_hash, user_id],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("User not found.".to_string()));
        }

        tx.execute("DELETE FROM auth_sessions WHERE user_id = ?1", params![user_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_user(&self, user_id: i64) -> StoreResult<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM auth_sessions WHERE user_id = ?1", params![user_id])?;
        let changed = tx.execute("DELETE FROM users WHERE id = ?1", params![user_id])?;
        if changed == 0 {
            return Err(StoreError::NotFound("User not found.".to_string()));
        }

        tx.commit()?;
        Ok(())
    }

    pub fn create_auth_session(&self, token_hash: &str, user_id: i64, expires_at: &str) -> StoreResult<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO auth_sessions (token_hash, user_id, expires_at, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![token_hash, user_id, expires_at, now_utc()],
        )?;
        Ok(())
    }

    pub fn find_auth_session(&self, token_hash: &str, now_iso: &str) -> StoreResult<Option<AuthSessionRecord>> {
        let conn = self.lock();
        conn.query_row(
            "SELECT s.token_hash, s.user_id, u.username, u.role, u.branch_id, b.name, s.expires_at
             FROM auth_sessions s
             INNER JOIN users u ON u.id = s.user_id
             LEFT JOIN branches b ON b.id = u.branch_id
             WHERE s.token_hash = ?1 AND s.expires_at > ?2",
            params![token_hash, now_iso],
            |r| {
                Ok(AuthSessionRecord {
                    token_hash: r.get(0)?,
                    user_id: r.get(1)?,
                    username: r.get(2)?,
                    role: r.get(3)?,
                    branch_id: r.get(4)?,
                    branch_name: r.get(5)?,
                    expires_at: r.get(6)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn delete_auth_session(&self, token_hash: &str) -> StoreResult<()> {
        let conn = self.lock();
        conn.execute("DELETE FROM auth_sessions WHERE token_hash = ?1", params![token_hash])?;
        Ok(())
    }

    pub fn delete_expired_sessions(&self, now_iso: &str) -> StoreResult<usize> {
        let conn = self.lock();
        let n = conn.execute("DELETE FROM auth_sessions WHERE expires_at <= ?1", params![now_iso])?;
        Ok(n)
    }

    // ---- Branches ----

    pub fn list_branches(&self) -> StoreResult<Vec<BranchRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT id, name, created_at FROM branches ORDER BY name COLLATE NOCASE ASC")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(BranchRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    created_at: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_branch(&self, branch_id: i64) -> StoreResult<BranchRecord> {
        let conn = self.lock();
        conn.query_row(
            "SELECT id, name, created_at FROM branches WHERE id = ?1",
            params![branch_id],
            |r| {
                Ok(BranchRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    created_at: r.get(2)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("Branch #{branch_id} not found.")))
    }

    pub fn ensure_branch(&self, name: &str) -> StoreResult<BranchRecord> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(StoreError::InvalidState("Branch name cannot be empty.".to_string()));
        }

        let conn = self.lock();
        ensure_branch_tx(&conn, trimmed)
    }

    // ---- Draw Sessions ----

    pub fn list_sessions(&self, branch_id: Option<i64>) -> StoreResult<Vec<DrawSessionRecord>> {
        let conn = self.lock();
        let mut sql = String::from(
            "SELECT s.id, s.name, s.branch_id, b.name, s.cutoff_date, s.years_per_bonus_ticket,
                    s.max_tickets_per_person, s.min_months_eligible, s.status, s.mc_pin,
                    s.excel_filename, s.imported_at, s.pool_hash, s.total_participants,
                    s.total_tickets, s.exclude_maternity_remote, s.locked_at, s.locked_by,
                    s.created_at, s.updated_at, s.public_id
             FROM draw_sessions s
             INNER JOIN branches b ON b.id = s.branch_id",
        );
        let mut rows = Vec::new();
        if let Some(bid) = branch_id {
            sql.push_str(" WHERE s.branch_id = ?1 ORDER BY s.created_at DESC, s.id DESC");
            let mut stmt = conn.prepare(&sql)?;
            for item in stmt.query_map(params![bid], map_session)? {
                rows.push(item?);
            }
        } else {
            sql.push_str(" ORDER BY s.created_at DESC, s.id DESC");
            let mut stmt = conn.prepare(&sql)?;
            for item in stmt.query_map([], map_session)? {
                rows.push(item?);
            }
        }

        Ok(rows)
    }

    pub fn get_session(&self, session_id: i64) -> StoreResult<DrawSessionRecord> {
        let conn = self.lock();
        get_session_tx(&conn, session_id)
    }

    pub fn get_session_by_public_id(&self, public_id: &str) -> StoreResult<DrawSessionRecord> {
        let conn = self.lock();
        conn.query_row(
            "SELECT s.id, s.name, s.branch_id, b.name, s.cutoff_date, s.years_per_bonus_ticket,
                    s.max_tickets_per_person, s.min_months_eligible, s.status, s.mc_pin,
                    s.excel_filename, s.imported_at, s.pool_hash, s.total_participants,
                    s.total_tickets, s.exclude_maternity_remote, s.locked_at, s.locked_by,
                    s.created_at, s.updated_at, s.public_id
             FROM draw_sessions s
             INNER JOIN branches b ON b.id = s.branch_id
             WHERE LOWER(s.public_id) = LOWER(?1)",
            params![public_id.trim()],
            map_session,
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("Session '{public_id}' not found.")))
    }

    pub fn create_session(&self, input: &NewDrawSession<'_>) -> StoreResult<DrawSessionRecord> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let branch = ensure_branch_tx(&tx, input.branch_name.trim())?;
        let now = now_14();
        tx.execute(
            "INSERT INTO draw_sessions (
                public_id, name, branch_id, cutoff_date, years_per_bonus_ticket, max_tickets_per_person,
                min_months_eligible, status, mc_pin, total_participants, total_tickets,
                created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'DRAFT', ?8, 0, 0, ?9, ?9)",
            params![
                input.public_id.trim(),
                input.name.trim(),
                branch.id,
                input.cutoff_date,
                input.years_per_bonus_ticket,
                input.max_tickets_per_person,
                input.min_months_eligible,
                input.mc_pin,
                now,
            ],
        )?;
        let id = tx.last_insert_rowid();
        let created = get_session_tx(&tx, id)?;
        tx.commit()?;
        Ok(created)
    }

    pub fn update_session(&self, session_id: i64, input: &UpdateDrawSession<'_>) -> StoreResult<DrawSessionRecord> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let existing = get_session_tx(&tx, session_id)?;
        if existing.status != "DRAFT" {
            return Err(StoreError::InvalidState("Session is locked and cannot be modified.".to_string()));
        }

        let branch = ensure_branch_tx(&tx, input.branch_name.trim())?;
        tx.execute(
            "UPDATE draw_sessions
             SET name = ?1, branch_id = ?2, cutoff_date = ?3, years_per_bonus_ticket = ?4,
                 max_tickets_per_person = ?5, min_months_eligible = ?6, updated_at = ?7
             WHERE id = ?8",
            params![
                input.name.trim(),
                branch.id,
                input.cutoff_date,
                input.years_per_bonus_ticket,
                input.max_tickets_per_person,
                input.min_months_eligible,
                now_14(),
                session_id,
            ],
        )?;
        let updated = get_session_tx(&tx, session_id)?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn delete_session(&self, session_id: i64) -> StoreResult<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let _ = get_session_tx(&tx, session_id)?;
        tx.execute("DELETE FROM rounds WHERE session_id = ?1", params![session_id])?;
        tx.execute("DELETE FROM participants WHERE session_id = ?1", params![session_id])?;
        tx.execute("DELETE FROM draw_sessions WHERE id = ?1", params![session_id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn rotate_mc_pin(&self, session_id: i64, new_pin: &str) -> StoreResult<DrawSessionRecord> {
        let conn = self.lock();
        let _ = get_session_tx(&conn, session_id)?;
        conn.execute(
            "UPDATE draw_sessions SET mc_pin = ?1, updated_at = ?2 WHERE id = ?3",
            params![new_pin, now_14(), session_id],
        )?;
        get_session_tx(&conn, session_id)
    }

    pub fn replace_session_participants(
        &self,
        session_id: i64,
        branch_name: Option<&str>,
        excel_filename: &str,
        allow_replace: bool,
        rows: &[ParticipantInsert],
    ) -> StoreResult<DrawSessionRecord> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let existing = get_session_tx(&tx, session_id)?;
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
                ensure_branch_tx(&tx, trimmed)?.id
            } else {
                existing.branch_id
            }
        } else {
            existing.branch_id
        };

        tx.execute("DELETE FROM participants WHERE session_id = ?1", params![session_id])?;
        let mut eligible_count: u32 = 0;
        let mut total_tickets: u32 = 0;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO participants (
                    session_id, employee_code, full_name, chinese_name, department_name,
                    hire_date, seniority_years, ticket_count, is_business_trip, is_maternity_leave,
                    is_remote, eligible, status
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            )?;
            for p in rows {
                stmt.execute(params![
                    session_id,
                    p.employee_code,
                    p.full_name,
                    p.chinese_name,
                    p.department_name,
                    p.hire_date,
                    p.seniority_years,
                    p.ticket_count,
                    i32::from(p.is_business_trip),
                    i32::from(p.is_maternity_leave),
                    i32::from(p.is_remote),
                    i32::from(p.eligible),
                    p.status,
                ])?;
                if p.eligible && p.ticket_count > 0 {
                    eligible_count += 1;
                    total_tickets += p.ticket_count;
                }
            }
        }

        let now = now_14();
        tx.execute(
            "UPDATE draw_sessions
             SET branch_id = ?1, excel_filename = ?2, imported_at = ?3,
                 total_participants = ?4, total_tickets = ?5, updated_at = ?3
             WHERE id = ?6",
            params![branch_id, excel_filename, now, eligible_count, total_tickets, session_id],
        )?;
        let updated = get_session_tx(&tx, session_id)?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn recalculate_session_participants(
        &self,
        session_id: i64,
        updates: &[(i64, u32, u32, &str)],
        eligible_count: u32,
        total_tickets: u32,
    ) -> StoreResult<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "UPDATE participants SET seniority_years = ?1, ticket_count = ?2, status = ?3 WHERE id = ?4 AND session_id = ?5",
            )?;
            for &(pid, years, tickets, status) in updates {
                stmt.execute(params![years, tickets, status, pid, session_id])?;
            }
        }

        tx.execute(
            "UPDATE draw_sessions SET total_participants = ?1, total_tickets = ?2, updated_at = ?3 WHERE id = ?4",
            params![eligible_count, total_tickets, now_14(), session_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn list_participants(&self, session_id: i64) -> StoreResult<Vec<ParticipantRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                    hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                    ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                    eligible, status, won_round_no, won_ticket_no, won_at
             FROM participants
             WHERE session_id = ?1
             ORDER BY employee_code ASC",
        )?;
        let rows = stmt.query_map(params![session_id], map_participant)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_eligible_participants(&self, session_id: i64) -> StoreResult<Vec<ParticipantRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                    hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                    ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                    eligible, status, won_round_no, won_ticket_no, won_at
             FROM participants
             WHERE session_id = ?1 AND status = 'ELIGIBLE'
             ORDER BY employee_code ASC",
        )?;
        let rows = stmt.query_map(params![session_id], map_participant)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn find_participant_by_code(&self, session_id: i64, employee_code: &str) -> StoreResult<Option<ParticipantRecord>> {
        let conn = self.lock();
        conn.query_row(
            "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                    hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                    ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                    eligible, status, won_round_no, won_ticket_no, won_at
             FROM participants
             WHERE session_id = ?1 AND LOWER(employee_code) = LOWER(?2)",
            params![session_id, employee_code.trim()],
            map_participant,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn set_participant_eligibility(
        &self,
        session_id: i64,
        participant_id: i64,
        eligible: bool,
        seniority_years: u32,
        ticket_count: u32,
        status: &str,
    ) -> StoreResult<ParticipantRecord> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let changed = tx.execute(
            "UPDATE participants
             SET eligible = ?1, seniority_years = ?2, ticket_count = ?3, status = ?4
             WHERE id = ?5 AND session_id = ?6",
            params![i32::from(eligible), seniority_years, ticket_count, status, participant_id, session_id],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound("Participant not found in this session.".to_string()));
        }

        let (elig_cnt, total_tickets): (u32, u32) = tx.query_row(
            "SELECT COUNT(*), COALESCE(SUM(ticket_count), 0)
             FROM participants WHERE session_id = ?1 AND eligible = 1 AND ticket_count > 0",
            params![session_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        tx.execute(
            "UPDATE draw_sessions SET total_participants = ?1, total_tickets = ?2, updated_at = ?3 WHERE id = ?4",
            params![elig_cnt, total_tickets, now_14(), session_id],
        )?;
        let record = tx.query_row(
            "SELECT id, session_id, employee_code, full_name, chinese_name, department_name,
                    hire_date, seniority_years, ticket_count, ticket_from, ticket_to,
                    ticket_numbers, is_business_trip, is_maternity_leave, is_remote,
                    eligible, status, won_round_no, won_ticket_no, won_at
             FROM participants WHERE id = ?1",
            params![participant_id],
            map_participant,
        )?;
        tx.commit()?;
        Ok(record)
    }

    pub fn lock_session(
        &self,
        session_id: i64,
        assignments: &[LockAssignment<'_>],
        pool_hash: &str,
        eligible_count: u32,
        total_tickets: u32,
        locked_by: &str,
    ) -> StoreResult<DrawSessionRecord> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "UPDATE participants
                 SET seniority_years = ?1, ticket_count = ?2, ticket_from = ?3, ticket_to = ?4,
                     ticket_numbers = ?5, status = ?6
                 WHERE id = ?7 AND session_id = ?8",
            )?;
            for a in assignments {
                let encoded = encode_ticket_numbers(&a.ticket_numbers);
                stmt.execute(params![
                    a.seniority_years,
                    a.ticket_count,
                    a.ticket_from,
                    a.ticket_to,
                    encoded,
                    a.status,
                    a.participant_id,
                    session_id
                ])?;
            }
        }

        let now = now_14();
        tx.execute(
            "UPDATE draw_sessions
             SET pool_hash = ?1, total_participants = ?2, total_tickets = ?3,
                 status = 'LOCKED', locked_at = ?4, locked_by = ?5, updated_at = ?4
             WHERE id = ?6",
            params![pool_hash, eligible_count, total_tickets, now, locked_by, session_id],
        )?;
        let updated = get_session_tx(&tx, session_id)?;
        tx.commit()?;
        Ok(updated)
    }

    pub fn set_session_status(&self, session_id: i64, status: &str) -> StoreResult<DrawSessionRecord> {
        let conn = self.lock();
        conn.execute(
            "UPDATE draw_sessions SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status, now_14(), session_id],
        )?;
        get_session_tx(&conn, session_id)
    }

    pub fn set_exclude_maternity_remote(&self, session_id: i64, exclude: bool) -> StoreResult<DrawSessionRecord> {
        let conn = self.lock();
        conn.execute(
            "UPDATE draw_sessions SET exclude_maternity_remote = ?1, updated_at = ?2 WHERE id = ?3",
            params![i32::from(exclude), now_14(), session_id],
        )?;
        get_session_tx(&conn, session_id)
    }

    pub fn remaining_counts(&self, session_id: i64) -> StoreResult<(u32, u32)> {
        let conn = self.lock();
        conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(ticket_count), 0)
             FROM participants WHERE session_id = ?1 AND status = 'ELIGIBLE'",
            params![session_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(Into::into)
    }

    // ---- Rounds ----

    pub fn list_rounds(&self, session_id: i64) -> StoreResult<Vec<RoundRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, session_id, round_no, status, remaining_participants_count,
                    remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                    client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                    winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                    winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
             FROM rounds
             WHERE session_id = ?1
             ORDER BY round_no ASC",
        )?;
        let rows = stmt.query_map(params![session_id], map_round)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_round(&self, session_id: i64, round_no: u32) -> StoreResult<RoundRecord> {
        let conn = self.lock();
        conn.query_row(
            "SELECT id, session_id, round_no, status, remaining_participants_count,
                    remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                    client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                    winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                    winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
             FROM rounds
             WHERE session_id = ?1 AND round_no = ?2",
            params![session_id, round_no],
            map_round,
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("Round #{round_no} not found.")))
    }

    pub fn get_latest_round(&self, session_id: i64) -> StoreResult<Option<RoundRecord>> {
        let conn = self.lock();
        conn.query_row(
            "SELECT id, session_id, round_no, status, remaining_participants_count,
                    remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                    client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                    winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                    winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
             FROM rounds
             WHERE session_id = ?1
             ORDER BY round_no DESC LIMIT 1",
            params![session_id],
            map_round,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn insert_committed_round(&self, input: &NewCommittedRound<'_>) -> StoreResult<RoundRecord> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let now = now_14();
        tx.execute(
            "INSERT INTO rounds (
                session_id, round_no, status, remaining_participants_count, remaining_tickets_count,
                prev_round_hash, server_seed_hash, server_seed, nonce_counter, triggered_by, created_at
            ) VALUES (?1, ?2, 'COMMITTED', ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9)",
            params![
                input.session_id,
                input.round_no,
                input.remaining_participants_count,
                input.remaining_tickets_count,
                input.prev_round_hash,
                input.server_seed_hash,
                input.server_seed,
                input.triggered_by,
                now,
            ],
        )?;
        tx.execute(
            "UPDATE draw_sessions SET status = 'RUNNING', updated_at = ?1 WHERE id = ?2 AND status = 'LOCKED'",
            params![now, input.session_id],
        )?;
        let id = tx.last_insert_rowid();
        let round = tx.query_row(
            "SELECT id, session_id, round_no, status, remaining_participants_count,
                    remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                    client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                    winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                    winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
             FROM rounds WHERE id = ?1",
            params![id],
            map_round,
        )?;
        tx.commit()?;
        Ok(round)
    }

    pub fn set_round_spinning(&self, session_id: i64, round_no: u32, triggered_by: &str) -> StoreResult<RoundRecord> {
        let conn = self.lock();
        conn.execute(
            "UPDATE rounds SET status = 'SPINNING', triggered_by = ?1 WHERE session_id = ?2 AND round_no = ?3",
            params![triggered_by, session_id, round_no],
        )?;
        conn.query_row(
            "SELECT id, session_id, round_no, status, remaining_participants_count,
                    remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                    client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                    winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                    winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
             FROM rounds WHERE session_id = ?1 AND round_no = ?2",
            params![session_id, round_no],
            map_round,
        )
        .map_err(Into::into)
    }

    pub fn complete_round(&self, u: &CompleteRoundUpdate<'_>) -> StoreResult<RoundRecord> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE participants
             SET status = 'WON', won_round_no = ?1, won_ticket_no = ?2, won_at = ?3
             WHERE id = ?4 AND session_id = ?5",
            params![u.round_no, u.winning_ticket_no, u.drawn_at, u.winner.id, u.session_id],
        )?;
        tx.execute(
            "UPDATE rounds
             SET status = 'WON',
                 remaining_participants_count = ?1,
                 remaining_tickets_count = ?2,
                 client_seed = ?3,
                 nonce_counter = ?4,
                 result_hash = ?5,
                 winning_ticket_index = ?6,
                 winning_ticket_no = ?7,
                 winner_participant_id = ?8,
                 winner_employee_code = ?9,
                 winner_full_name = ?10,
                 winner_chinese_name = ?11,
                 winner_department_name = ?12,
                 winner_is_business_trip = ?13,
                 triggered_by = ?14,
                 drawn_at = ?15
             WHERE session_id = ?16 AND round_no = ?17",
            params![
                u.remaining_participants_count,
                u.remaining_tickets_count,
                u.client_seed,
                u.nonce_counter,
                u.result_hash,
                u.winning_ticket_index as i64,
                u.winning_ticket_no,
                u.winner.id,
                u.winner.employee_code,
                u.winner.full_name,
                u.winner.chinese_name,
                u.winner.department_name,
                i32::from(u.winner.is_business_trip),
                u.triggered_by,
                u.drawn_at,
                u.session_id,
                u.round_no,
            ],
        )?;
        let round = tx.query_row(
            "SELECT id, session_id, round_no, status, remaining_participants_count,
                    remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                    client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                    winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                    winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
             FROM rounds WHERE session_id = ?1 AND round_no = ?2",
            params![u.session_id, u.round_no],
            map_round,
        )?;
        tx.commit()?;
        Ok(round)
    }

    pub fn void_absent_round(&self, session_id: i64, round_no: u32, reason: &str) -> StoreResult<RoundRecord> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let winner_pid: Option<i64> = tx.query_row(
            "SELECT winner_participant_id FROM rounds WHERE session_id = ?1 AND round_no = ?2",
            params![session_id, round_no],
            |r| r.get(0),
        )?;
        if let Some(pid) = winner_pid {
            tx.execute(
                "UPDATE participants SET status = 'ABSENT' WHERE id = ?1 AND session_id = ?2",
                params![pid, session_id],
            )?;
        }

        tx.execute(
            "UPDATE rounds SET status = 'VOIDED_ABSENT', void_reason = ?1 WHERE session_id = ?2 AND round_no = ?3",
            params![reason, session_id, round_no],
        )?;
        let round = tx.query_row(
            "SELECT id, session_id, round_no, status, remaining_participants_count,
                    remaining_tickets_count, prev_round_hash, server_seed_hash, server_seed,
                    client_seed, nonce_counter, result_hash, winning_ticket_index, winning_ticket_no,
                    winner_participant_id, winner_employee_code, winner_full_name, winner_chinese_name,
                    winner_department_name, winner_is_business_trip, triggered_by, drawn_at, void_reason, created_at
             FROM rounds WHERE session_id = ?1 AND round_no = ?2",
            params![session_id, round_no],
            map_round,
        )?;
        tx.commit()?;
        Ok(round)
    }
}

fn map_user(r: &Row<'_>) -> rusqlite::Result<UserRecord> {
    Ok(UserRecord {
        id: r.get(0)?,
        username: r.get(1)?,
        password_hash: r.get(2)?,
        role: r.get(3)?,
        branch_id: r.get(4)?,
        branch_name: r.get(5)?,
        created_at: r.get(6)?,
    })
}

fn ensure_branch_tx(conn: &Connection, name: &str) -> StoreResult<BranchRecord> {
    if let Some(existing) = conn
        .query_row(
            "SELECT id, name, created_at FROM branches WHERE LOWER(name) = LOWER(?1)",
            params![name],
            |r| {
                Ok(BranchRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    created_at: r.get(2)?,
                })
            },
        )
        .optional()?
    {
        return Ok(existing);
    }

    let now = now_14();
    conn.execute(
        "INSERT INTO branches (name, created_at) VALUES (?1, ?2)",
        params![name, now],
    )?;
    Ok(BranchRecord {
        id: conn.last_insert_rowid(),
        name: name.to_string(),
        created_at: now,
    })
}

fn backfill_missing_public_ids_sqlite(conn: &Connection) -> StoreResult<()> {
    let mut stmt = conn.prepare(
        "SELECT id FROM draw_sessions WHERE public_id IS NULL OR TRIM(public_id) = ''",
    )?;
    let ids = stmt
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    for id in ids {
        let uuid = ld_core::generate_uuid_v4();
        conn.execute(
            "UPDATE draw_sessions SET public_id = ?1 WHERE id = ?2",
            params![uuid, id],
        )?;
    }

    Ok(())
}

fn get_session_tx(conn: &Connection, session_id: i64) -> StoreResult<DrawSessionRecord> {
    conn.query_row(
        "SELECT s.id, s.name, s.branch_id, b.name, s.cutoff_date, s.years_per_bonus_ticket,
                s.max_tickets_per_person, s.min_months_eligible, s.status, s.mc_pin,
                s.excel_filename, s.imported_at, s.pool_hash, s.total_participants,
                s.total_tickets, s.exclude_maternity_remote, s.locked_at, s.locked_by,
                s.created_at, s.updated_at, s.public_id
         FROM draw_sessions s
         INNER JOIN branches b ON b.id = s.branch_id
         WHERE s.id = ?1",
        params![session_id],
        map_session,
    )
    .optional()?
    .ok_or_else(|| StoreError::NotFound(format!("Session #{session_id} not found.")))
}

fn map_session(r: &Row<'_>) -> rusqlite::Result<DrawSessionRecord> {
    let exclude_int: i32 = r.get(15)?;
    let public_id: Option<String> = r.get(20)?;
    Ok(DrawSessionRecord {
        id: r.get(0)?,
        public_id: public_id.unwrap_or_default(),
        name: r.get(1)?,
        branch_id: r.get(2)?,
        branch_name: r.get(3)?,
        cutoff_date: r.get(4)?,
        years_per_bonus_ticket: r.get(5)?,
        max_tickets_per_person: r.get(6)?,
        min_months_eligible: r.get(7)?,
        status: r.get(8)?,
        mc_pin: r.get(9)?,
        excel_filename: r.get(10)?,
        imported_at: r.get(11)?,
        pool_hash: r.get(12)?,
        total_participants: r.get(13)?,
        total_tickets: r.get(14)?,
        exclude_maternity_remote: exclude_int != 0,
        locked_at: r.get(16)?,
        locked_by: r.get(17)?,
        created_at: r.get(18)?,
        updated_at: r.get(19)?,
    })
}

fn map_participant(r: &Row<'_>) -> rusqlite::Result<ParticipantRecord> {
    let raw_tickets: Option<String> = r.get(11)?;
    let bt_int: i32 = r.get(12)?;
    let mat_int: i32 = r.get(13)?;
    let rem_int: i32 = r.get(14)?;
    let eligible_int: i32 = r.get(15)?;
    Ok(ParticipantRecord {
        id: r.get(0)?,
        session_id: r.get(1)?,
        employee_code: r.get(2)?,
        full_name: r.get(3)?,
        chinese_name: r.get(4)?,
        department_name: r.get(5)?,
        hire_date: r.get(6)?,
        seniority_years: r.get(7)?,
        ticket_count: r.get(8)?,
        ticket_from: r.get(9)?,
        ticket_to: r.get(10)?,
        ticket_numbers: decode_ticket_numbers(raw_tickets.as_deref()),
        is_business_trip: bt_int != 0,
        is_maternity_leave: mat_int != 0,
        is_remote: rem_int != 0,
        eligible: eligible_int != 0,
        status: r.get(16)?,
        won_round_no: r.get(17)?,
        won_ticket_no: r.get(18)?,
        won_at: r.get(19)?,
    })
}

fn map_round(r: &Row<'_>) -> rusqlite::Result<RoundRecord> {
    let idx: Option<i64> = r.get(12)?;
    let bt_int: i32 = r.get(19)?;
    Ok(RoundRecord {
        id: r.get(0)?,
        session_id: r.get(1)?,
        round_no: r.get(2)?,
        status: r.get(3)?,
        remaining_participants_count: r.get(4)?,
        remaining_tickets_count: r.get(5)?,
        prev_round_hash: r.get(6)?,
        server_seed_hash: r.get(7)?,
        server_seed: r.get(8)?,
        client_seed: r.get(9)?,
        nonce_counter: r.get(10)?,
        result_hash: r.get(11)?,
        winning_ticket_index: idx.map(|v| v as u64),
        winning_ticket_no: r.get(13)?,
        winner_participant_id: r.get(14)?,
        winner_employee_code: r.get(15)?,
        winner_full_name: r.get(16)?,
        winner_chinese_name: r.get(17)?,
        winner_department_name: r.get(18)?,
        winner_is_business_trip: bt_int != 0,
        triggered_by: r.get(20)?,
        drawn_at: r.get(21)?,
        void_reason: r.get(22)?,
        created_at: r.get(23)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_session_import_lock_and_round_lifecycle() {
        let store = SqliteBackend::open_in_memory().unwrap();
        let public_id = ld_core::generate_uuid_v4();
        let s = store
            .create_session(&NewDrawSession {
                public_id: &public_id,
                name: "Tất niên 2026",
                branch_name: "Bình Dương",
                cutoff_date: "20261231",
                years_per_bonus_ticket: 5,
                max_tickets_per_person: Some(4),
                min_months_eligible: 0,
                mc_pin: "123456",
            })
            .unwrap();
        assert_eq!(s.public_id, public_id);
        assert_eq!(store.get_session_by_public_id(&public_id).unwrap().id, s.id);
        assert_eq!(s.branch_name, "Bình Dương");
        assert_eq!(store.list_branches().unwrap().len(), 1);

        let rows = vec![
            ParticipantInsert {
                employee_code: "001".into(),
                full_name: Some("Alice".into()),
                chinese_name: None,
                department_name: Some("IT".into()),
                hire_date: Some("20100101".into()),
                seniority_years: 16,
                ticket_count: 4,
                is_business_trip: true,
                is_maternity_leave: false,
                is_remote: false,
                eligible: true,
                status: "ELIGIBLE".into(),
            },
            ParticipantInsert {
                employee_code: "002".into(),
                full_name: Some("Bob".into()),
                chinese_name: None,
                department_name: Some("HR".into()),
                hire_date: Some("20250101".into()),
                seniority_years: 1,
                ticket_count: 1,
                is_business_trip: false,
                is_maternity_leave: true,
                is_remote: false,
                eligible: true,
                status: "ELIGIBLE".into(),
            },
        ];
        let imported = store
            .replace_session_participants(s.id, Some("Bình Dương"), "emp.xlsx", false, &rows)
            .unwrap();
        assert_eq!(imported.total_participants, 2);
        assert_eq!(imported.total_tickets, 5);
        assert!(!imported.exclude_maternity_remote);

        let toggled = store.set_exclude_maternity_remote(s.id, true).unwrap();
        assert!(toggled.exclude_maternity_remote);

        // Second import without replace=true fails
        assert!(store
            .replace_session_participants(s.id, None, "emp2.xlsx", false, &rows)
            .is_err());

        // Lock session
        let parts = store.list_participants(s.id).unwrap();
        let locked = store
            .lock_session(
                s.id,
                &[
                    LockAssignment {
                        participant_id: parts[0].id,
                        seniority_years: 16,
                        ticket_count: 4,
                        ticket_from: Some(1),
                        ticket_to: Some(4),
                        ticket_numbers: vec![1, 3, 4, 5],
                        status: "ELIGIBLE",
                    },
                    LockAssignment {
                        participant_id: parts[1].id,
                        seniority_years: 1,
                        ticket_count: 1,
                        ticket_from: Some(5),
                        ticket_to: Some(5),
                        ticket_numbers: vec![2],
                        status: "ELIGIBLE",
                    },
                ],
                "poolhash123",
                2,
                5,
                "admin",
            )
            .unwrap();
        assert_eq!(locked.status, "LOCKED");
        let reloaded_parts = store.list_participants(s.id).unwrap();
        assert_eq!(reloaded_parts[0].ticket_numbers, vec![1, 3, 4, 5]);
        assert!(reloaded_parts[0].is_business_trip);
        assert!(reloaded_parts[1].is_maternity_leave);

        let committed = store
            .insert_committed_round(&NewCommittedRound {
                session_id: s.id,
                round_no: 1,
                remaining_participants_count: 2,
                remaining_tickets_count: 5,
                prev_round_hash: "poolhash123",
                server_seed_hash: "seedhash",
                server_seed: "seedsecret",
                triggered_by: "mc",
            })
            .unwrap();
        assert_eq!(committed.status, "COMMITTED");
        assert_eq!(store.get_session(s.id).unwrap().status, "RUNNING");

        let won = store
            .complete_round(&CompleteRoundUpdate {
                session_id: s.id,
                round_no: 1,
                remaining_participants_count: 2,
                remaining_tickets_count: 5,
                client_seed: "888666",
                nonce_counter: 0,
                result_hash: "resulthash",
                winning_ticket_index: 2,
                winning_ticket_no: 3,
                winner: &parts[0],
                triggered_by: "mc",
                drawn_at: "20261231200000",
            })
            .unwrap();
        assert_eq!(won.status, "WON");
        assert!(won.winner_is_business_trip);
        assert_eq!(store.remaining_counts(s.id).unwrap(), (1, 1));

        store.delete_session(s.id).unwrap();
        assert!(store.list_sessions(None).unwrap().is_empty());
        assert!(store.list_participants(s.id).unwrap().is_empty());
        assert!(store.list_rounds(s.id).unwrap().is_empty());
    }

    #[test]
    fn user_branch_scope_and_session_revocation() {
        let store = SqliteBackend::open_in_memory().unwrap();
        let branch = store.ensure_branch("Tiền Giang").unwrap();
        let super_user = store.create_user("rootadmin", "hash1", "admin", None).unwrap();
        let branch_user = store
            .create_user("tg_admin", "hash2", "branch_admin", Some(branch.id))
            .unwrap();
        assert!(super_user.branch_id.is_none());
        assert_eq!(branch_user.branch_id, Some(branch.id));
        assert_eq!(branch_user.branch_name.as_deref(), Some("Tiền Giang"));

        let list = store.list_users().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].username, "rootadmin");
        assert_eq!(list[1].username, "tg_admin");

        store
            .create_auth_session("tok-tg", branch_user.id, "2099-01-01T00:00:00Z")
            .unwrap();
        let sess = store
            .find_auth_session("tok-tg", "2026-01-01T00:00:00Z")
            .unwrap()
            .expect("session should exist");
        assert_eq!(sess.branch_id, Some(branch.id));
        assert_eq!(sess.branch_name.as_deref(), Some("Tiền Giang"));
        assert!(!sess.is_super_admin());

        store.update_user_password(branch_user.id, "hash-new").unwrap();
        assert!(store
            .find_auth_session("tok-tg", "2026-01-01T00:00:00Z")
            .unwrap()
            .is_none());

        store.delete_user(branch_user.id).unwrap();
        assert!(store.find_user_by_id(branch_user.id).unwrap().is_none());
    }
}
