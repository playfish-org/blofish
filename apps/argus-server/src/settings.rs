use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub tmdb_api_key: String,
    pub torrent_url: String,
    pub torrent_api_key: String,
    pub plex_url: String,
    pub plex_token: String,
    pub import_mode: ImportMode,
    pub rss_interval_minutes: u32,
    pub hunter_enabled: bool,
    pub hunter_interval_minutes: u32,
    pub hunter_missing_per_run: u32,
    pub hunter_upgrades_per_run: u32,
    pub hunter_max_searches_per_hour: u32,
    pub auto_approve_admin_requests: bool,
    pub min_seeders: u32,
    /// FlareSolverr address for sites behind Cloudflare/DDoS-Guard bot checks; empty = off.
    pub flaresolverr_url: String,
    /// ISO 3166-1 country for age ratings, release dates and where to stream.
    pub region: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ImportMode {
    Hardlink,
    Copy,
    Move,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tmdb_api_key: String::new(),
            torrent_url: std::env::var("ARGUS_TORRENT_URL").unwrap_or_else(|_| "http://localhost:9091".into()),
            torrent_api_key: std::env::var("ARGUS_TORRENT_API_KEY").unwrap_or_default(),
            plex_url: String::new(),
            plex_token: String::new(),
            import_mode: ImportMode::Hardlink,
            rss_interval_minutes: 15,
            hunter_enabled: true,
            hunter_interval_minutes: 30,
            hunter_missing_per_run: 2,
            hunter_upgrades_per_run: 1,
            hunter_max_searches_per_hour: 20,
            auto_approve_admin_requests: true,
            min_seeders: 1,
            flaresolverr_url: std::env::var("ARGUS_FLARESOLVERR_URL").unwrap_or_default(),
            region: "US".into(),
        }
    }
}

pub async fn load(db: &SqlitePool) -> anyhow::Result<Settings> {
    let row: Option<(String,)> = sqlx::query_as("SELECT data FROM settings WHERE id = 1").fetch_optional(db).await?;
    match row {
        Some((data,)) => Ok(serde_json::from_str(&data).unwrap_or_default()),
        None => {
            let s = Settings::default();
            save(db, &s).await?;
            Ok(s)
        }
    }
}

pub async fn save(db: &SqlitePool, s: &Settings) -> anyhow::Result<()> {
    sqlx::query("INSERT INTO settings (id, data) VALUES (1, ?) ON CONFLICT(id) DO UPDATE SET data = excluded.data")
        .bind(serde_json::to_string(s)?)
        .execute(db)
        .await?;
    Ok(())
}
