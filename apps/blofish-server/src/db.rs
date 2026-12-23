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
    Ok(pool)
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

#[cfg(test)]
mod tests {
    use super::*;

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
