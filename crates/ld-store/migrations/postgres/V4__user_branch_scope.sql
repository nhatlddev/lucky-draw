ALTER TABLE ld_users ADD COLUMN IF NOT EXISTS branch_id BIGINT REFERENCES ld_branches(id);
CREATE INDEX IF NOT EXISTS idx_ld_users_branch ON ld_users(branch_id);
