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
    /// Seeding limits for imported downloads: when one is reached the torrent is removed and its
    /// downloaded files deleted (the library copy stays). None = no limit.
    /// Defaults: ratio 2, one week (168 h), no upload limit.
    pub seed_ratio_limit: Option<f64>,
    pub seed_time_limit_hours: Option<u32>,
    pub seed_upload_limit_gb: Option<f64>,
    /// FlareSolverr address for sites behind Cloudflare/DDoS-Guard bot checks; empty = off.
    pub flaresolverr_url: String,
    /// ISO 3166-1 country for age ratings, release dates and where to stream.
    pub region: String,
    /// How often to scan the root folders for files added or removed outside Argus; 0 = never.
    pub library_scan_interval_minutes: u32,
    /// Add folders the scan doesn't know to the library (matched on TMDB by name).
    pub library_scan_add_new: bool,

    // Naming (see naming.rs). Formats use Radarr/Sonarr tokens.
    /// Name imported movie files with `movie_file_format`; off keeps the release's file name.
    pub rename_movies: bool,
    /// Name imported episode files with `episode_file_format`; off keeps the release's file name.
    pub rename_episodes: bool,
    /// Swap characters Windows shares refuse for look-alikes (/ → +, ? → !); off removes them.
    pub replace_illegal_characters: bool,
    pub colon_replacement: ColonReplacement,
    pub movie_folder_format: String,
    pub movie_file_format: String,
    pub series_folder_format: String,
    pub season_folder_format: String,
    pub episode_file_format: String,
    /// Series in an anime library (absolute numbers).
    pub anime_episode_file_format: String,
    pub multi_episode_style: MultiEpisodeStyle,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ColonReplacement {
    Delete,
    Dash,
    SpaceDash,
    SpaceDashSpace,
    Smart,
}

/// How a file holding several episodes is named: S01E01-02-03 (extend), S01E01.S01E02 (duplicate),
/// S01E01E02 (repeat), S01E01-E02 (scene), S01E01-03 (range), S01E01-E03 (prefixed range).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MultiEpisodeStyle {
    Extend,
    Duplicate,
    Repeat,
    Scene,
    Range,
    PrefixedRange,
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
            import_mode: ImportMode::Copy,
            rss_interval_minutes: 15,
            hunter_enabled: true,
            hunter_interval_minutes: 30,
            hunter_missing_per_run: 2,
            hunter_upgrades_per_run: 1,
            hunter_max_searches_per_hour: 20,
            auto_approve_admin_requests: true,
            min_seeders: 1,
            seed_ratio_limit: Some(2.0),
            seed_time_limit_hours: Some(168),
            seed_upload_limit_gb: None,
            flaresolverr_url: std::env::var("ARGUS_FLARESOLVERR_URL").unwrap_or_default(),
            region: "US".into(),
            library_scan_interval_minutes: 30,
            library_scan_add_new: true,
            rename_movies: true,
            rename_episodes: true,
            replace_illegal_characters: true,
            colon_replacement: ColonReplacement::Smart,
            movie_folder_format: "{Movie Title} ({Release Year})".into(),
            movie_file_format: "{Movie Title} ({Release Year}) {Quality Full}".into(),
            series_folder_format: "{Series Title} ({Series Year})".into(),
            season_folder_format: "Season {season:00}".into(),
            episode_file_format: "{Series Title} - S{season:00}E{episode:00} - {Episode Title} {Quality Full}".into(),
            anime_episode_file_format: "{Series Title} - S{season:00}E{episode:00} - {absolute:000} - {Episode Title} {Quality Full}".into(),
            multi_episode_style: MultiEpisodeStyle::Extend,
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
