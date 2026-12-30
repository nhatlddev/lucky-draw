//! Draw orchestration service bridging `ld-core`, `ld-store`, and `LiveHub`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ld_core::{
    build_prefix_sums, calculate_seniority_years, compute_pool_hash, export_participants_xlsx,
    export_winners_xlsx, find_winner_participant_index, generate_auto_client_seed, generate_mc_pin,
    generate_server_seed, generate_uuid_v4, normalize_to_yyyy_mm_dd, parse_employee_excel,
    round_percent, select_winning_ticket, sha256_hex, shuffle_ticket_numbers, simulate_draws,
    ExportParticipantRow, ExportRoundRow, PoolHashEntry, RoundStatus, SimulationResult,
    TierSummary, VerifyResult, VerifyRoundResult, DEFAULT_MAX_TICKETS,
    DEFAULT_MIN_MONTHS_ELIGIBLE, DEFAULT_SIMULATION_ITERATIONS, DEFAULT_YEARS_PER_BONUS,
    MAX_SIMULATION_ITERATIONS, UNKNOWN_DEPARTMENT,
};
use ld_store::{
    now_14, BranchRecord, CompleteRoundUpdate, DrawSessionRecord, LockAssignment,
    NewCommittedRound, NewDrawSession, ParticipantInsert, ParticipantRecord, RoundRecord, Store,
    UpdateDrawSession,
};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::application::live::{LiveEvent, LiveHub};
use crate::error::ApiError;

const LOOKUP_CACHE_TTL: Duration = Duration::from_secs(5);

struct LookupCacheEntry {
    session: PublicSessionDto,
    remaining_participants: u32,
    remaining_tickets: u32,
    by_code: HashMap<String, ParticipantRecord>,
    cached_at: Instant,
}

#[derive(Debug, Clone, Serialize)]
pub struct PublicSessionDto {
    pub id: i64,
    pub public_id: String,
    pub name: String,
    pub branch_id: i64,
    pub branch_name: String,
    pub cutoff_date: String,
    pub years_per_bonus_ticket: u32,
    pub max_tickets_per_person: Option<u32>,
    pub min_months_eligible: u32,
    pub status: String,
    pub excel_filename: Option<String>,
    pub imported_at: Option<String>,
    pub pool_hash: Option<String>,
    pub total_participants: u32,
    pub total_tickets: u32,
    pub exclude_maternity_remote: bool,
    pub locked_at: Option<String>,
}

