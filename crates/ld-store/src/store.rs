//! Unified async `Store` wrapping `SqliteBackend`, `PostgresBackend`, or `MssqlBackend`
//! behind a `tokio::sync::RwLock` so the Setup Wizard can live-swap backends.

use std::path::Path;

use tokio::sync::RwLock;

use crate::error::StoreResult;
use crate::model::{
    AuthSessionRecord, BackendKind, BranchRecord, CompleteRoundUpdate, DrawSessionRecord,
    LockAssignment, MssqlConfig, NewCommittedRound, NewDrawSession, ParticipantInsert,
    ParticipantRecord, PostgresConfig, RoundRecord, UpdateDrawSession, UserRecord,
};
use crate::mssql::MssqlBackend;
use crate::postgres::PostgresBackend;
use crate::sqlite::SqliteBackend;

enum Backend {
    Sqlite(SqliteBackend),
    Postgres(PostgresBackend),
    Mssql(Box<MssqlBackend>),
}

pub struct Store {
    inner: RwLock<Backend>,
}

impl Store {
    pub fn open_sqlite(path: &Path) -> StoreResult<Self> {
        Ok(Self {
            inner: RwLock::new(Backend::Sqlite(SqliteBackend::open(path)?)),
        })
    }

    pub fn open_in_memory() -> StoreResult<Self> {
        Ok(Self {
            inner: RwLock::new(Backend::Sqlite(SqliteBackend::open_in_memory()?)),
        })
    }

    pub async fn open_postgres(cfg: PostgresConfig) -> StoreResult<Self> {
        Ok(Self {
            inner: RwLock::new(Backend::Postgres(PostgresBackend::open(cfg).await?)),
        })
    }

    pub async fn open_mssql(cfg: MssqlConfig) -> StoreResult<Self> {
        Ok(Self {
            inner: RwLock::new(Backend::Mssql(Box::new(MssqlBackend::open(cfg).await?))),
        })
    }

    pub async fn switch_to_sqlite(&self, path: &Path) -> StoreResult<String> {
        let next = SqliteBackend::open(path)?;
        let desc = next.describe().to_string();
        let mut guard = self.inner.write().await;
        *guard = Backend::Sqlite(next);
        Ok(desc)
    }

    pub async fn switch_to_postgres(&self, cfg: PostgresConfig) -> StoreResult<String> {
        let next = PostgresBackend::open(cfg).await?;
        let desc = next.describe().to_string();
        let mut guard = self.inner.write().await;
        *guard = Backend::Postgres(next);
        Ok(desc)
    }

    pub async fn switch_to_mssql(&self, cfg: MssqlConfig) -> StoreResult<String> {
        let next = MssqlBackend::open(cfg).await?;
        let desc = next.describe().to_string();
        let mut guard = self.inner.write().await;
        *guard = Backend::Mssql(Box::new(next));
        Ok(desc)
    }

    pub async fn backend_kind(&self) -> BackendKind {
        match &*self.inner.read().await {
            Backend::Sqlite(_) => BackendKind::Sqlite,
            Backend::Postgres(_) => BackendKind::Postgres,
            Backend::Mssql(_) => BackendKind::Mssql,
        }
    }

