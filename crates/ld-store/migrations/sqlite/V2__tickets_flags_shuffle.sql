ALTER TABLE draw_sessions ADD COLUMN exclude_maternity_remote INTEGER NOT NULL DEFAULT 0;
ALTER TABLE participants ADD COLUMN ticket_numbers TEXT;
ALTER TABLE participants ADD COLUMN is_business_trip INTEGER NOT NULL DEFAULT 0;
ALTER TABLE participants ADD COLUMN is_maternity_leave INTEGER NOT NULL DEFAULT 0;
ALTER TABLE participants ADD COLUMN is_remote INTEGER NOT NULL DEFAULT 0;
ALTER TABLE rounds ADD COLUMN winner_is_business_trip INTEGER NOT NULL DEFAULT 0;
