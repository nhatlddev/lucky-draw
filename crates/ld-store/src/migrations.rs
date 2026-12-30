//! Schema migrations via [refinery](https://github.com/rust-db/refinery)
//! (Flyway-style): versioned SQL files under
//! `crates/ld-store/migrations/{sqlite,postgres,mssql}/V<n>__<name>.sql`,
//! embedded into the binary, applied on open, and recorded with
//! checksums in `refinery_schema_history`. Editing an applied
//! migration fails checksum verification on the next open — always
//! append a new `V<n+1>__….sql` to **all** backend folders instead.

use std::collections::HashMap;

use postgres::Client as PgClient;
use refinery::{Runner, Target};
use rusqlite::Connection;
use tiberius::Client;
use tokio::net::TcpStream;
use tokio_util::compat::Compat;

use crate::error::{StoreError, StoreResult};
use crate::now_utc;

type MssqlClient = Client<Compat<TcpStream>>;

const PG_MIGRATION_LOCK_ID: i64 = 737373;

mod sqlite_migrations {
    use refinery::embed_migrations;
    embed_migrations!("migrations/sqlite");
}

mod postgres_migrations {
    use refinery::embed_migrations;
    embed_migrations!("migrations/postgres");
}

mod mssql_migrations {
    use refinery::embed_migrations;
    embed_migrations!("migrations/mssql");
}

/// Highest embedded migration version across backends (all must share numbering).
pub fn latest_version() -> i64 {
    let sqlite = sqlite_migrations::migrations::runner()
        .get_migrations()
        .iter()
        .map(|m| m.version() as i64)
        .max()
        .unwrap_or(0);
    let postgres = postgres_migrations::migrations::runner()
        .get_migrations()
        .iter()
        .map(|m| m.version() as i64)
        .max()
        .unwrap_or(0);
    let mssql = mssql_migrations::migrations::runner()
        .get_migrations()
        .iter()
        .map(|m| m.version() as i64)
        .max()
        .unwrap_or(0);
    debug_assert_eq!(sqlite, postgres, "backend migration numbering diverged");
    debug_assert_eq!(sqlite, mssql, "backend migration numbering diverged");
    sqlite.max(postgres).max(mssql)
}

fn runner_sqlite() -> Runner {
    sqlite_migrations::migrations::runner().set_grouped(true)
}

fn runner_postgres() -> Runner {
    postgres_migrations::migrations::runner().set_grouped(true)
}

fn runner_mssql() -> Runner {
    mssql_migrations::migrations::runner()
}

fn map_err(err: refinery::Error) -> StoreError {
    StoreError::InvalidState(format!("database migration failed: {err}"))
}

fn map_pg_err(err: postgres::Error) -> StoreError {
    StoreError::InvalidState(format!("PostgreSQL migration error: {err}"))
}

fn map_tiberius_err(err: tiberius::error::Error) -> StoreError {
    StoreError::InvalidState(format!("MSSQL migration error: {err}"))
}

fn guard_not_newer(old_version: i64) -> StoreResult<()> {
    let latest = latest_version();
    if old_version > latest {
        return Err(StoreError::InvalidState(format!(
            "database schema version {old_version} is newer than this build supports ({latest}); upgrade the server"
        )));
    }

    Ok(())
}

/// Apply every pending SQLite migration inside a single grouped transaction.
pub fn migrate_sqlite(conn: &mut Connection) -> StoreResult<()> {
    let old_version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    guard_not_newer(old_version)?;
    if old_version > 0 && sqlite_history_count(conn)? == 0 {
        runner_sqlite()
            .set_target(Target::FakeVersion(old_version as i32))
            .run(conn)
            .map_err(map_err)?;
    }

    runner_sqlite().run(conn).map_err(map_err)?;
    let version = sqlite_schema_version(conn)?;
    conn.execute_batch(&format!("PRAGMA user_version = {version}"))?;
    Ok(())
}

