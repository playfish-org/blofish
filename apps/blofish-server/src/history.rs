use crate::db;
use sqlx::SqlitePool;

pub struct Entry<'a> {
    pub event: &'a str,
    pub media_type: Option<&'a str>,
    pub movie_id: Option<i64>,
    pub series_id: Option<i64>,
    pub episode_id: Option<i64>,
    pub title: String,
    pub message: String,
}

/// Best effort: history failures are logged, never propagated.
pub async fn add(db: &SqlitePool, e: Entry<'_>) {
    let r = sqlx::query(
        "INSERT INTO history (event, media_type, movie_id, series_id, episode_id, title, message, created_at) VALUES (?,?,?,?,?,?,?,?)",
    )
    .bind(e.event)
    .bind(e.media_type)
    .bind(e.movie_id)
    .bind(e.series_id)
    .bind(e.episode_id)
    .bind(&e.title)
    .bind(&e.message)
    .bind(db::now())
    .execute(db)
    .await;
    if let Err(err) = r {
        tracing::error!("history insert: {err}");
    }
}
