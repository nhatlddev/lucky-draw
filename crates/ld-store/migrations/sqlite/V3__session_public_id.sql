ALTER TABLE draw_sessions ADD COLUMN public_id TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS idx_draw_sessions_public_id ON draw_sessions(public_id);