    pub async fn describe(&self) -> String {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.describe().to_string(),
            Backend::Postgres(b) => b.describe().to_string(),
            Backend::Mssql(b) => b.describe().to_string(),
        }
    }

    // ---- Users & Auth Sessions ----

    pub async fn count_users(&self) -> StoreResult<i64> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.count_users(),
            Backend::Postgres(b) => b.count_users().await,
            Backend::Mssql(b) => b.count_users().await,
        }
    }

    pub async fn create_user(
        &self,
        username: &str,
        password_hash: &str,
        role: &str,
        branch_id: Option<i64>,
    ) -> StoreResult<UserRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.create_user(username, password_hash, role, branch_id),
            Backend::Postgres(b) => b.create_user(username, password_hash, role, branch_id).await,
            Backend::Mssql(b) => b.create_user(username, password_hash, role, branch_id).await,
        }
    }

    pub async fn list_users(&self) -> StoreResult<Vec<UserRecord>> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.list_users(),
            Backend::Postgres(b) => b.list_users().await,
            Backend::Mssql(b) => b.list_users().await,
        }
    }

    pub async fn find_user_by_id(&self, user_id: i64) -> StoreResult<Option<UserRecord>> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.find_user_by_id(user_id),
            Backend::Postgres(b) => b.find_user_by_id(user_id).await,
            Backend::Mssql(b) => b.find_user_by_id(user_id).await,
        }
    }

    pub async fn find_user_by_username(&self, username: &str) -> StoreResult<Option<UserRecord>> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.find_user_by_username(username),
            Backend::Postgres(b) => b.find_user_by_username(username).await,
            Backend::Mssql(b) => b.find_user_by_username(username).await,
        }
    }

    pub async fn update_user_password(&self, user_id: i64, password_hash: &str) -> StoreResult<()> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.update_user_password(user_id, password_hash),
            Backend::Postgres(b) => b.update_user_password(user_id, password_hash).await,
            Backend::Mssql(b) => b.update_user_password(user_id, password_hash).await,
        }
    }

    pub async fn delete_user(&self, user_id: i64) -> StoreResult<()> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.delete_user(user_id),
            Backend::Postgres(b) => b.delete_user(user_id).await,
            Backend::Mssql(b) => b.delete_user(user_id).await,
        }
    }

    pub async fn create_auth_session(&self, token_hash: &str, user_id: i64, expires_at: &str) -> StoreResult<()> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.create_auth_session(token_hash, user_id, expires_at),
            Backend::Postgres(b) => b.create_auth_session(token_hash, user_id, expires_at).await,
            Backend::Mssql(b) => b.create_auth_session(token_hash, user_id, expires_at).await,
        }
    }

    pub async fn find_auth_session(&self, token_hash: &str, now_iso: &str) -> StoreResult<Option<AuthSessionRecord>> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.find_auth_session(token_hash, now_iso),
            Backend::Postgres(b) => b.find_auth_session(token_hash, now_iso).await,
            Backend::Mssql(b) => b.find_auth_session(token_hash, now_iso).await,
        }
    }

    pub async fn delete_auth_session(&self, token_hash: &str) -> StoreResult<()> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.delete_auth_session(token_hash),
            Backend::Postgres(b) => b.delete_auth_session(token_hash).await,
            Backend::Mssql(b) => b.delete_auth_session(token_hash).await,
        }
    }

    pub async fn delete_expired_sessions(&self, now_iso: &str) -> StoreResult<usize> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.delete_expired_sessions(now_iso),
            Backend::Postgres(b) => b.delete_expired_sessions(now_iso).await,
            Backend::Mssql(b) => b.delete_expired_sessions(now_iso).await,
        }
    }

    // ---- Branches ----

    pub async fn list_branches(&self) -> StoreResult<Vec<BranchRecord>> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.list_branches(),
            Backend::Postgres(b) => b.list_branches().await,
            Backend::Mssql(b) => b.list_branches().await,
        }
    }

    pub async fn get_branch(&self, branch_id: i64) -> StoreResult<BranchRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.get_branch(branch_id),
            Backend::Postgres(b) => b.get_branch(branch_id).await,
            Backend::Mssql(b) => b.get_branch(branch_id).await,
        }
    }

    pub async fn ensure_branch(&self, name: &str) -> StoreResult<BranchRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.ensure_branch(name),
            Backend::Postgres(b) => b.ensure_branch(name).await,
            Backend::Mssql(b) => b.ensure_branch(name).await,
        }
    }

    // ---- Draw Sessions ----

    pub async fn list_sessions(&self, branch_id: Option<i64>) -> StoreResult<Vec<DrawSessionRecord>> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.list_sessions(branch_id),
            Backend::Postgres(b) => b.list_sessions(branch_id).await,
            Backend::Mssql(b) => b.list_sessions(branch_id).await,
        }
    }

    pub async fn get_session(&self, session_id: i64) -> StoreResult<DrawSessionRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.get_session(session_id),
            Backend::Postgres(b) => b.get_session(session_id).await,
            Backend::Mssql(b) => b.get_session(session_id).await,
        }
    }

    pub async fn get_session_by_public_id(&self, public_id: &str) -> StoreResult<DrawSessionRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.get_session_by_public_id(public_id),
            Backend::Postgres(b) => b.get_session_by_public_id(public_id).await,
            Backend::Mssql(b) => b.get_session_by_public_id(public_id).await,
        }
    }

    pub async fn create_session(&self, input: &NewDrawSession<'_>) -> StoreResult<DrawSessionRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.create_session(input),
            Backend::Postgres(b) => b.create_session(input).await,
            Backend::Mssql(b) => b.create_session(input).await,
        }
    }

    pub async fn update_session(&self, session_id: i64, input: &UpdateDrawSession<'_>) -> StoreResult<DrawSessionRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.update_session(session_id, input),
            Backend::Postgres(b) => b.update_session(session_id, input).await,
            Backend::Mssql(b) => b.update_session(session_id, input).await,
        }
    }

    pub async fn delete_session(&self, session_id: i64) -> StoreResult<()> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.delete_session(session_id),
            Backend::Postgres(b) => b.delete_session(session_id).await,
            Backend::Mssql(b) => b.delete_session(session_id).await,
        }
    }

    pub async fn rotate_mc_pin(&self, session_id: i64, new_pin: &str) -> StoreResult<DrawSessionRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.rotate_mc_pin(session_id, new_pin),
            Backend::Postgres(b) => b.rotate_mc_pin(session_id, new_pin).await,
            Backend::Mssql(b) => b.rotate_mc_pin(session_id, new_pin).await,
        }
    }

    pub async fn replace_session_participants(
        &self,
        session_id: i64,
        branch_name: Option<&str>,
        excel_filename: &str,
        allow_replace: bool,
        rows: &[ParticipantInsert],
    ) -> StoreResult<DrawSessionRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.replace_session_participants(session_id, branch_name, excel_filename, allow_replace, rows),
            Backend::Postgres(b) => b.replace_session_participants(session_id, branch_name, excel_filename, allow_replace, rows).await,
            Backend::Mssql(b) => b.replace_session_participants(session_id, branch_name, excel_filename, allow_replace, rows).await,
        }
    }

    pub async fn recalculate_session_participants(
        &self,
        session_id: i64,
        updates: &[(i64, u32, u32, &str)],
        eligible_count: u32,
        total_tickets: u32,
    ) -> StoreResult<()> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.recalculate_session_participants(session_id, updates, eligible_count, total_tickets),
            Backend::Postgres(b) => b.recalculate_session_participants(session_id, updates, eligible_count, total_tickets).await,
            Backend::Mssql(b) => b.recalculate_session_participants(session_id, updates, eligible_count, total_tickets).await,
        }
    }

    pub async fn list_participants(&self, session_id: i64) -> StoreResult<Vec<ParticipantRecord>> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.list_participants(session_id),
            Backend::Postgres(b) => b.list_participants(session_id).await,
            Backend::Mssql(b) => b.list_participants(session_id).await,
        }
    }

    pub async fn list_eligible_participants(&self, session_id: i64) -> StoreResult<Vec<ParticipantRecord>> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.list_eligible_participants(session_id),
            Backend::Postgres(b) => b.list_eligible_participants(session_id).await,
            Backend::Mssql(b) => b.list_eligible_participants(session_id).await,
        }
    }

    pub async fn find_participant_by_code(&self, session_id: i64, employee_code: &str) -> StoreResult<Option<ParticipantRecord>> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.find_participant_by_code(session_id, employee_code),
            Backend::Postgres(b) => b.find_participant_by_code(session_id, employee_code).await,
            Backend::Mssql(b) => b.find_participant_by_code(session_id, employee_code).await,
        }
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
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.set_participant_eligibility(session_id, participant_id, eligible, seniority_years, ticket_count, status),
            Backend::Postgres(b) => b.set_participant_eligibility(session_id, participant_id, eligible, seniority_years, ticket_count, status).await,
            Backend::Mssql(b) => b.set_participant_eligibility(session_id, participant_id, eligible, seniority_years, ticket_count, status).await,
        }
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
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.lock_session(session_id, assignments, pool_hash, eligible_count, total_tickets, locked_by),
            Backend::Postgres(b) => b.lock_session(session_id, assignments, pool_hash, eligible_count, total_tickets, locked_by).await,
            Backend::Mssql(b) => b.lock_session(session_id, assignments, pool_hash, eligible_count, total_tickets, locked_by).await,
        }
    }

    pub async fn set_session_status(&self, session_id: i64, status: &str) -> StoreResult<DrawSessionRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.set_session_status(session_id, status),
            Backend::Postgres(b) => b.set_session_status(session_id, status).await,
            Backend::Mssql(b) => b.set_session_status(session_id, status).await,
        }
    }

    pub async fn set_exclude_maternity_remote(&self, session_id: i64, exclude: bool) -> StoreResult<DrawSessionRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.set_exclude_maternity_remote(session_id, exclude),
            Backend::Postgres(b) => b.set_exclude_maternity_remote(session_id, exclude).await,
            Backend::Mssql(b) => b.set_exclude_maternity_remote(session_id, exclude).await,
        }
    }

    pub async fn remaining_counts(&self, session_id: i64) -> StoreResult<(u32, u32)> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.remaining_counts(session_id),
            Backend::Postgres(b) => b.remaining_counts(session_id).await,
            Backend::Mssql(b) => b.remaining_counts(session_id).await,
        }
    }

    // ---- Rounds ----

    pub async fn list_rounds(&self, session_id: i64) -> StoreResult<Vec<RoundRecord>> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.list_rounds(session_id),
            Backend::Postgres(b) => b.list_rounds(session_id).await,
            Backend::Mssql(b) => b.list_rounds(session_id).await,
        }
    }

    pub async fn get_round(&self, session_id: i64, round_no: u32) -> StoreResult<RoundRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.get_round(session_id, round_no),
            Backend::Postgres(b) => b.get_round(session_id, round_no).await,
            Backend::Mssql(b) => b.get_round(session_id, round_no).await,
        }
    }

    pub async fn get_latest_round(&self, session_id: i64) -> StoreResult<Option<RoundRecord>> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.get_latest_round(session_id),
            Backend::Postgres(b) => b.get_latest_round(session_id).await,
            Backend::Mssql(b) => b.get_latest_round(session_id).await,
        }
    }

    pub async fn insert_committed_round(&self, input: &NewCommittedRound<'_>) -> StoreResult<RoundRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.insert_committed_round(input),
            Backend::Postgres(b) => b.insert_committed_round(input).await,
            Backend::Mssql(b) => b.insert_committed_round(input).await,
        }
    }

    pub async fn set_round_spinning(&self, session_id: i64, round_no: u32, triggered_by: &str) -> StoreResult<RoundRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.set_round_spinning(session_id, round_no, triggered_by),
            Backend::Postgres(b) => b.set_round_spinning(session_id, round_no, triggered_by).await,
            Backend::Mssql(b) => b.set_round_spinning(session_id, round_no, triggered_by).await,
        }
    }

    pub async fn complete_round(&self, u: &CompleteRoundUpdate<'_>) -> StoreResult<RoundRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.complete_round(u),
            Backend::Postgres(b) => b.complete_round(u).await,
            Backend::Mssql(b) => b.complete_round(u).await,
        }
    }

    pub async fn void_absent_round(&self, session_id: i64, round_no: u32, reason: &str) -> StoreResult<RoundRecord> {
        match &*self.inner.read().await {
            Backend::Sqlite(b) => b.void_absent_round(session_id, round_no, reason),
            Backend::Postgres(b) => b.void_absent_round(session_id, round_no, reason).await,
            Backend::Mssql(b) => b.void_absent_round(session_id, round_no, reason).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn postgres_url_parser_decodes_credentials_and_redacts_debug() {
        let cfg = PostgresConfig::from_url(
            "postgresql://ld_user:S%40cr%3Aet@db.internal:5433/lucky_draw?sslmode=require",
        )
        .unwrap();
        assert_eq!(cfg.username, "ld_user");
        assert_eq!(cfg.password, "S@cr:et");
        assert_eq!(cfg.host, "db.internal");
        assert_eq!(cfg.port, 5433);
        assert_eq!(cfg.database, "lucky_draw");
        assert_eq!(cfg.sslmode, "require");
        let desc = cfg.describe();
        assert!(!desc.contains("S@cr"));
        assert!(!desc.contains("et@"));
        assert!(desc.contains("db.internal:5433/lucky_draw"));
        assert!(cfg.to_pg_config().is_ok());
    }

    #[test]
    fn mssql_url_parser_decodes_credentials_and_redacts_debug() {
        let cfg = MssqlConfig::from_url(
            "mssql://sa:P%40ss%3Aw0rd@10.0.0.5:1435/LuckyDrawDB?encrypt=not_supported&trust_cert=false",
        )
        .unwrap();
        assert_eq!(cfg.username, "sa");
        assert_eq!(cfg.password, "P@ss:w0rd");
        assert_eq!(cfg.host, "10.0.0.5");
        assert_eq!(cfg.port, 1435);
        assert_eq!(cfg.database, "LuckyDrawDB");
        assert_eq!(cfg.encrypt, "not_supported");
        assert!(!cfg.trust_cert);
        let desc = cfg.describe();
        assert!(!desc.contains("P@ss"));
        assert!(!desc.contains("w0rd"));
        assert!(desc.contains("10.0.0.5:1435/LuckyDrawDB"));
    }

    #[tokio::test]
    async fn async_store_switches_and_serves() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.backend_kind().await, BackendKind::Sqlite);
        assert_eq!(store.count_users().await.unwrap(), 0);
        let b = store.ensure_branch("HN").await.unwrap();
        assert_eq!(b.name, "HN");
    }
}
