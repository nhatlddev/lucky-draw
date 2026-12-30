CREATE TABLE IF NOT EXISTS ld_users (
    id BIGSERIAL PRIMARY KEY,
    username VARCHAR(100) NOT NULL UNIQUE,
    password_hash VARCHAR(255) NOT NULL,
    role VARCHAR(32) NOT NULL DEFAULT 'admin',
    created_at VARCHAR(32) NOT NULL
);

CREATE TABLE IF NOT EXISTS ld_auth_sessions (
    token_hash VARCHAR(64) PRIMARY KEY,
    user_id BIGINT NOT NULL REFERENCES ld_users(id) ON DELETE CASCADE,
    expires_at VARCHAR(32) NOT NULL,
    created_at VARCHAR(32) NOT NULL
);

CREATE TABLE IF NOT EXISTS ld_branches (
    id BIGSERIAL PRIMARY KEY,
    name VARCHAR(200) NOT NULL UNIQUE,
    created_at VARCHAR(14) NOT NULL
);

CREATE TABLE IF NOT EXISTS ld_draw_sessions (
    id BIGSERIAL PRIMARY KEY,
    name VARCHAR(255) NOT NULL,
    branch_id BIGINT NOT NULL REFERENCES ld_branches(id),
    cutoff_date VARCHAR(8) NOT NULL,
    years_per_bonus_ticket INTEGER NOT NULL DEFAULT 5,
    max_tickets_per_person INTEGER,
    min_months_eligible INTEGER NOT NULL DEFAULT 0,
    status VARCHAR(24) NOT NULL DEFAULT 'DRAFT',
    mc_pin VARCHAR(16) NOT NULL,
    excel_filename VARCHAR(255),
    imported_at VARCHAR(14),
    pool_hash VARCHAR(64),
    total_participants INTEGER NOT NULL DEFAULT 0,
    total_tickets INTEGER NOT NULL DEFAULT 0,
    locked_at VARCHAR(14),
    locked_by VARCHAR(100),
    created_at VARCHAR(14) NOT NULL,
    updated_at VARCHAR(14) NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_ld_draw_sessions_branch_created
    ON ld_draw_sessions (branch_id, created_at DESC);

CREATE TABLE IF NOT EXISTS ld_participants (
    id BIGSERIAL PRIMARY KEY,
    session_id BIGINT NOT NULL REFERENCES ld_draw_sessions(id) ON DELETE CASCADE,
    employee_code VARCHAR(64) NOT NULL,
    full_name VARCHAR(255),
    chinese_name VARCHAR(255),
    department_name VARCHAR(255),
    hire_date VARCHAR(8),
    seniority_years INTEGER NOT NULL DEFAULT 0,
    ticket_count INTEGER NOT NULL DEFAULT 0,
    ticket_from INTEGER,
    ticket_to INTEGER,
    eligible BOOLEAN NOT NULL DEFAULT TRUE,
    status VARCHAR(24) NOT NULL DEFAULT 'ELIGIBLE',
    won_round_no INTEGER,
    won_ticket_no INTEGER,
    won_at VARCHAR(14),
    CONSTRAINT uk_ld_participants_session_code UNIQUE (session_id, employee_code)
);

CREATE INDEX IF NOT EXISTS idx_ld_participants_session_status_code
    ON ld_participants (session_id, status, employee_code);

CREATE TABLE IF NOT EXISTS ld_rounds (
    id BIGSERIAL PRIMARY KEY,
    session_id BIGINT NOT NULL REFERENCES ld_draw_sessions(id) ON DELETE CASCADE,
    round_no INTEGER NOT NULL,
    status VARCHAR(24) NOT NULL,
    remaining_participants_count INTEGER NOT NULL DEFAULT 0,
    remaining_tickets_count INTEGER NOT NULL DEFAULT 0,
    prev_round_hash VARCHAR(64) NOT NULL,
    server_seed_hash VARCHAR(64) NOT NULL,
    server_seed VARCHAR(128) NOT NULL,
    client_seed VARCHAR(255),
    nonce_counter INTEGER NOT NULL DEFAULT 0,
    result_hash VARCHAR(64),
    winning_ticket_index BIGINT,
    winning_ticket_no INTEGER,
    winner_participant_id BIGINT REFERENCES ld_participants(id),
    winner_employee_code VARCHAR(64),
    winner_full_name VARCHAR(255),
    winner_chinese_name VARCHAR(255),
    winner_department_name VARCHAR(255),
    triggered_by VARCHAR(100),
    drawn_at VARCHAR(14),
    void_reason VARCHAR(500),
    created_at VARCHAR(14) NOT NULL,
    CONSTRAINT uk_ld_rounds_session_round UNIQUE (session_id, round_no)
);

CREATE INDEX IF NOT EXISTS idx_ld_rounds_session_round
    ON ld_rounds (session_id, round_no DESC);
