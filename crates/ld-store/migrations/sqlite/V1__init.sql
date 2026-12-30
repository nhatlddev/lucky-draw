CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT UNIQUE NOT NULL,
    password_hash TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'admin',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS auth_sessions (
    token_hash TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS branches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT UNIQUE NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS draw_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    branch_id INTEGER NOT NULL REFERENCES branches(id),
    cutoff_date TEXT NOT NULL,
    years_per_bonus_ticket INTEGER NOT NULL DEFAULT 5,
    max_tickets_per_person INTEGER,
    min_months_eligible INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'DRAFT',
    mc_pin TEXT NOT NULL,
    excel_filename TEXT,
    imported_at TEXT,
    pool_hash TEXT,
    total_participants INTEGER NOT NULL DEFAULT 0,
    total_tickets INTEGER NOT NULL DEFAULT 0,
    locked_at TEXT,
    locked_by TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_draw_sessions_branch_created
    ON draw_sessions (branch_id, created_at DESC);

CREATE TABLE IF NOT EXISTS participants (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES draw_sessions(id) ON DELETE CASCADE,
    employee_code TEXT NOT NULL,
    full_name TEXT,
    chinese_name TEXT,
    department_name TEXT,
    hire_date TEXT,
    seniority_years INTEGER NOT NULL DEFAULT 0,
    ticket_count INTEGER NOT NULL DEFAULT 0,
    ticket_from INTEGER,
    ticket_to INTEGER,
    eligible INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL DEFAULT 'ELIGIBLE',
    won_round_no INTEGER,
    won_ticket_no INTEGER,
    won_at TEXT,
    UNIQUE(session_id, employee_code)
);

CREATE INDEX IF NOT EXISTS idx_participants_session_status_code
    ON participants (session_id, status, employee_code);

CREATE TABLE IF NOT EXISTS rounds (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES draw_sessions(id) ON DELETE CASCADE,
    round_no INTEGER NOT NULL,
    status TEXT NOT NULL,
    remaining_participants_count INTEGER NOT NULL DEFAULT 0,
    remaining_tickets_count INTEGER NOT NULL DEFAULT 0,
    prev_round_hash TEXT NOT NULL,
    server_seed_hash TEXT NOT NULL,
    server_seed TEXT NOT NULL,
    client_seed TEXT,
    nonce_counter INTEGER NOT NULL DEFAULT 0,
    result_hash TEXT,
    winning_ticket_index INTEGER,
    winning_ticket_no INTEGER,
    winner_participant_id INTEGER REFERENCES participants(id),
    winner_employee_code TEXT,
    winner_full_name TEXT,
    winner_chinese_name TEXT,
    winner_department_name TEXT,
    triggered_by TEXT,
    drawn_at TEXT,
    void_reason TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(session_id, round_no)
);

CREATE INDEX IF NOT EXISTS idx_rounds_session_round
    ON rounds (session_id, round_no DESC);
