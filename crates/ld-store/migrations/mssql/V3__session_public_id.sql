IF COL_LENGTH('dbo.ld_draw_sessions', 'public_id') IS NULL
    ALTER TABLE dbo.ld_draw_sessions ADD public_id NVARCHAR(36) NULL;

IF NOT EXISTS (SELECT 1 FROM sys.indexes WHERE name = 'idx_ld_draw_sessions_public_id' AND object_id = OBJECT_ID('dbo.ld_draw_sessions'))
    CREATE UNIQUE INDEX idx_ld_draw_sessions_public_id ON dbo.ld_draw_sessions(public_id) WHERE public_id IS NOT NULL;