pub fn sqlite_schema_version(conn: &Connection) -> StoreResult<i64> {
    if table_exists_sqlite(conn, "refinery_schema_history")? {
        let version: i64 = conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM refinery_schema_history",
            [],
            |row| row.get(0),
        )?;
        if version > 0 {
            return Ok(version);
        }
    }

    Ok(conn.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

fn sqlite_history_count(conn: &Connection) -> StoreResult<i64> {
    if !table_exists_sqlite(conn, "refinery_schema_history")? {
        return Ok(0);
    }

    Ok(conn.query_row("SELECT COUNT(*) FROM refinery_schema_history", [], |row| {
        row.get(0)
    })?)
}

fn table_exists_sqlite(conn: &Connection, name: &str) -> StoreResult<bool> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// Apply every pending PostgreSQL migration. Concurrent first starts serialize on an advisory lock.
pub fn migrate_postgres(client: &mut PgClient) -> StoreResult<()> {
    client
        .execute("SELECT pg_advisory_lock($1)", &[&PG_MIGRATION_LOCK_ID])
        .map_err(map_pg_err)?;
    let result = migrate_postgres_locked(client);
    let _ = client.execute("SELECT pg_advisory_unlock($1)", &[&PG_MIGRATION_LOCK_ID]);
    result
}

fn migrate_postgres_locked(client: &mut PgClient) -> StoreResult<()> {
    let history_exists: bool = client
        .query_one("SELECT to_regclass('refinery_schema_history') IS NOT NULL", &[])
        .map_err(map_pg_err)?
        .get(0);
    if history_exists {
        let old_version: i64 = client
            .query_one(
                "SELECT COALESCE(MAX(version), 0)::bigint FROM refinery_schema_history",
                &[],
            )
            .map_err(map_pg_err)?
            .get(0);
        guard_not_newer(old_version)?;
    }

    runner_postgres().run(client).map_err(map_err)?;
    Ok(())
}

/// Apply every pending MSSQL migration from `migrations/mssql/V<n>__*.sql`,
/// verifying checksums and recording history in `dbo.refinery_schema_history`.
pub async fn migrate_mssql(client: &mut MssqlClient) -> StoreResult<()> {
    client
        .simple_query(
            "IF OBJECT_ID('dbo.refinery_schema_history', 'U') IS NULL
             CREATE TABLE dbo.refinery_schema_history (
                 version INT PRIMARY KEY,
                 name NVARCHAR(255) NOT NULL,
                 applied_on NVARCHAR(64) NOT NULL,
                 checksum NVARCHAR(64) NOT NULL
             );",
        )
        .await
        .map_err(map_tiberius_err)?
        .into_results()
        .await
        .map_err(map_tiberius_err)?;

    let applied_rows = client
        .simple_query("SELECT version, checksum FROM dbo.refinery_schema_history")
        .await
        .map_err(map_tiberius_err)?
        .into_first_result()
        .await
        .map_err(map_tiberius_err)?;

    let mut applied: HashMap<i32, String> = HashMap::new();
    let mut max_applied = 0i64;
    for r in applied_rows {
        let ver = r.get::<i32, _>(0).unwrap_or(0);
        let csum = r.get::<&str, _>(1).unwrap_or("").to_string();
        if i64::from(ver) > max_applied {
            max_applied = i64::from(ver);
        }

        applied.insert(ver, csum);
    }

    guard_not_newer(max_applied)?;

    let mut migrations = runner_mssql().get_migrations().to_vec();
    migrations.sort_by_key(|m| m.version());

    for m in migrations {
        let version = m.version();
        let checksum = m.checksum().to_string();
        if let Some(existing_checksum) = applied.get(&version) {
            if existing_checksum != &checksum {
                return Err(StoreError::InvalidState(format!(
                    "MSSQL migration V{version}__{} checksum mismatch (db={existing_checksum}, binary={checksum})",
                    m.name()
                )));
            }

            continue;
        }

        let sql = m.sql().unwrap_or("");
        client
            .simple_query("BEGIN TRANSACTION")
            .await
            .map_err(map_tiberius_err)?
            .into_results()
            .await
            .map_err(map_tiberius_err)?;
        let step_res: StoreResult<()> = async {
            if !sql.trim().is_empty() {
                client
                    .simple_query(sql)
                    .await
                    .map_err(map_tiberius_err)?
                    .into_results()
                    .await
                    .map_err(map_tiberius_err)?;
            }

            let now = now_utc();
            let name = m.name();
            client
                .execute(
                    "INSERT INTO dbo.refinery_schema_history (version, name, applied_on, checksum)
                     VALUES (@P1, @P2, @P3, @P4)",
                    &[&version, &name, &now.as_str(), &checksum.as_str()],
                )
                .await
                .map_err(map_tiberius_err)?;
            Ok(())
        }
        .await;

        match step_res {
            Ok(()) => {
                client
                    .simple_query("COMMIT TRANSACTION")
                    .await
                    .map_err(map_tiberius_err)?
                    .into_results()
                    .await
                    .map_err(map_tiberius_err)?;
            }
            Err(err) => {
                let _ = client.simple_query("ROLLBACK TRANSACTION").await;
                return Err(err);
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_migration_numbering_matches() {
        let versions = |runner: Runner| {
            let mut v: Vec<i64> = runner
                .get_migrations()
                .iter()
                .map(|m| m.version() as i64)
                .collect();
            v.sort_unstable();
            v
        };
        assert_eq!(versions(runner_sqlite()), versions(runner_postgres()));
        assert_eq!(versions(runner_sqlite()), versions(runner_mssql()));
        assert_eq!(latest_version(), 4);
    }

    #[test]
    fn sqlite_migration_is_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        migrate_sqlite(&mut conn).unwrap();
        migrate_sqlite(&mut conn).unwrap();
        assert_eq!(sqlite_history_count(&conn).unwrap(), 4);
        assert_eq!(sqlite_schema_version(&conn).unwrap(), 4);
    }
}
