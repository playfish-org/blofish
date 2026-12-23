use super::TestResult;
use crate::auth::Admin;
use crate::error::{AppError, AppResult};
use crate::hunter;
use crate::state::AppState;
use crate::tasks::Task;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Serialize;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/system/status", get(status))
        .route("/system/tasks/{name}/run", post(run_task))
}

#[derive(Serialize)]
struct HunterStats {
    searches_last_hour: i64,
    last_run: Option<String>,
}

#[derive(Serialize)]
struct SystemStatus {
    version: &'static str,
    torrent: TestResult,
    plex: Option<TestResult>,
    tmdb: TestResult,
    tasks: Vec<Task>,
    hunter: HunterStats,
}

async fn status(State(s): State<AppState>, _a: Admin) -> AppResult<Json<SystemStatus>> {
    let set = s.settings().await;
    let tmdb_client = s.tmdb().await;
    let (torrent, tmdb, plex) = tokio::join!(
        super::admin::test_torrent(&s),
        async { tmdb_client.test().await.map(|_| "OK".to_string()).map_err(|e| format!("{e:#}")) },
        async {
            if set.plex_url.is_empty() {
                None
            } else {
                Some(crate::plex::test(&s.http, &set.plex_url, &set.plex_token).await.map_err(|e| format!("{e:#}")))
            }
        }
    );
    Ok(Json(SystemStatus {
        version: env!("CARGO_PKG_VERSION"),
        torrent: TestResult::from(torrent),
        plex: plex.map(TestResult::from),
        tmdb: TestResult::from(tmdb),
        tasks: s.tasks.list(),
        hunter: HunterStats { searches_last_hour: hunter::searches_last_hour(&s).await, last_run: hunter::last_run(&s).await },
    }))
}

async fn run_task(State(s): State<AppState>, _a: Admin, Path(name): Path<String>) -> AppResult<StatusCode> {
    if s.tasks.trigger(&name) { Ok(StatusCode::ACCEPTED) } else { Err(AppError::NotFound) }
}
