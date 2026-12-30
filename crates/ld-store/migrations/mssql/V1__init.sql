IF OBJECT_ID('dbo.ld_users', 'U') IS NULL
CREATE TABLE dbo.ld_users (
    id BIGINT IDENTITY(1,1) PRIMARY KEY,
    username NVARCHAR(100) NOT NULL UNIQUE,
    password_hash NVARCHAR(255) NOT NULL,
    role NVARCHAR(32) NOT NULL DEFAULT 'admin',
    created_at NVARCHAR(32) NOT NULL
);

IF OBJECT_ID('dbo.ld_auth_sessions', 'U') IS NULL
CREATE TABLE dbo.ld_auth_sessions (
    token_hash NVARCHAR(64) PRIMARY KEY,
    user_id BIGINT NOT NULL FOREIGN KEY REFERENCES dbo.ld_users(id) ON DELETE CASCADE,
    expires_at NVARCHAR(32) NOT NULL,
    created_at NVARCHAR(32) NOT NULL
);

IF OBJECT_ID('dbo.ld_branches', 'U') IS NULL
CREATE TABLE dbo.ld_branches (
    id BIGINT IDENTITY(1,1) PRIMARY KEY,
    name NVARCHAR(200) NOT NULL UNIQUE,
    created_at NVARCHAR(14) NOT NULL
);

IF OBJECT_ID('dbo.ld_draw_sessions', 'U') IS NULL
CREATE TABLE dbo.ld_draw_sessions (
    id BIGINT IDENTITY(1,1) PRIMARY KEY,
    name NVARCHAR(255) NOT NULL,
    branch_id BIGINT NOT NULL FOREIGN KEY REFERENCES dbo.ld_branches(id),
    cutoff_date NVARCHAR(8) NOT NULL,
    years_per_bonus_ticket INT NOT NULL DEFAULT 5,
    max_tickets_per_person INT NULL,
    min_months_eligible INT NOT NULL DEFAULT 0,
    status NVARCHAR(24) NOT NULL DEFAULT 'DRAFT',
    mc_pin NVARCHAR(16) NOT NULL,
    excel_filename NVARCHAR(255) NULL,
    imported_at NVARCHAR(14) NULL,
    pool_hash NVARCHAR(64) NULL,
    total_participants INT NOT NULL DEFAULT 0,
    total_tickets INT NOT NULL DEFAULT 0,
    locked_at NVARCHAR(14) NULL,
    locked_by NVARCHAR(100) NULL,
    created_at NVARCHAR(14) NOT NULL,
    updated_at NVARCHAR(14) NOT NULL
);

IF NOT EXISTS (SELECT 1 FROM sys.indexes WHERE name = 'idx_ld_draw_sessions_branch_created' AND object_id = OBJECT_ID('dbo.ld_draw_sessions'))
CREATE INDEX idx_ld_draw_sessions_branch_created ON dbo.ld_draw_sessions (branch_id, created_at DESC);

IF OBJECT_ID('dbo.ld_participants', 'U') IS NULL
CREATE TABLE dbo.ld_participants (
    id BIGINT IDENTITY(1,1) PRIMARY KEY,
    session_id BIGINT NOT NULL FOREIGN KEY REFERENCES dbo.ld_draw_sessions(id) ON DELETE CASCADE,
    employee_code NVARCHAR(64) NOT NULL,
    full_name NVARCHAR(255) NULL,
    chinese_name NVARCHAR(255) NULL,
    department_name NVARCHAR(255) NULL,
    hire_date NVARCHAR(8) NULL,
    seniority_years INT NOT NULL DEFAULT 0,
    ticket_count INT NOT NULL DEFAULT 0,
    ticket_from INT NULL,
    ticket_to INT NULL,
    eligible BIT NOT NULL DEFAULT 1,
    status NVARCHAR(24) NOT NULL DEFAULT 'ELIGIBLE',
    won_round_no INT NULL,
    won_ticket_no INT NULL,
    won_at NVARCHAR(14) NULL,
    CONSTRAINT uk_ld_participants_session_code UNIQUE (session_id, employee_code)
);

IF NOT EXISTS (SELECT 1 FROM sys.indexes WHERE name = 'idx_ld_participants_session_status_code' AND object_id = OBJECT_ID('dbo.ld_participants'))
CREATE INDEX idx_ld_participants_session_status_code ON dbo.ld_participants (session_id, status, employee_code);

IF OBJECT_ID('dbo.ld_rounds', 'U') IS NULL
CREATE TABLE dbo.ld_rounds (
    id BIGINT IDENTITY(1,1) PRIMARY KEY,
    session_id BIGINT NOT NULL FOREIGN KEY REFERENCES dbo.ld_draw_sessions(id) ON DELETE CASCADE,
    round_no INT NOT NULL,
    status NVARCHAR(24) NOT NULL,
    remaining_participants_count INT NOT NULL DEFAULT 0,
    remaining_tickets_count INT NOT NULL DEFAULT 0,
    prev_round_hash NVARCHAR(64) NOT NULL,
    server_seed_hash NVARCHAR(64) NOT NULL,
    server_seed NVARCHAR(128) NOT NULL,
    client_seed NVARCHAR(255) NULL,
    nonce_counter INT NOT NULL DEFAULT 0,
    result_hash NVARCHAR(64) NULL,
    winning_ticket_index BIGINT NULL,
    winning_ticket_no INT NULL,
    winner_participant_id BIGINT NULL FOREIGN KEY REFERENCES dbo.ld_participants(id),
    winner_employee_code NVARCHAR(64) NULL,
    winner_full_name NVARCHAR(255) NULL,
    winner_chinese_name NVARCHAR(255) NULL,
    winner_department_name NVARCHAR(255) NULL,
    triggered_by NVARCHAR(100) NULL,
    drawn_at NVARCHAR(14) NULL,
    void_reason NVARCHAR(500) NULL,
    created_at NVARCHAR(14) NOT NULL,
    CONSTRAINT uk_ld_rounds_session_round UNIQUE (session_id, round_no)
);

IF NOT EXISTS (SELECT 1 FROM sys.indexes WHERE name = 'idx_ld_rounds_session_round' AND object_id = OBJECT_ID('dbo.ld_rounds'))
CREATE INDEX idx_ld_rounds_session_round ON dbo.ld_rounds (session_id, round_no DESC);
