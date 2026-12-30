IF COL_LENGTH('dbo.ld_draw_sessions', 'exclude_maternity_remote') IS NULL
    ALTER TABLE dbo.ld_draw_sessions ADD exclude_maternity_remote BIT NOT NULL DEFAULT 0;

IF COL_LENGTH('dbo.ld_participants', 'ticket_numbers') IS NULL
    ALTER TABLE dbo.ld_participants ADD ticket_numbers NVARCHAR(MAX) NULL;

IF COL_LENGTH('dbo.ld_participants', 'is_business_trip') IS NULL
    ALTER TABLE dbo.ld_participants ADD is_business_trip BIT NOT NULL DEFAULT 0;

IF COL_LENGTH('dbo.ld_participants', 'is_maternity_leave') IS NULL
    ALTER TABLE dbo.ld_participants ADD is_maternity_leave BIT NOT NULL DEFAULT 0;

IF COL_LENGTH('dbo.ld_participants', 'is_remote') IS NULL
    ALTER TABLE dbo.ld_participants ADD is_remote BIT NOT NULL DEFAULT 0;

IF COL_LENGTH('dbo.ld_rounds', 'winner_is_business_trip') IS NULL
    ALTER TABLE dbo.ld_rounds ADD winner_is_business_trip BIT NOT NULL DEFAULT 0;
