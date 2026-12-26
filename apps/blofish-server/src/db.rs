// apps/blofish-server/src/db.rs
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// SQLite pool setup, migrations runner and old-database adoption.

use anyhow::Context;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::SqlitePool;
use std::path::Path;
use std::str::FromStr;

pub async fn connect(config_dir: &Path) -> anyhow::Result<SqlitePool> {
    std::fs::create_dir_all(config_dir).with_context(|| format!("create {}", config_dir.display()))?;
    let path = config_dir.join("blofish.db");
    adopt_old_database(config_dir, &path)?;
    let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true)
        .busy_timeout(std::time::Duration::from_secs(10));
    let pool = SqlitePoolOptions::new().max_connections(8).connect_with(opts).await?;
    sqlx::migrate!("./migrations").run(&pool).await.context("run migrations")?;
    drop_root_folder_check(&pool).await.context("update root_folders")?;
    Ok(pool)
}

/// root_folders was made with CHECK (media_type IN ('movie', 'tv')); music folders need it gone.
/// SQLite can't drop a constraint, so the table is rebuilt (same ids), with foreign keys off
/// because movies and series point at it. Does nothing once done.
async fn drop_root_folder_check(pool: &SqlitePool) -> anyhow::Result<()> {
    let sql: Option<String> = sqlx::query_scalar("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'root_folders'").fetch_optional(pool).await?;
    if !sql.is_some_and(|s| s.contains("CHECK")) {
        return Ok(());
    }
    let mut conn = pool.acquire().await?;
    sqlx::query("PRAGMA foreign_keys = OFF").execute(&mut *conn).await?;
    let rebuilt = async {
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        // Dropping the table drops its triggers (the change log's): made again afterwards.
        let triggers: Vec<String> = sqlx::query_scalar("SELECT sql FROM sqlite_master WHERE type = 'trigger' AND tbl_name = 'root_folders'")
            .fetch_all(&mut *tx)
            .await?;
        for step in [
            "CREATE TABLE root_folders_new (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 path TEXT NOT NULL UNIQUE,
                 media_type TEXT NOT NULL,
                 library_id INTEGER REFERENCES libraries(id)
             )",
            "INSERT INTO root_folders_new (id, path, media_type, library_id) SELECT id, path, media_type, library_id FROM root_folders",
            "DROP TABLE root_folders",
            "ALTER TABLE root_folders_new RENAME TO root_folders",
        ] {
            sqlx::query(step).execute(&mut *tx).await?;
        }
        for sql in &triggers {
            sqlx::query(sql).execute(&mut *tx).await?;
        }
        let broken: Vec<(String,)> = sqlx::query_as("SELECT \"table\" FROM pragma_foreign_key_check").fetch_all(&mut *tx).await?;
        if !broken.is_empty() {
            anyhow::bail!("foreign keys broken in {:?}", broken);
        }
        tx.commit().await?;
        anyhow::Ok(())
    }
    .await;
    sqlx::query("PRAGMA foreign_keys = ON").execute(&mut *conn).await?;
    rebuilt?;
    tracing::info!("root folders can now hold music");
    Ok(())
}

/// Before the rename the database was argus.db: move it (and its WAL files) to the new name.
/// Runs before anything opens it.
fn adopt_old_database(config_dir: &Path, path: &Path) -> anyhow::Result<()> {
    let old = config_dir.join("argus.db");
    if path.exists() || !old.exists() {
        return Ok(());
    }
    for suffix in ["-wal", "-shm"] {
        let from = config_dir.join(format!("argus.db{suffix}"));
        if from.exists() {
            std::fs::rename(&from, config_dir.join(format!("blofish.db{suffix}"))).with_context(|| format!("rename {}", from.display()))?;
        }
    }
    std::fs::rename(&old, path).with_context(|| format!("rename {}", old.display()))?;
    tracing::info!("renamed {} to {}", old.display(), path.display());
    Ok(())
}

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn ago(d: chrono::Duration) -> String {
    (chrono::Utc::now() - d).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn from_now(d: chrono::Duration) -> String {
    (chrono::Utc::now() + d).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// A new database in a folder of its own, for tests.
#[cfg(test)]
pub async fn test_pool() -> SqlitePool {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("blofish-test-db-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    connect(&dir).await.unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn root_folders_keep_their_change_triggers() {
        let db = test_pool().await;
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' AND tbl_name = 'root_folders'").fetch_one(&db).await.unwrap();
        assert_eq!(n, 3);
    }

    #[test]
    fn adopts_the_old_database() {
        let dir = std::env::temp_dir().join(format!("blofish-db-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("argus.db"), "db").unwrap();
        std::fs::write(dir.join("argus.db-wal"), "wal").unwrap();
        let path = dir.join("blofish.db");
        adopt_old_database(&dir, &path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "db");
        assert_eq!(std::fs::read_to_string(dir.join("blofish.db-wal")).unwrap(), "wal");
        assert!(!dir.join("argus.db").exists());
        // Never overwrites a database that's already there.
        std::fs::write(dir.join("argus.db"), "stale").unwrap();
        adopt_old_database(&dir, &path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "db");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
