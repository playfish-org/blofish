mod api;
mod auth;
mod cardigann;
mod db;
mod decision;
mod downloads;
mod duplicates;
mod error;
mod history;
mod hunter;
mod import;
mod indexers;
mod libraries;
mod library;
mod naming;
mod parser;
mod plex;
mod quality;
mod rename;
mod requests;
mod scan;
mod seeding;
mod sorting;
mod rss;
mod search;
mod settings;
mod state;
mod static_files;
mod tasks;
mod tmdb;
mod tmdb_details;

use anyhow::Context;
use axum::Router;
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,tower_http=warn")))
        .init();
    let config_dir = PathBuf::from(std::env::var("ARGUS_CONFIG").unwrap_or_else(|_| "/config".into()));
    let bind = std::env::var("ARGUS_BIND").unwrap_or_else(|_| "0.0.0.0:7979".into());

    let pool = db::connect(&config_dir).await?;
    cardigann::catalog::init(&config_dir);
    library::seed_defaults(&pool).await?;
    let settings = settings::load(&pool).await?;
    cardigann::flaresolverr::configure(&settings.flaresolverr_url);
    let state = state::AppState::new(pool, settings);
    tasks::start(state.clone());

    let app = Router::new()
        .nest("/api", api::router())
        .fallback(static_files::serve)
        .layer(tower_http::trace::TraceLayer::new_for_http())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&bind).await.with_context(|| format!("bind {bind}"))?;
    tracing::info!("argus-server {} listening on http://{bind} (config: {})", env!("CARGO_PKG_VERSION"), config_dir.display());
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let ctrl_c = tokio::signal::ctrl_c();
            #[cfg(unix)]
            {
                let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
                tokio::select! { _ = ctrl_c => {}, _ = term.recv() => {} }
            }
            #[cfg(not(unix))]
            ctrl_c.await.ok();
            tracing::info!("shutting down");
        })
        .await?;
    Ok(())
}
