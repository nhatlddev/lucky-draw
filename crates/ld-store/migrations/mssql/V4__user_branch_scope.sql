IF COL_LENGTH('dbo.ld_users', 'branch_id') IS NULL
    ALTER TABLE dbo.ld_users ADD branch_id BIGINT NULL REFERENCES dbo.ld_branches(id);

IF NOT EXISTS (SELECT 1 FROM sys.indexes WHERE name = 'idx_ld_users_branch' AND object_id = OBJECT_ID('dbo.ld_users'))
    CREATE INDEX idx_ld_users_branch ON dbo.ld_users(branch_id);
