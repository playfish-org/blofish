//! Discover (TMDB browsing with library/request status). Available to every user.

use crate::auth::CurrentUser;
use crate::error::{AppError, AppResult};
use crate::requests::{self, Request, RequestRow};
use crate::state::AppState;
use crate::tmdb::{self, SearchItem};
use axum::extract::{Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/discover/trending", get(trending))
        .route("/discover/search", get(search))
        .route("/discover/movie/{id}", get(movie))
        .route("/discover/tv/{id}", get(tv))
}

#[derive(Serialize)]
struct DiscoverItem {
    media_type: String,
    tmdb_id: i64,
    title: String,
    year: Option<i64>,
    overview: String,
    poster_url: Option<String>,
    backdrop_url: Option<String>,
    vote_average: Option<f64>,
    library_id: Option<i64>,
    available: bool,
    request: Option<Request>,
}

#[derive(Serialize)]
struct Season {
    season: i64,
    name: String,
    episode_count: i64,
    air_date: Option<String>,
}

#[derive(Serialize)]
struct DiscoverDetail {
    #[serde(flatten)]
    item: DiscoverItem,
    genres: Vec<String>,
    runtime: Option<i64>,
    seasons: Vec<Season>,
}

/// Library + request lookups for a batch of items.
struct Status {
    movies: HashMap<i64, (i64, bool)>,
    series: HashMap<i64, (i64, bool)>,
    requests: HashMap<(String, i64), RequestRow>,
}

async fn status(state: &AppState) -> AppResult<Status> {
    let movies: Vec<(i64, i64, bool)> = sqlx::query_as("SELECT tmdb_id, id, file_path IS NOT NULL FROM movies").fetch_all(&state.db).await?;
    let series: Vec<(i64, i64, bool)> = sqlx::query_as(
        "SELECT s.tmdb_id, s.id, (SELECT COUNT(*) FROM episodes e WHERE e.series_id = s.id AND e.season > 0 AND e.file_path IS NOT NULL) > 0 FROM series s",
    )
    .fetch_all(&state.db)
    .await?;
    let reqs: Vec<RequestRow> = sqlx::query_as("SELECT * FROM requests ORDER BY id").fetch_all(&state.db).await?;
    Ok(Status {
        movies: movies.into_iter().map(|(t, id, f)| (t, (id, f))).collect(),
        series: series.into_iter().map(|(t, id, f)| (t, (id, f))).collect(),
        // later rows overwrite earlier ones → latest request per item
        requests: reqs.into_iter().map(|r| ((r.media_type.clone(), r.tmdb_id), r)).collect(),
    })
}

async fn item(state: &AppState, st: &Status, s: SearchItem) -> AppResult<DiscoverItem> {
    let media_type = s.media_type.clone().unwrap_or_else(|| "movie".into());
    let lib = if media_type == "movie" { st.movies.get(&s.id) } else { st.series.get(&s.id) };
    let request = match st.requests.get(&(media_type.clone(), s.id)) {
        Some(r) => Some(requests::to_api(state, r.clone()).await?),
        None => None,
    };
    Ok(DiscoverItem {
        tmdb_id: s.id,
        title: s.title.clone().unwrap_or_default(),
        year: tmdb::year_of(&s.release_date),
        overview: s.overview.clone().unwrap_or_default(),
        poster_url: tmdb::poster(&s.poster_path),
        backdrop_url: tmdb::backdrop(&s.backdrop_path),
        vote_average: s.vote_average,
        library_id: lib.map(|l| l.0),
        available: lib.is_some_and(|l| l.1),
        request,
        media_type,
    })
}

async fn items(state: &AppState, list: Vec<SearchItem>) -> AppResult<Vec<DiscoverItem>> {
    let st = status(state).await?;
    let mut out = Vec::with_capacity(list.len());
    for s in list {
        out.push(item(state, &st, s).await?);
    }
    Ok(out)
}

/// One page of Discover results.
#[derive(Serialize)]
struct DiscoverPage {
    results: Vec<DiscoverItem>,
    page: u32,
    total_pages: u32,
}

async fn page_of(state: &AppState, p: tmdb::Paged<SearchItem>) -> AppResult<DiscoverPage> {
    Ok(DiscoverPage { results: items(state, p.results).await?, page: p.page, total_pages: p.total_pages })
}

#[derive(Deserialize)]
struct TrendingQ {
    media_type: Option<String>,
    page: Option<u32>,
}

async fn trending(State(s): State<AppState>, _u: CurrentUser, Query(q): Query<TrendingQ>) -> AppResult<Json<DiscoverPage>> {
    let p = s.tmdb().await.trending(q.media_type.as_deref().unwrap_or("all"), q.page.unwrap_or(1)).await.map_err(up)?;
    Ok(Json(page_of(&s, p).await?))
}

#[derive(Deserialize)]
struct SearchQ {
    q: String,
    page: Option<u32>,
}

async fn search(State(s): State<AppState>, _u: CurrentUser, Query(q): Query<SearchQ>) -> AppResult<Json<DiscoverPage>> {
    if q.q.trim().is_empty() {
        return Ok(Json(DiscoverPage { results: vec![], page: 1, total_pages: 0 }));
    }
    let p = s.tmdb().await.search(q.q.trim(), q.page.unwrap_or(1)).await.map_err(up)?;
    Ok(Json(page_of(&s, p).await?))
}

fn up(e: anyhow::Error) -> AppError {
    AppError::Upstream(format!("{e:#}"))
}

async fn movie(State(s): State<AppState>, _u: CurrentUser, Path(id): Path<i64>) -> AppResult<Json<DiscoverDetail>> {
    let d = s.tmdb().await.movie(id).await.map_err(up)?;
    let st = status(&s).await?;
    let base = SearchItem {
        media_type: Some("movie".into()),
        id: d.id,
        title: Some(d.title.clone()),
        release_date: d.release_date.clone(),
        overview: d.overview.clone(),
        poster_path: d.poster_path.clone(),
        backdrop_path: d.backdrop_path.clone(),
        vote_average: d.vote_average,
    };
    Ok(Json(DiscoverDetail {
        item: item(&s, &st, base).await?,
        genres: d.genres.into_iter().map(|g| g.name).collect(),
        runtime: d.runtime,
        seasons: vec![],
    }))
}

async fn tv(State(s): State<AppState>, _u: CurrentUser, Path(id): Path<i64>) -> AppResult<Json<DiscoverDetail>> {
    let d = s.tmdb().await.tv(id).await.map_err(up)?;
    let st = status(&s).await?;
    let base = SearchItem {
        media_type: Some("tv".into()),
        id: d.id,
        title: Some(d.name.clone()),
        release_date: d.first_air_date.clone(),
        overview: d.overview.clone(),
        poster_path: d.poster_path.clone(),
        backdrop_path: d.backdrop_path.clone(),
        vote_average: d.vote_average,
    };
    Ok(Json(DiscoverDetail {
        item: item(&s, &st, base).await?,
        genres: d.genres.into_iter().map(|g| g.name).collect(),
        runtime: d.episode_run_time.first().copied(),
        seasons: d
            .seasons
            .into_iter()
            .map(|x| Season { season: x.season_number, name: x.name, episode_count: x.episode_count, air_date: x.air_date })
            .collect(),
    }))
}