impl From<DrawSessionRecord> for PublicSessionDto {
    fn from(s: DrawSessionRecord) -> Self {
        Self {
            id: s.id,
            public_id: s.public_id,
            name: s.name,
            branch_id: s.branch_id,
            branch_name: s.branch_name,
            cutoff_date: s.cutoff_date,
            years_per_bonus_ticket: s.years_per_bonus_ticket,
            max_tickets_per_person: s.max_tickets_per_person,
            min_months_eligible: s.min_months_eligible,
            status: s.status,
            excel_filename: s.excel_filename,
            imported_at: s.imported_at,
            pool_hash: s.pool_hash,
            total_participants: s.total_participants,
            total_tickets: s.total_tickets,
            exclude_maternity_remote: s.exclude_maternity_remote,
            locked_at: s.locked_at,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RoundDto {
    pub id: i64,
    pub session_id: i64,
    pub round_no: u32,
    pub status: String,
    pub remaining_participants_count: u32,
    pub remaining_tickets_count: u32,
    pub prev_round_hash: String,
    pub server_seed_hash: String,
    pub server_seed: Option<String>,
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
}

impl RoundDto {
    pub fn from_record(r: RoundRecord, reveal_seed: bool) -> Self {
        Self {
            id: r.id,
            session_id: r.session_id,
            round_no: r.round_no,
            status: r.status,
            remaining_participants_count: r.remaining_participants_count,
            remaining_tickets_count: r.remaining_tickets_count,
            prev_round_hash: r.prev_round_hash,
            server_seed_hash: r.server_seed_hash,
            server_seed: if reveal_seed { Some(r.server_seed) } else { None },
            client_seed: r.client_seed,
            nonce_counter: r.nonce_counter,
            result_hash: r.result_hash,
            winning_ticket_index: r.winning_ticket_index,
            winning_ticket_no: r.winning_ticket_no,
            winner_participant_id: r.winner_participant_id,
            winner_employee_code: r.winner_employee_code,
            winner_full_name: r.winner_full_name,
            winner_chinese_name: r.winner_chinese_name,
            winner_department_name: r.winner_department_name,
            winner_is_business_trip: r.winner_is_business_trip,
            triggered_by: r.triggered_by,
            drawn_at: r.drawn_at,
            void_reason: r.void_reason,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CandidatePreview {
    pub employee_code: String,
    pub full_name: Option<String>,
    pub chinese_name: Option<String>,
    pub department_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StageStateDto {
    pub session: PublicSessionDto,
    pub remaining_participants: u32,
    pub remaining_tickets: u32,
    pub active_round: Option<RoundDto>,
    pub winners: Vec<RoundDto>,
    pub candidate_pool: Vec<CandidatePreview>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParticipantListDto {
    pub total_participants: usize,
    pub eligible_participants: usize,
    pub total_tickets: u64,
    pub missing_hire_date_count: usize,
    pub tiers: Vec<TierSummary>,
    pub participants: Vec<ParticipantRecord>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExcelImportResultDto {
    pub session: DrawSessionRecord,
    pub imported_rows: usize,
    pub missing_hire_date_count: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LookupResultDto {
    pub found: bool,
    pub session: PublicSessionDto,
    pub participant: Option<ParticipantRecord>,
    pub remaining_participants: u32,
    pub remaining_tickets: u32,
    pub win_probability_percent: f64,
}

#[derive(Debug, Deserialize)]
pub struct SessionFormInput {
    pub name: String,
    pub branch_name: String,
    pub cutoff_date: Option<String>,
    pub years_per_bonus_ticket: Option<u32>,
    pub max_tickets_per_person: Option<u32>,
    pub min_months_eligible: Option<u32>,
    pub source_session_id: Option<i64>,
}

pub struct DrawService {
    store: Arc<Store>,
    hub: Arc<LiveHub>,
    lookup_cache: RwLock<HashMap<i64, Arc<LookupCacheEntry>>>,
    public_id_index: RwLock<HashMap<String, i64>>,
}

impl DrawService {
    pub fn new(store: Arc<Store>, hub: Arc<LiveHub>) -> Self {
        Self {
            store,
            hub,
            lookup_cache: RwLock::new(HashMap::new()),
            public_id_index: RwLock::new(HashMap::new()),
        }
    }

    pub async fn resolve_session_id(&self, session_ref: &str) -> Result<i64, ApiError> {
        let trimmed = session_ref.trim();
        if trimmed.is_empty() {
            return Err(ApiError::bad_request(
                "INVALID_SESSION",
                "Session identifier is required.",
            ));
        }

        let key = trimmed.to_ascii_lowercase();
        if let Some(&id) = self.public_id_index.read().await.get(&key) {
            return Ok(id);
        }

        if let Ok(session) = self.store.get_session_by_public_id(trimmed).await {
            self.public_id_index
                .write()
                .await
                .insert(session.public_id.to_ascii_lowercase(), session.id);
            return Ok(session.id);
        }

        if let Ok(id) = trimmed.parse::<i64>() {
            if let Ok(session) = self.store.get_session(id).await {
                if !session.public_id.is_empty() {
                    self.public_id_index
                        .write()
                        .await
                        .insert(session.public_id.to_ascii_lowercase(), session.id);
                }

                return Ok(session.id);
            }
        }

        Err(ApiError::not_found("NOT_FOUND", "Session not found."))
    }

    async fn invalidate_lookup_cache(&self, session_id: i64) {
        self.lookup_cache.write().await.remove(&session_id);
    }

    async fn get_or_load_lookup_snapshot(&self, session_id: i64) -> Result<Arc<LookupCacheEntry>, ApiError> {
        {
            let guard = self.lookup_cache.read().await;
            if let Some(entry) = guard.get(&session_id) {
                if entry.cached_at.elapsed() < LOOKUP_CACHE_TTL {
                    return Ok(Arc::clone(entry));
                }
            }
        }

        let session = self.store.get_session(session_id).await?;
        let participants = self.store.list_participants(session_id).await?;
        let mut remaining_participants = 0u32;
        let mut remaining_tickets = 0u32;
        let mut by_code = HashMap::with_capacity(participants.len());
        for p in participants {
            if is_in_active_pool(&p, session.exclude_maternity_remote) {
                remaining_participants += 1;
                remaining_tickets += p.ticket_count;
            }

            by_code.insert(p.employee_code.trim().to_ascii_lowercase(), p);
        }

        let entry = Arc::new(LookupCacheEntry {
            session: PublicSessionDto::from(session),
            remaining_participants,
            remaining_tickets,
            by_code,
            cached_at: Instant::now(),
        });
        self.lookup_cache.write().await.insert(session_id, Arc::clone(&entry));
        Ok(entry)
    }

    pub async fn get_public_session(&self, session_id: i64) -> Result<PublicSessionDto, ApiError> {
        Ok(self.get_or_load_lookup_snapshot(session_id).await?.session.clone())
    }

    pub async fn list_branches(&self) -> Result<Vec<BranchRecord>, ApiError> {
        Ok(self.store.list_branches().await?)
    }

    pub async fn get_branch(&self, branch_id: i64) -> Result<BranchRecord, ApiError> {
        Ok(self.store.get_branch(branch_id).await?)
    }

    pub async fn create_branch(&self, name: &str) -> Result<BranchRecord, ApiError> {
        Ok(self.store.ensure_branch(name).await?)
    }

    pub async fn list_admin_sessions(&self, branch_id: Option<i64>) -> Result<Vec<DrawSessionRecord>, ApiError> {
        Ok(self.store.list_sessions(branch_id).await?)
    }

    pub async fn list_public_sessions(&self, branch_id: Option<i64>) -> Result<Vec<PublicSessionDto>, ApiError> {
        Ok(self
            .store
            .list_sessions(branch_id)
            .await?
            .into_iter()
            .map(PublicSessionDto::from)
            .collect())
    }

    pub async fn get_session(&self, session_id: i64) -> Result<DrawSessionRecord, ApiError> {
        Ok(self.store.get_session(session_id).await?)
    }

    pub async fn verify_mc_pin(&self, session_id: i64, pin: &str) -> Result<PublicSessionDto, ApiError> {
        let session = self.store.get_session(session_id).await?;
        if session.mc_pin != pin.trim() {
            return Err(ApiError::forbidden("INVALID_MC_PIN", "Invalid MC PIN."));
        }

        Ok(PublicSessionDto::from(session))
    }

    pub async fn create_session(&self, input: SessionFormInput) -> Result<DrawSessionRecord, ApiError> {
        let name = input.name.trim();
        let branch_name = input.branch_name.trim();
        if name.is_empty() || branch_name.is_empty() {
            return Err(ApiError::bad_request("INVALID_INPUT", "Session name and branch are required."));
        }

        let cutoff_date = normalize_optional_date(input.cutoff_date.as_deref())?;
        let years_per_bonus = input.years_per_bonus_ticket.unwrap_or(DEFAULT_YEARS_PER_BONUS).max(1);
        let max_tickets = match input.max_tickets_per_person {
            Some(0) => None,
            Some(v) => Some(v),
            None => Some(DEFAULT_MAX_TICKETS),
        };
        let min_months = input.min_months_eligible.unwrap_or(DEFAULT_MIN_MONTHS_ELIGIBLE);

        let source_payload = if let Some(src_id) = input.source_session_id {
            let src_session = self.store.get_session(src_id).await?;
            let src_participants = self.store.list_participants(src_id).await?;
            if src_participants.is_empty() {
                return Err(ApiError::bad_request(
                    "EMPTY_SOURCE_SESSION",
                    "Source session has no imported employee list.",
                ));
            }

            let excel_name = src_session
                .excel_filename
                .unwrap_or_else(|| format!("cloned-from-session-{src_id}.xlsx"));
            Some((excel_name, src_participants))
        } else {
            None
        };

        let public_id = generate_uuid_v4();
        let pin = generate_mc_pin();
        let created = self
            .store
            .create_session(&NewDrawSession {
                public_id: &public_id,
                name,
                branch_name,
                cutoff_date: &cutoff_date,
                years_per_bonus_ticket: years_per_bonus,
                max_tickets_per_person: max_tickets,
                min_months_eligible: min_months,
                mc_pin: &pin,
            })
            .await?;
        self.public_id_index
            .write()
            .await
            .insert(created.public_id.to_ascii_lowercase(), created.id);

        if let Some((excel_name, src_participants)) = source_payload {
            let mut inserts = Vec::with_capacity(src_participants.len());
            for p in src_participants {
                let years = calculate_seniority_years(p.hire_date.as_deref(), &created.cutoff_date);
                let tickets = p.ticket_count;
                inserts.push(ParticipantInsert {
                    employee_code: p.employee_code,
                    full_name: p.full_name,
                    chinese_name: p.chinese_name,
                    department_name: p.department_name,
                    hire_date: p.hire_date,
                    seniority_years: years,
                    ticket_count: tickets,
                    is_business_trip: p.is_business_trip,
                    is_maternity_leave: p.is_maternity_leave,
                    is_remote: p.is_remote,
                    eligible: true,
                    status: if tickets > 0 { "ELIGIBLE" } else { "EXCLUDED" }.to_string(),
                });
            }

            return Ok(self
                .store
                .replace_session_participants(created.id, None, &excel_name, true, &inserts)
                .await?);
        }

        Ok(created)
    }

    pub async fn update_session(&self, session_id: i64, input: SessionFormInput) -> Result<DrawSessionRecord, ApiError> {
        let name = input.name.trim();
        let branch_name = input.branch_name.trim();
        if name.is_empty() || branch_name.is_empty() {
            return Err(ApiError::bad_request("INVALID_INPUT", "Session name and branch are required."));
        }

        let existing = self.store.get_session(session_id).await?;
        let cutoff_date = match input.cutoff_date.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(raw) => normalize_optional_date(Some(raw))?,
            None => existing.cutoff_date,
        };
        let years_per_bonus = input.years_per_bonus_ticket.unwrap_or(existing.years_per_bonus_ticket).max(1);
        let max_tickets = input.max_tickets_per_person.filter(|&v| v != 0).or(existing.max_tickets_per_person);
        let min_months = input.min_months_eligible.unwrap_or(existing.min_months_eligible);

        let updated = self
            .store
            .update_session(
                session_id,
                &UpdateDrawSession {
                    name,
                    branch_name,
                    cutoff_date: &cutoff_date,
                    years_per_bonus_ticket: years_per_bonus,
                    max_tickets_per_person: max_tickets,
                    min_months_eligible: min_months,
                },
            )
            .await?;
        self.invalidate_lookup_cache(session_id).await;
        Ok(updated)
    }

    pub async fn delete_session(&self, session_id: i64) -> Result<(), ApiError> {
        self.store.delete_session(session_id).await?;
        self.invalidate_lookup_cache(session_id).await;
        self.public_id_index
            .write()
            .await
            .retain(|_, v| *v != session_id);
        Ok(())
    }

    pub async fn rotate_mc_pin(&self, session_id: i64) -> Result<DrawSessionRecord, ApiError> {
        let updated = self.store.rotate_mc_pin(session_id, &generate_mc_pin()).await?;
        self.hub.publish(LiveEvent {
            action: "MC_PIN_ROTATED".to_string(),
            session_id,
            round_no: None,
            remaining_participants: 0,
            remaining_tickets: 0,
            payload: serde_json::json!({ "rotated": true }),
        });
        Ok(updated)
    }

    pub async fn import_excel(
        &self,
        session_id: i64,
        branch_name: Option<&str>,
        filename: &str,
        allow_replace: bool,
        bytes: &[u8],
    ) -> Result<ExcelImportResultDto, ApiError> {
        let session = self.store.get_session(session_id).await?;
        if session.status != "DRAFT" {
            return Err(ApiError::bad_request("SESSION_LOCKED", "Session is locked and Excel cannot be imported."));
        }

        let parsed = parse_employee_excel(bytes)
            .map_err(|e| ApiError::bad_request("INVALID_EXCEL", e))?;
        if parsed.rows.is_empty() {
            return Err(ApiError::bad_request("EMPTY_EXCEL", "Excel file contains no valid employee rows."));
        }

        let mut inserts = Vec::with_capacity(parsed.rows.len());
        let mut missing_hire_date = 0usize;
        for row in parsed.rows {
            if row.hire_date.is_none() {
                missing_hire_date += 1;
            }

            let years = calculate_seniority_years(row.hire_date.as_deref(), &session.cutoff_date);
            let tickets = row.ticket_count;
            let status = if tickets > 0 { "ELIGIBLE" } else { "EXCLUDED" };
            inserts.push(ParticipantInsert {
                employee_code: row.employee_code,
                full_name: row.full_name,
                chinese_name: row.chinese_name,
                department_name: row.department_name,
                hire_date: row.hire_date,
                seniority_years: years,
                ticket_count: tickets,
                is_business_trip: row.is_business_trip,
                is_maternity_leave: row.is_maternity_leave,
                is_remote: row.is_remote,
                eligible: tickets > 0,
                status: status.to_string(),
            });
        }

        let imported_rows = inserts.len();
        let updated = self
            .store
            .replace_session_participants(
                session_id,
                branch_name,
                filename,
                allow_replace,
                &inserts,
            )
            .await?;
        self.invalidate_lookup_cache(session_id).await;
        Ok(ExcelImportResultDto {
            session: updated,
            imported_rows,
            missing_hire_date_count: missing_hire_date,
            warnings: parsed.warnings,
        })
    }

    pub async fn get_participants(&self, session_id: i64) -> Result<ParticipantListDto, ApiError> {
        let session = self.store.get_session(session_id).await?;
        let participants = self.store.list_participants(session_id).await?;
        let mut tier_emp: BTreeMap<u32, usize> = BTreeMap::new();
        let mut tier_tickets: BTreeMap<u32, u64> = BTreeMap::new();
        let mut eligible_participants = 0usize;
        let mut total_tickets = 0u64;
        let mut missing_hire_date = 0usize;

        for p in &participants {
            if p.hire_date.as_deref().unwrap_or("").is_empty() {
                missing_hire_date += 1;
            }

            if p.eligible && p.ticket_count > 0 {
                eligible_participants += 1;
                total_tickets += u64::from(p.ticket_count);
                *tier_emp.entry(p.ticket_count).or_insert(0) += 1;
                *tier_tickets.entry(p.ticket_count).or_insert(0) += u64::from(p.ticket_count);
            }
        }

        let tiers = tier_tickets
            .into_iter()
            .map(|(ticket_count, group_tickets)| {
                let share_percent = if total_tickets > 0 {
                    round_percent((group_tickets as f64) * 100.0 / (total_tickets as f64))
                } else {
                    0.0
                };
                TierSummary {
                    ticket_count,
                    label: build_tier_label(ticket_count, &session),
                    employee_count: *tier_emp.get(&ticket_count).unwrap_or(&0),
                    total_tickets: group_tickets,
                    share_percent,
                }
            })
            .collect();

        Ok(ParticipantListDto {
            total_participants: participants.len(),
            eligible_participants,
            total_tickets,
            missing_hire_date_count: missing_hire_date,
            tiers,
            participants,
        })
    }

    pub async fn update_eligibility(
        &self,
        session_id: i64,
        participant_id: i64,
        eligible: bool,
    ) -> Result<ParticipantRecord, ApiError> {
        let session = self.store.get_session(session_id).await?;
        if session.status != "DRAFT" {
            return Err(ApiError::bad_request("SESSION_LOCKED", "Session is locked and participants cannot be modified."));
        }

        let participants = self.store.list_participants(session_id).await?;
        let target = participants
            .iter()
            .find(|p| p.id == participant_id)
            .ok_or_else(|| ApiError::not_found("PARTICIPANT_NOT_FOUND", "Participant not found."))?;
        let years = target.seniority_years;
        let tickets = target.ticket_count;
        let status = if eligible && tickets > 0 { "ELIGIBLE" } else { "EXCLUDED" };
        let updated = self
            .store
            .set_participant_eligibility(session_id, participant_id, eligible, years, tickets, status)
            .await?;
        self.invalidate_lookup_cache(session_id).await;
        Ok(updated)
    }

    pub async fn lock_session(&self, session_id: i64, actor: &str) -> Result<DrawSessionRecord, ApiError> {
        let session = self.store.get_session(session_id).await?;
        if session.status != "DRAFT" {
            return Err(ApiError::bad_request("SESSION_LOCKED", "Session is already locked."));
        }

        let participants = self.store.list_participants(session_id).await?;
        let total_tickets: u32 = participants
            .iter()
            .filter(|p| p.eligible && p.ticket_count > 0)
            .map(|p| p.ticket_count)
            .sum();
        let eligible_count = participants
            .iter()
            .filter(|p| p.eligible && p.ticket_count > 0)
            .count() as u32;
        if eligible_count == 0 || total_tickets == 0 {
            return Err(ApiError::bad_request(
                "NO_ELIGIBLE_PARTICIPANTS",
                "No eligible participants to lock. Import an Excel file first.",
            ));
        }

        // CSPRNG Fisher-Yates shuffle so each employee receives scattered non-contiguous ticket numbers.
        let shuffled = shuffle_ticket_numbers(total_tickets);
        let mut cursor = 0usize;
        let mut assignments = Vec::with_capacity(participants.len());
        let mut hash_entries = Vec::with_capacity(participants.len());

        for p in &participants {
            let tickets = p.ticket_count;
            let (from, to, ticket_numbers, status) = if p.eligible && tickets > 0 {
                let end = cursor + tickets as usize;
                let mut nums = shuffled[cursor..end].to_vec();
                nums.sort_unstable();
                cursor = end;
                (nums.first().copied(), nums.last().copied(), nums, "ELIGIBLE")
            } else {
                (None, None, Vec::new(), "EXCLUDED")
            };
            assignments.push(LockAssignment {
                participant_id: p.id,
                seniority_years: p.seniority_years,
                ticket_count: tickets,
                ticket_from: from,
                ticket_to: to,
                ticket_numbers: ticket_numbers.clone(),
                status,
            });
            hash_entries.push(PoolHashEntry {
                employee_code: p.employee_code.clone(),
                hire_date: p.hire_date.clone(),
                ticket_count: tickets,
                ticket_from: from,
                ticket_to: to,
                ticket_numbers,
                eligible: p.eligible,
            });
        }

        let pool_hash = compute_pool_hash(&hash_entries);
        let locked = self
            .store
            .lock_session(
                session_id,
                &assignments,
                &pool_hash,
                eligible_count,
                total_tickets,
                actor,
            )
            .await?;
        let active_p = participants
            .iter()
            .filter(|p| is_in_active_pool(p, locked.exclude_maternity_remote))
            .collect::<Vec<_>>();
        let active_t: u32 = active_p.iter().map(|p| p.ticket_count).sum();
        self.hub.publish(LiveEvent {
            action: "SESSION_STATUS_CHANGED".to_string(),
            session_id,
            round_no: None,
            remaining_participants: active_p.len() as u32,
            remaining_tickets: active_t,
            payload: serde_json::json!({
                "status": locked.status,
                "exclude_maternity_remote": locked.exclude_maternity_remote,
            }),
        });
        self.invalidate_lookup_cache(session_id).await;
        Ok(locked)
    }

    pub async fn set_exclude_maternity_remote(
        &self,
        session_id: i64,
        exclude: bool,
    ) -> Result<DrawSessionRecord, ApiError> {
        let session = self.store.get_session(session_id).await?;
        if session.status == "FINISHED" {
            return Err(ApiError::bad_request("SESSION_FINISHED", "Session has already finished."));
        }

        if let Some(latest) = self.store.get_latest_round(session_id).await? {
            if latest.status == "COMMITTED" || latest.status == "SPINNING" {
                return Err(ApiError::conflict(
                    "ROUND_ACTIVE",
                    "Cannot change pool filter while a draw round is active.",
                ));
            }
        }

        let updated = self.store.set_exclude_maternity_remote(session_id, exclude).await?;
        self.invalidate_lookup_cache(session_id).await;
        let active = self.list_active_participants(session_id, updated.exclude_maternity_remote).await?;
        let rem_t: u32 = active.iter().map(|p| p.ticket_count).sum();
        self.hub.publish(LiveEvent {
            action: "SESSION_STATUS_CHANGED".to_string(),
            session_id,
            round_no: None,
            remaining_participants: active.len() as u32,
            remaining_tickets: rem_t,
            payload: serde_json::json!({
                "status": updated.status,
                "exclude_maternity_remote": updated.exclude_maternity_remote,
            }),
        });
        Ok(updated)
    }

    async fn list_active_participants(
        &self,
        session_id: i64,
        exclude_maternity_remote: bool,
    ) -> Result<Vec<ParticipantRecord>, ApiError> {
        let list = self.store.list_eligible_participants(session_id).await?;
        Ok(list
            .into_iter()
            .filter(|p| is_in_active_pool(p, exclude_maternity_remote))
            .collect())
    }

    pub async fn finish_session(&self, session_id: i64) -> Result<DrawSessionRecord, ApiError> {
        let session = self.store.get_session(session_id).await?;
        if session.status == "DRAFT" {
            return Err(ApiError::bad_request("SESSION_NOT_LOCKED", "Session is not locked yet."));
        }

        if let Some(latest) = self.store.get_latest_round(session_id).await? {
            if latest.status == "SPINNING" {
                return Err(ApiError::conflict("ROUND_ACTIVE", "A draw round is currently spinning."));
            }
        }

        let finished = self.store.set_session_status(session_id, "FINISHED").await?;
        self.invalidate_lookup_cache(session_id).await;
        let (rem_p, rem_t) = self.store.remaining_counts(session_id).await?;
        self.hub.publish(LiveEvent {
            action: "SESSION_STATUS_CHANGED".to_string(),
            session_id,
            round_no: None,
            remaining_participants: rem_p,
            remaining_tickets: rem_t,
            payload: serde_json::json!({ "status": finished.status }),
        });
        Ok(finished)
    }

    pub async fn commit_round(&self, session_id: i64, actor: &str) -> Result<RoundDto, ApiError> {
        let session = self.store.get_session(session_id).await?;
        if session.status == "DRAFT" {
            return Err(ApiError::bad_request("SESSION_NOT_LOCKED", "Lock the session before starting a draw."));
        }

        if session.status == "FINISHED" {
            return Err(ApiError::bad_request("SESSION_FINISHED", "Session has already finished."));
        }

        let latest = self.store.get_latest_round(session_id).await?;
        if let Some(ref r) = latest {
            if r.status == "COMMITTED" {
                return Ok(RoundDto::from_record(r.clone(), false));
            }

            if r.status == "SPINNING" {
                return Err(ApiError::conflict("ROUND_ACTIVE", "A draw round is already active."));
            }
        }

        let remaining = self.list_active_participants(session_id, session.exclude_maternity_remote).await?;
        let rem_tickets: u32 = remaining.iter().map(|p| p.ticket_count).sum();
        if remaining.is_empty() || rem_tickets == 0 {
            return Err(ApiError::bad_request("NO_ELIGIBLE_PARTICIPANTS", "No eligible tickets remaining."));
        }

        let next_round_no = latest.as_ref().map(|r| r.round_no + 1).unwrap_or(1);
        let prev_hash = latest
            .as_ref()
            .and_then(|r| r.result_hash.as_deref())
            .or(session.pool_hash.as_deref())
            .unwrap_or("");
        let server_seed = generate_server_seed();
        let server_seed_hash = sha256_hex(&server_seed);

        let round = self
            .store
            .insert_committed_round(&NewCommittedRound {
                session_id,
                round_no: next_round_no,
                remaining_participants_count: remaining.len() as u32,
                remaining_tickets_count: rem_tickets,
                prev_round_hash: prev_hash,
                server_seed_hash: &server_seed_hash,
                server_seed: &server_seed,
                triggered_by: actor,
            })
            .await?;
        let dto = RoundDto::from_record(round, false);
        self.hub.publish(LiveEvent {
            action: "ROUND_COMMITTED".to_string(),
            session_id,
            round_no: Some(dto.round_no),
            remaining_participants: remaining.len() as u32,
            remaining_tickets: rem_tickets,
            payload: serde_json::to_value(&dto).unwrap_or_default(),
        });
        Ok(dto)
    }

    pub async fn start_round(&self, session_id: i64, round_no: u32, actor: &str) -> Result<RoundDto, ApiError> {
        let session = self.store.get_session(session_id).await?;
        if session.status == "DRAFT" {
            return Err(ApiError::bad_request("SESSION_NOT_LOCKED", "Session is not locked."));
        }

        if session.status == "FINISHED" {
            return Err(ApiError::bad_request("SESSION_FINISHED", "Session has already finished."));
        }

        let round = self.store.get_round(session_id, round_no).await?;
        if round.status != "COMMITTED" {
            return Err(ApiError::bad_request("ROUND_NOT_READY", "Round is not in COMMITTED state."));
        }

        let spinning = self.store.set_round_spinning(session_id, round_no, actor).await?;
        let active = self.list_active_participants(session_id, session.exclude_maternity_remote).await?;
        let rem_p = active.len() as u32;
        let rem_t: u32 = active.iter().map(|p| p.ticket_count).sum();
        let dto = RoundDto::from_record(spinning, false);
        self.hub.publish(LiveEvent {
            action: "ROUND_SPINNING".to_string(),
            session_id,
            round_no: Some(dto.round_no),
            remaining_participants: rem_p,
            remaining_tickets: rem_t,
            payload: serde_json::to_value(&dto).unwrap_or_default(),
        });
        Ok(dto)
    }

    pub async fn stop_round(
        &self,
        session_id: i64,
        round_no: u32,
        raw_client_seed: Option<&str>,
        actor: &str,
    ) -> Result<RoundDto, ApiError> {
        let session = self.store.get_session(session_id).await?;
        if session.status == "DRAFT" {
            return Err(ApiError::bad_request("SESSION_NOT_LOCKED", "Session is not locked."));
        }

        if session.status == "FINISHED" {
            return Err(ApiError::bad_request("SESSION_FINISHED", "Session has already finished."));
        }

        let round = self.store.get_round(session_id, round_no).await?;
        if round.status != "SPINNING" && round.status != "COMMITTED" {
            return Err(ApiError::bad_request("ROUND_NOT_SPINNING", "Round is not currently spinning."));
        }

        let remaining = self.list_active_participants(session_id, session.exclude_maternity_remote).await?;
        let total_remaining_tickets: u64 = remaining.iter().map(|p| u64::from(p.ticket_count)).sum();
        if remaining.is_empty() || total_remaining_tickets == 0 {
            return Err(ApiError::bad_request("NO_ELIGIBLE_PARTICIPANTS", "No eligible tickets remaining."));
        }

        let client_seed = match raw_client_seed.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => s.to_string(),
            None => generate_auto_client_seed(),
        };

        let selection = select_winning_ticket(
            &round.server_seed,
            &round.prev_round_hash,
            &client_seed,
            round.round_no,
            total_remaining_tickets,
        )
        .map_err(ApiError::internal)?;

        let weights: Vec<u32> = remaining.iter().map(|p| p.ticket_count).collect();
        let prefix = build_prefix_sums(&weights);
        let winner_idx = find_winner_participant_index(&prefix, selection.winning_ticket_index);
        let winner = &remaining[winner_idx];
        let prev_sum = if winner_idx == 0 { 0 } else { prefix[winner_idx - 1] };
        let offset = (selection.winning_ticket_index - prev_sum) as usize;
        let winning_ticket_no = winner
            .ticket_numbers
            .get(offset)
            .copied()
            .unwrap_or_else(|| winner.ticket_from.unwrap_or(1) + offset as u32);

        let drawn_at = now_14();
        let completed = self
            .store
            .complete_round(&CompleteRoundUpdate {
                session_id,
                round_no,
                remaining_participants_count: remaining.len() as u32,
                remaining_tickets_count: total_remaining_tickets as u32,
                client_seed: &client_seed,
                nonce_counter: selection.nonce_counter,
                result_hash: &selection.result_hash,
                winning_ticket_index: selection.winning_ticket_index,
                winning_ticket_no,
                winner,
                triggered_by: actor,
                drawn_at: &drawn_at,
            })
            .await?;

        let after_p = (remaining.len() as u32).saturating_sub(1);
        let after_t = (total_remaining_tickets as u32).saturating_sub(winner.ticket_count);
        self.invalidate_lookup_cache(session_id).await;
        let dto = RoundDto::from_record(completed, true);
        self.hub.publish(LiveEvent {
            action: "ROUND_WON".to_string(),
            session_id,
            round_no: Some(dto.round_no),
            remaining_participants: after_p,
            remaining_tickets: after_t,
            payload: serde_json::to_value(&dto).unwrap_or_default(),
        });
        Ok(dto)
    }

    pub async fn void_absent_round(
        &self,
        session_id: i64,
        round_no: u32,
        reason: Option<&str>,
    ) -> Result<RoundDto, ApiError> {
        let session = self.store.get_session(session_id).await?;
        if session.status == "FINISHED" {
            return Err(ApiError::bad_request("SESSION_FINISHED", "Session has already finished."));
        }

        let round = self.store.get_round(session_id, round_no).await?;
        if round.status != "WON" {
            return Err(ApiError::bad_request("INVALID_ROUND_STATUS", "Only winning rounds can be voided."));
        }

        if round.winner_is_business_trip {
            return Err(ApiError::bad_request(
                "BUSINESS_TRIP_CANNOT_VOID",
                "Cannot void a business-trip winner for absence.",
            ));
        }

        if let Some(ref code) = round.winner_employee_code {
            if let Some(p) = self.store.find_participant_by_code(session_id, code).await? {
                if p.is_business_trip {
                    return Err(ApiError::bad_request(
                        "BUSINESS_TRIP_CANNOT_VOID",
                        "Cannot void a business-trip winner for absence.",
                    ));
                }
            }
        }

        let void_reason = reason.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Absent");
        let voided = self.store.void_absent_round(session_id, round_no, void_reason).await?;
        self.invalidate_lookup_cache(session_id).await;
        let active = self.list_active_participants(session_id, session.exclude_maternity_remote).await?;
        let rem_p = active.len() as u32;
        let rem_t: u32 = active.iter().map(|p| p.ticket_count).sum();
        let dto = RoundDto::from_record(voided, true);
        self.hub.publish(LiveEvent {
            action: "ROUND_VOIDED".to_string(),
            session_id,
            round_no: Some(dto.round_no),
            remaining_participants: rem_p,
            remaining_tickets: rem_t,
            payload: serde_json::to_value(&dto).unwrap_or_default(),
        });
        Ok(dto)
    }

    pub async fn get_stage_state(&self, session_id: i64) -> Result<StageStateDto, ApiError> {
        let session = self.store.get_session(session_id).await?;
        let remaining = self.list_active_participants(session_id, session.exclude_maternity_remote).await?;
        let rem_tickets: u32 = remaining.iter().map(|p| p.ticket_count).sum();
        let all_rounds = self.store.list_rounds(session_id).await?;

        let mut active_round: Option<RoundDto> = None;
        let mut winners = Vec::new();
        for r in &all_rounds {
            let finalized = r
                .status
                .parse::<RoundStatus>()
                .map(RoundStatus::is_finalized)
                .unwrap_or(false);
            let dto = RoundDto::from_record(r.clone(), finalized);
            if !finalized {
                active_round = Some(dto);
            } else if r.status == "WON" {
                winners.push(dto);
            }
        }

        if active_round.is_none() {
            if let Some(last) = all_rounds.last() {
                let finalized = last
                    .status
                    .parse::<RoundStatus>()
                    .map(RoundStatus::is_finalized)
                    .unwrap_or(false);
                active_round = Some(RoundDto::from_record(last.clone(), finalized));
            }
        }

        let candidate_pool: Vec<CandidatePreview> = remaining
            .into_iter()
            .map(|p| CandidatePreview {
                employee_code: p.employee_code,
                full_name: p.full_name,
                chinese_name: p.chinese_name,
                department_name: p.department_name,
            })
            .collect();

        Ok(StageStateDto {
            session: PublicSessionDto::from(session),
            remaining_participants: candidate_pool.len() as u32,
            remaining_tickets: rem_tickets,
            active_round,
            winners,
            candidate_pool,
        })
    }

    pub async fn verify_session(&self, session_id: i64) -> Result<VerifyResult, ApiError> {
        let session = self.store.get_session(session_id).await?;
        let all_participants = self.store.list_participants(session_id).await?;
        let hash_entries: Vec<PoolHashEntry> = all_participants
            .iter()
            .map(|p| PoolHashEntry {
                employee_code: p.employee_code.clone(),
                hire_date: p.hire_date.clone(),
                ticket_count: p.ticket_count,
                ticket_from: p.ticket_from,
                ticket_to: p.ticket_to,
                ticket_numbers: p.ticket_numbers.clone(),
                eligible: p.eligible,
            })
            .collect();
        let recomputed_pool_hash = compute_pool_hash(&hash_entries);
        let Some(ref stored_pool_hash) = session.pool_hash else {
            return Ok(VerifyResult {
                session_id,
                pool_hash_match: false,
                stored_pool_hash: None,
                recomputed_pool_hash,
                all_rounds_valid: false,
                rounds: Vec::new(),
            });
        };

        let pool_hash_match = stored_pool_hash == &recomputed_pool_hash;
        let mut replay_pool: Vec<&ParticipantRecord> = all_participants
            .iter()
            .filter(|p| p.eligible && p.ticket_count > 0)
            .collect();
        let all_rounds = self.store.list_rounds(session_id).await?;
        let mut expected_prev = stored_pool_hash.as_str();
        let mut all_valid = pool_hash_match;
        let mut verified = Vec::new();

        for r in &all_rounds {
            let finalized = r
                .status
                .parse::<RoundStatus>()
                .map(RoundStatus::is_finalized)
                .unwrap_or(false);
            if !finalized {
                continue;
            }

            let seed_hash_match = sha256_hex(&r.server_seed) == r.server_seed_hash;
            let chain_hash_match = r.prev_round_hash == expected_prev;
            let total_tickets: u64 = replay_pool.iter().map(|p| u64::from(p.ticket_count)).sum();
            let mut result_hash_match = false;
            let mut ticket_index_match = false;
            let mut winner_match = false;
            let mut detail = "OK".to_string();

            if total_tickets > 0 {
                if let Some(ref client_seed) = r.client_seed {
                    if let Ok(replay) = select_winning_ticket(
                        &r.server_seed,
                        &r.prev_round_hash,
                        client_seed,
                        r.round_no,
                        total_tickets,
                    ) {
                        result_hash_match = r.result_hash.as_deref() == Some(replay.result_hash.as_str());
                        ticket_index_match = r.winning_ticket_index == Some(replay.winning_ticket_index);
                        let weights: Vec<u32> = replay_pool.iter().map(|p| p.ticket_count).collect();
                        let prefix = build_prefix_sums(&weights);
                        let idx = find_winner_participant_index(&prefix, replay.winning_ticket_index);
                        let expected_winner = replay_pool.remove(idx);
                        winner_match = r.winner_employee_code.as_deref() == Some(expected_winner.employee_code.as_str());
                    }
                } else {
                    detail = "MISSING_CLIENT_SEED".to_string();
                }
            } else {
                detail = "EMPTY_POOL".to_string();
            }

            let valid = seed_hash_match && chain_hash_match && result_hash_match && ticket_index_match && winner_match;
            if !valid {
                all_valid = false;
                if detail == "OK" {
                    detail = "HASH_OR_WINNER_MISMATCH".to_string();
                }
            }

            verified.push(VerifyRoundResult {
                round_no: r.round_no,
                seed_hash_match,
                chain_hash_match,
                result_hash_match,
                ticket_index_match,
                winner_match,
                valid,
                detail,
            });
            expected_prev = r.result_hash.as_deref().unwrap_or("");
        }

        Ok(VerifyResult {
            session_id,
            pool_hash_match,
            stored_pool_hash: Some(stored_pool_hash.clone()),
            recomputed_pool_hash,
            all_rounds_valid: all_valid,
            rounds: verified,
        })
    }

    pub async fn simulate_session(&self, session_id: i64, requested: Option<usize>) -> Result<SimulationResult, ApiError> {
        let session = self.store.get_session(session_id).await?;
        let iterations = requested
            .filter(|&n| n > 0)
            .unwrap_or(DEFAULT_SIMULATION_ITERATIONS)
            .min(MAX_SIMULATION_ITERATIONS);
        let entries: Vec<(u32, String)> = self
            .store
            .list_participants(session_id)
            .await?
            .into_iter()
            .filter(|p| is_in_active_pool(p, session.exclude_maternity_remote))
            .map(|p| {
                let dept = p
                    .department_name
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| UNKNOWN_DEPARTMENT.to_string());
                (p.ticket_count, dept)
            })
            .collect();
        if entries.is_empty() {
            return Err(ApiError::bad_request("NO_ELIGIBLE_PARTICIPANTS", "No eligible participants available for simulation."));
        }

        Ok(simulate_draws(&entries, iterations))
    }

    pub async fn lookup_employee(&self, session_id: i64, employee_code: &str) -> Result<LookupResultDto, ApiError> {
        let snapshot = self.get_or_load_lookup_snapshot(session_id).await?;
        let key = employee_code.trim().to_ascii_lowercase();
        let participant = snapshot.by_code.get(&key).cloned();
        let probability = match &participant {
            Some(p)
                if is_in_active_pool(p, snapshot.session.exclude_maternity_remote)
                    && snapshot.remaining_tickets > 0 =>
            {
                round_percent(f64::from(p.ticket_count) * 100.0 / f64::from(snapshot.remaining_tickets))
            }
            _ => 0.0,
        };
        Ok(LookupResultDto {
            found: participant.is_some(),
            session: snapshot.session.clone(),
            participant,
            remaining_participants: snapshot.remaining_participants,
            remaining_tickets: snapshot.remaining_tickets,
            win_probability_percent: probability,
        })
    }

    pub async fn export_participants(&self, session_id: i64) -> Result<(String, Vec<u8>), ApiError> {
        let session = self.store.get_session(session_id).await?;
        let rows: Vec<ExportParticipantRow> = self
            .store
            .list_participants(session_id)
            .await?
            .into_iter()
            .map(|p| ExportParticipantRow {
                employee_code: p.employee_code,
                full_name: p.full_name,
                chinese_name: p.chinese_name,
                department_name: p.department_name,
                hire_date: p.hire_date,
                seniority_years: p.seniority_years,
                ticket_count: p.ticket_count,
                ticket_from: p.ticket_from,
                ticket_to: p.ticket_to,
                ticket_numbers: p.ticket_numbers,
                is_business_trip: p.is_business_trip,
                is_maternity_leave: p.is_maternity_leave,
                is_remote: p.is_remote,
                status: p.status,
                won_round_no: p.won_round_no,
                won_ticket_no: p.won_ticket_no,
            })
            .collect();
        let bytes = export_participants_xlsx(
            &session.name,
            &session.branch_name,
            &session.cutoff_date,
            session.pool_hash.as_deref(),
            &rows,
        )
        .map_err(ApiError::internal)?;
        Ok((format!("lucky-draw-tickets-{}.xlsx", session.id), bytes))
    }

    pub async fn export_winners(&self, session_id: i64) -> Result<(String, Vec<u8>), ApiError> {
        let session = self.store.get_session(session_id).await?;
        let rows: Vec<ExportRoundRow> = self
            .store
            .list_rounds(session_id)
            .await?
            .into_iter()
            .map(|r| {
                let finalized = r
                    .status
                    .parse::<RoundStatus>()
                    .map(RoundStatus::is_finalized)
                    .unwrap_or(false);
                ExportRoundRow {
                    round_no: r.round_no,
                    status: r.status,
                    winning_ticket_no: r.winning_ticket_no,
                    winner_employee_code: r.winner_employee_code,
                    winner_full_name: r.winner_full_name,
                    winner_chinese_name: r.winner_chinese_name,
                    winner_department_name: r.winner_department_name,
                    winner_is_business_trip: r.winner_is_business_trip,
                    client_seed: r.client_seed,
                    server_seed_hash: r.server_seed_hash,
                    server_seed: if finalized { Some(r.server_seed) } else { None },
                    result_hash: r.result_hash,
                    drawn_at: r.drawn_at,
                    void_reason: r.void_reason,
                }
            })
            .collect();
        let bytes = export_winners_xlsx(
            &session.name,
            &session.branch_name,
            session.pool_hash.as_deref(),
            &rows,
        )
        .map_err(ApiError::internal)?;
        Ok((format!("lucky-draw-results-{}.xlsx", session.id), bytes))
    }
}

fn is_in_active_pool(p: &ParticipantRecord, exclude_maternity_remote: bool) -> bool {
    p.status == "ELIGIBLE"
        && p.ticket_count > 0
        && (!exclude_maternity_remote || (!p.is_maternity_leave && !p.is_remote))
}

fn normalize_optional_date(raw: Option<&str>) -> Result<String, ApiError> {
    let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(now_14()[..8].to_string());
    };
    let parsed = normalize_to_yyyy_mm_dd(text)
        .map_err(|_| ApiError::bad_request("INVALID_DATE", "Invalid date (expected yyyy-MM-dd or yyyyMMdd)."))?;
    Ok(parsed.unwrap_or_else(|| now_14()[..8].to_string()))
}

fn build_tier_label(ticket_count: u32, _session: &DrawSessionRecord) -> String {
    format!("{ticket_count}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn lookup_cache_serves_and_invalidates_on_filter_toggle() {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let hub = Arc::new(LiveHub::new());
        let service = DrawService::new(Arc::clone(&store), hub);

        let created = service
            .create_session(SessionFormInput {
                name: "Year End".to_string(),
                branch_name: "HQ".to_string(),
                cutoff_date: None,
                years_per_bonus_ticket: None,
                max_tickets_per_person: None,
                min_months_eligible: None,
                source_session_id: None,
            })
            .await
            .unwrap();

        let inserts = vec![
            ParticipantInsert {
                employee_code: "001".to_string(),
                full_name: Some("Alice".to_string()),
                chinese_name: None,
                department_name: Some("IT".to_string()),
                hire_date: None,
                seniority_years: 0,
                ticket_count: 2,
                is_business_trip: false,
                is_maternity_leave: false,
                is_remote: false,
                eligible: true,
                status: "ELIGIBLE".to_string(),
            },
            ParticipantInsert {
                employee_code: "002".to_string(),
                full_name: Some("Bob".to_string()),
                chinese_name: None,
                department_name: Some("HR".to_string()),
                hire_date: None,
                seniority_years: 0,
                ticket_count: 2,
                is_business_trip: false,
                is_maternity_leave: true,
                is_remote: false,
                eligible: true,
                status: "ELIGIBLE".to_string(),
            },
        ];
        store
            .replace_session_participants(created.id, None, "test.xlsx", true, &inserts)
            .await
            .unwrap();

        let pub_s = service.get_public_session(created.id).await.unwrap();
        assert_eq!(pub_s.name, "Year End");
        assert_eq!(pub_s.public_id, created.public_id);
        assert_eq!(
            service.resolve_session_id(&created.public_id).await.unwrap(),
            created.id
        );
        assert_eq!(
            service.resolve_session_id(&created.id.to_string()).await.unwrap(),
            created.id
        );
        assert!(!pub_s.exclude_maternity_remote);

        let r1 = service.lookup_employee(created.id, "001").await.unwrap();
        assert!(r1.found);
        assert_eq!(r1.remaining_participants, 2);
        assert_eq!(r1.remaining_tickets, 4);
        assert_eq!(r1.win_probability_percent, 50.0);

        service.set_exclude_maternity_remote(created.id, true).await.unwrap();
        let r2 = service.lookup_employee(created.id, "001").await.unwrap();
        assert_eq!(r2.remaining_participants, 1);
        assert_eq!(r2.remaining_tickets, 2);
        assert_eq!(r2.win_probability_percent, 100.0);
        let r3 = service.lookup_employee(created.id, "002").await.unwrap();
        assert!(r3.found);
        assert_eq!(r3.win_probability_percent, 0.0);
    }

    #[tokio::test]
    async fn rotate_mc_pin_invalidates_old_pin_and_publishes_event() {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let hub = Arc::new(LiveHub::new());
        let service = DrawService::new(Arc::clone(&store), Arc::clone(&hub));

        let created = service
            .create_session(SessionFormInput {
                name: "Year End".to_string(),
                branch_name: "HQ".to_string(),
                cutoff_date: None,
                years_per_bonus_ticket: None,
                max_tickets_per_person: None,
                min_months_eligible: None,
                source_session_id: None,
            })
            .await
            .unwrap();
        let old_pin = created.mc_pin.clone();
        assert!(service.verify_mc_pin(created.id, &old_pin).await.is_ok());

        let mut rx = hub.subscribe(created.id);
        let updated = service.rotate_mc_pin(created.id).await.unwrap();
        let ev = rx.try_recv().expect("expected MC_PIN_ROTATED event");
        assert_eq!(ev.action, "MC_PIN_ROTATED");
        assert_eq!(ev.session_id, created.id);

        assert!(service.verify_mc_pin(created.id, &updated.mc_pin).await.is_ok());
        if updated.mc_pin != old_pin {
            let err = service.verify_mc_pin(created.id, &old_pin).await.unwrap_err();
            assert_eq!(err.code, "INVALID_MC_PIN");
        }
    }

    #[tokio::test]
    async fn business_trip_winner_sets_flag_and_blocks_void() {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let hub = Arc::new(LiveHub::new());
        let service = DrawService::new(Arc::clone(&store), Arc::clone(&hub));

        let session = service
            .create_session(SessionFormInput {
                name: "Year End".to_string(),
                branch_name: "HQ".to_string(),
                cutoff_date: None,
                years_per_bonus_ticket: None,
                max_tickets_per_person: None,
                min_months_eligible: None,
                source_session_id: None,
            })
            .await
            .unwrap();

        let inserts = vec![ParticipantInsert {
            employee_code: "06022043".to_string(),
            full_name: Some("Business Trip Employee".to_string()),
            chinese_name: None,
            department_name: Some("IT".to_string()),
            hire_date: None,
            seniority_years: 0,
            ticket_count: 2,
            is_business_trip: true,
            is_maternity_leave: false,
            is_remote: false,
            eligible: true,
            status: "ELIGIBLE".to_string(),
        }];
        store
            .replace_session_participants(session.id, None, "test.xlsx", true, &inserts)
            .await
            .unwrap();

        service.lock_session(session.id, "admin").await.unwrap();
        let committed = service.commit_round(session.id, "mc").await.unwrap();
        service.start_round(session.id, committed.round_no, "mc").await.unwrap();

        let mut rx = hub.subscribe(session.id);
        let won = service.stop_round(session.id, committed.round_no, Some("seed-1"), "mc").await.unwrap();
        assert!(won.winner_is_business_trip);
        assert_eq!(won.winner_employee_code.as_deref(), Some("06022043"));

        let ev = rx.try_recv().expect("expected ROUND_WON event");
        assert_eq!(ev.action, "ROUND_WON");
        assert_eq!(ev.payload["winner_is_business_trip"], serde_json::json!(true));

        let stage = service.get_stage_state(session.id).await.unwrap();
        assert_eq!(
            stage.active_round.as_ref().map(|r| r.winner_is_business_trip),
            Some(true)
        );

        let err = service
            .void_absent_round(session.id, committed.round_no, Some("Absent"))
            .await
            .unwrap_err();
        assert_eq!(err.code, "BUSINESS_TRIP_CANNOT_VOID");
    }
}
