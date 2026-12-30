ALTER TABLE users ADD COLUMN branch_id INTEGER REFERENCES branches(id);
CREATE INDEX IF NOT EXISTS idx_users_branch ON users(branch_id);
