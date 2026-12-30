export type SessionStatus = 'DRAFT' | 'LOCKED' | 'RUNNING' | 'FINISHED';
export type ParticipantStatus = 'ELIGIBLE' | 'EXCLUDED' | 'WON' | 'ABSENT';
export type RoundStatus = 'COMMITTED' | 'SPINNING' | 'WON' | 'VOIDED_ABSENT';

export type DatabaseBackend = 'sqlite' | 'postgres' | 'mssql';
export type DatabaseSource = 'env' | 'config' | 'default';
export type UserRole = 'admin' | 'branch_admin';

export interface DatabaseInfo {
  backend: DatabaseBackend;
  source: DatabaseSource;
  locked: boolean;
  describe: string;
}

export interface DatabaseChoiceInput {
  backend: DatabaseBackend;
  path?: string;
  host?: string;
  port?: number;
  database?: string;
  username?: string;
  password?: string;
  sslmode?: 'prefer' | 'require' | 'disable';
  encrypt?: 'required' | 'not_supported' | 'off';
  trust_cert?: boolean;
}

export interface SetupDatabaseResponse {
  status: string;
  backend: DatabaseBackend;
  describe: string;
  needs_setup: boolean;
}

export interface AuthStatus {
  has_users: boolean;
  authenticated: boolean;
  username: string | null;
  role: string | null;
  branch_id?: number | null;
  branch_name?: string | null;
  database?: DatabaseInfo;
}

export interface AdminUser {
  id: number;
  username: string;
  role: UserRole;
  branch_id: number | null;
  branch_name: string | null;
  created_at: string;
}

export interface Branch {
  id: number;
  name: string;
  created_at: string;
}

export interface PublicSession {
  id: number;
  public_id: string;
  name: string;
  branch_id: number;
  branch_name: string;
  cutoff_date: string; // yyyyMMdd
  years_per_bonus_ticket: number;
  max_tickets_per_person: number | null;
  min_months_eligible: number;
  status: SessionStatus;
  excel_filename: string | null;
  imported_at: string | null;
  pool_hash: string | null;
  total_participants: number;
  total_tickets: number;
  exclude_maternity_remote: boolean;
  locked_at: string | null;
}

export interface AdminSession extends PublicSession {
  mc_pin: string;
  locked_by: string | null;
  created_at: string;
  updated_at: string;
}

export interface SessionFormInput {
  name: string;
  branch_name: string;
  cutoff_date?: string;
  years_per_bonus_ticket?: number;
  max_tickets_per_person?: number | null;
  min_months_eligible?: number;
  source_session_id?: number | null;
}

export interface Participant {
  id: number;
  session_id: number;
  employee_code: string;
  full_name: string | null;
  chinese_name: string | null;
  department_name: string | null;
  hire_date: string | null; // yyyyMMdd
  seniority_years: number;
  ticket_count: number;
  ticket_from: number | null;
  ticket_to: number | null;
  ticket_numbers: number[];
  is_business_trip: boolean;
  is_maternity_leave: boolean;
  is_remote: boolean;
  eligible: boolean;
  status: ParticipantStatus;
  won_round_no: number | null;
  won_ticket_no: number | null;
  won_at: string | null;
}

export interface TierSummary {
  ticket_count: number;
  label: string;
  employee_count: number;
  total_tickets: number;
  share_percent: number;
}

export interface ParticipantListResponse {
  total_participants: number;
  eligible_participants: number;
  total_tickets: number;
  missing_hire_date_count: number;
  tiers: TierSummary[];
  participants: Participant[];
}

export interface ExcelImportResult {
  session: AdminSession;
  imported_rows: number;
  missing_hire_date_count: number;
  warnings: string[];
}

export interface RoundDto {
  id: number;
  session_id: number;
  round_no: number;
  status: RoundStatus;
  remaining_participants_count: number;
  remaining_tickets_count: number;
  prev_round_hash: string;
  server_seed_hash: string;
  server_seed: string | null;
  client_seed: string | null;
  nonce_counter: number;
  result_hash: string | null;
  winning_ticket_index: number | null;
  winning_ticket_no: number | null;
  winner_participant_id: number | null;
  winner_employee_code: string | null;
  winner_full_name: string | null;
  winner_chinese_name: string | null;
  winner_department_name: string | null;
  winner_is_business_trip: boolean;
  triggered_by: string | null;
  drawn_at: string | null;
  void_reason: string | null;
}

export interface CandidatePreview {
  employee_code: string;
  full_name: string | null;
  chinese_name: string | null;
  department_name: string | null;
}

export interface StageState {
  session: PublicSession;
  remaining_participants: number;
  remaining_tickets: number;
  active_round: RoundDto | null;
  winners: RoundDto[];
  candidate_pool: CandidatePreview[];
}

export interface VerifyRoundResult {
  round_no: number;
  seed_hash_match: boolean;
  chain_hash_match: boolean;
  result_hash_match: boolean;
  ticket_index_match: boolean;
  winner_match: boolean;
  valid: boolean;
  detail: string;
}

export interface VerifyResult {
  session_id: number;
  pool_hash_match: boolean;
  stored_pool_hash: string | null;
  recomputed_pool_hash: string;
  all_rounds_valid: boolean;
  rounds: VerifyRoundResult[];
}

export interface SimulationGroupResult {
  key: string;
  employee_count: number;
  ticket_count: number;
  simulated_wins: number;
  expected_percent: number;
  actual_percent: number;
  diff_percent: number;
}

export interface SimulationResult {
  iterations: number;
  total_participants: number;
  total_tickets: number;
  chi_square_statistic: number;
  degrees_of_freedom: number;
  tier_results: SimulationGroupResult[];
  department_results: SimulationGroupResult[];
}

export interface LookupResult {
  found: boolean;
  session: PublicSession;
  participant: Participant | null;
  remaining_participants: number;
  remaining_tickets: number;
  win_probability_percent: number;
}

export interface LiveEvent {
  action:
    | 'SESSION_STATUS_CHANGED'
    | 'ROUND_COMMITTED'
    | 'ROUND_SPINNING'
    | 'ROUND_WON'
    | 'ROUND_VOIDED'
    | 'MC_PIN_ROTATED';
  session_id: number;
  round_no: number | null;
  remaining_participants: number;
  remaining_tickets: number;
  payload: unknown;
}
