//! Shared domain defaults and limits.

pub const DEFAULT_YEARS_PER_BONUS: u32 = 5;
pub const DEFAULT_MAX_TICKETS: u32 = 4;
pub const DEFAULT_MIN_MONTHS_ELIGIBLE: u32 = 0;

pub const DEFAULT_SIMULATION_ITERATIONS: usize = 10_000;
pub const MAX_SIMULATION_ITERATIONS: usize = 100_000;

pub const UNKNOWN_DEPARTMENT: &str = "Khác";
pub const SERVER_SEED_BYTES: usize = 32;
pub const MC_PIN_DIGITS: u32 = 6;
pub const MAX_EXCEL_HEADER_SCAN_ROWS: usize = 15;
pub const MAX_EXCEL_UPLOAD_BYTES: usize = 20 * 1024 * 1024;

pub const ROLE_SUPER_ADMIN: &str = "admin";
pub const ROLE_BRANCH_ADMIN: &str = "branch_admin";
