ALTER TABLE ld_draw_sessions ADD COLUMN IF NOT EXISTS public_id VARCHAR(36);
CREATE UNIQUE INDEX IF NOT EXISTS idx_ld_draw_sessions_public_id ON ld_draw_sessions(public_id);
