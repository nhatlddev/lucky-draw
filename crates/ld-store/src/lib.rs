//! `ld-store`: bundled SQLite, PostgreSQL, and Microsoft SQL Server (MSSQL) persistence.
//!
//! Uses SQLite (WAL mode + FK) by default for zero-dependency single-binary runs,
//! and supports switching to PostgreSQL (`postgres` + `r2d2_postgres` + rustls)
//! or MSSQL (`tiberius` pure-Rust TDS + rustls TLS).

#![forbid(unsafe_code)]

pub mod error;
pub mod migrations;
pub mod model;
mod mssql;
mod postgres;
mod sqlite;
mod store;

pub use error::{StoreError, StoreResult};
pub use model::*;
pub use mssql::test_mssql_connection;
pub use postgres::test_postgres_connection;
pub use store::Store;

/// Current UTC timestamp formatted as `yyyyMMddHHmmss` (14 chars).
pub fn now_14() -> String {
    chrono::Utc::now().format("%Y%m%d%H%M%S").to_string()
}

/// Current UTC timestamp formatted as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn now_utc() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}
