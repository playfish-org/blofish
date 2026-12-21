//! Copies of movies and series that are already in the library: what the library scan found in
//! a root folder but could not add, because the library has that title in another folder (see
//! `scan::AnotherCopy`). Listing them shows both copies side by side; deleting removes the
//! extra copy from disk.
//!
//! Only paths on the current list can be deleted, never anything the library uses, and only
//! inside a root folder.

use crate::history;
use crate::import::is_video;
use crate::library::RootFolder;
use crate::parser;
use crate::quality;
use crate::scan;
use crate::state::AppState;
use anyhow::{bail, Context};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize)]
pub struct Duplicate {
    pub path: String,
    pub name: String,
    pub media_type: String,
    pub is_dir: bool,
    /// Bytes on disk (the whole folder for a folder).
    pub size: u64,
    pub videos: usize,
    /// Read from the largest video's name.
    pub quality: Option<String>,
    pub kept: Kept,
    /// This copy is of a higher quality than the one in the library.
    pub better: bool,
}

/// The copy the library uses.
#[derive(Debug, Serialize)]
pub struct Kept {
    pub id: i64,
    pub title: String,
    pub path: String,
    pub file_path: Option<String>,
    pub size: Option<i64>,
    pub quality: Option<String>,
}

#[derive(Debug, Serialize, Default)]
pub struct Outcome {
    pub deleted: usize,
    pub freed: u64,
    pub failed: Vec<Failure>,
}

#[derive(Debug, Serialize)]
pub struct Failure {
    pub path: String,
    pub error: String,
}

/// The duplicates the last library scan found that are still on disk.
pub async fn list(state: &AppState) -> anyhow::Result<Vec<Duplicate>> {
    let mut out = Vec::new();
    for u in scan::unmatched() {
        let Some(id) = u.duplicate_of else { continue };
        let Some(kept) = kept(state, &u.media_type, id).await? else { continue };
        let path = PathBuf::from(&u.path);
        let Ok(meta) = tokio::fs::metadata(&path).await else { continue };
        let (size, videos) = tokio::task::spawn_blocking({
            let path = path.clone();
            move || measure(&path)
        })
        .await?;
        let quality = videos.iter().max_by_key(|v| v.1).map(|v| parser::parse(&file_name(&v.0)).quality).filter(|q| q.id != "unknown");
        let kept_rank = kept.quality.as_deref().map(|q| quality::by_id(q).rank);
        let better = matches!((&quality, kept_rank), (Some(q), Some(k)) if q.rank > k);
        out.push(Duplicate {
            name: u.name,
            media_type: u.media_type,
            is_dir: meta.is_dir(),
            size,
            videos: videos.len(),
            quality: quality.map(|q| q.name.to_string()),
            better,
            kept: Kept { quality: kept.quality.map(|q| quality::by_id(&q).name.to_string()), ..kept },
            path: u.path,
        });
    }
    out.sort_by(|a, b| a.kept.title.to_lowercase().cmp(&b.kept.title.to_lowercase()).then(a.name.cmp(&b.name)));
    Ok(out)
}

/// title, year, path, file_path, file_size, file_quality
type MovieFile = (String, Option<i64>, String, Option<String>, Option<i64>, Option<String>);

async fn kept(state: &AppState, media_type: &str, id: i64) -> anyhow::Result<Option<Kept>> {
    if media_type == "movie" {
        let row: Option<MovieFile> =
            sqlx::query_as("SELECT title, year, path, file_path, file_size, file_quality FROM movies WHERE id = ?").bind(id).fetch_optional(&state.db).await?;
        Ok(row.map(|(title, year, path, file_path, size, quality)| Kept {
            id,
            title: year.map(|y| format!("{title} ({y})")).unwrap_or(title),
            path,
            file_path,
            size,
            quality,
        }))
    } else {
        let row: Option<(String, String, Option<i64>)> = sqlx::query_as(
            "SELECT s.title, s.path, (SELECT SUM(file_size) FROM (SELECT DISTINCT file_path, file_size FROM episodes WHERE series_id = s.id AND file_path IS NOT NULL)) FROM series s WHERE s.id = ?",
        )
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
        Ok(row.map(|(title, path, size)| Kept { id, title, path, file_path: None, size, quality: None }))
    }
}

/// Delete these duplicates from disk. Each must be on the current list.
pub async fn delete(state: &AppState, paths: &[String]) -> anyhow::Result<Outcome> {
    let current = list(state).await?;
    let roots: Vec<RootFolder> = sqlx::query_as("SELECT id, path, media_type FROM root_folders").fetch_all(&state.db).await?;
    let _lock = scan::LIBRARY_LOCK.lock().await;
    let mut out = Outcome::default();
    for p in paths {
        let Some(d) = current.iter().find(|d| &d.path == p) else {
            out.failed.push(Failure { path: p.clone(), error: "not a known duplicate (run a library scan first)".into() });
            continue;
        };
        match delete_one(state, &roots, d).await {
            Ok(()) => {
                out.deleted += 1;
                out.freed += d.size;
                scan::forget_unmatched(&d.path);
                history::add(
                    &state.db,
                    history::Entry {
                        event: "deleted",
                        media_type: Some(if d.media_type == "movie" { "movie" } else { "tv" }),
                        movie_id: (d.media_type == "movie").then_some(d.kept.id),
                        series_id: (d.media_type == "tv").then_some(d.kept.id),
                        episode_id: None,
                        title: d.kept.title.clone(),
                        message: format!("Deleted the duplicate copy {} (the library keeps {})", d.path, d.kept.file_path.as_deref().unwrap_or(&d.kept.path)),
                    },
                )
                .await;
            }
            Err(e) => out.failed.push(Failure { path: d.path.clone(), error: format!("{e:#}") }),
        }
    }
    Ok(out)
}

async fn delete_one(state: &AppState, roots: &[RootFolder], d: &Duplicate) -> anyhow::Result<()> {
    let path = Path::new(&d.path);
    // Directly inside a root folder: never a root itself, never somewhere else.
    let parent = path.parent().map(|p| p.to_string_lossy().trim_end_matches('/').to_string()).unwrap_or_default();
    if !roots.iter().any(|r| r.path.trim_end_matches('/') == parent) {
        bail!("not directly inside a root folder");
    }
    // Nothing in the library may live in it.
    let inside = format!("{}/%", d.path);
    let used: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM movies WHERE path = ?1 OR path LIKE ?2 OR file_path = ?1 OR file_path LIKE ?2)
              + (SELECT COUNT(*) FROM series WHERE path = ?1 OR path LIKE ?2)
              + (SELECT COUNT(*) FROM episodes WHERE file_path = ?1 OR file_path LIKE ?2)",
    )
    .bind(&d.path)
    .bind(&inside)
    .fetch_one(&state.db)
    .await?;
    if used > 0 {
        bail!("the library uses files in it");
    }
    let meta = tokio::fs::symlink_metadata(path).await.with_context(|| format!("{} is gone", d.path))?;
    if meta.is_dir() {
        tokio::fs::remove_dir_all(path).await
    } else {
        tokio::fs::remove_file(path).await
    }
    .with_context(|| format!("delete {}", d.path))
}

/// Total bytes, and the video files with their sizes.
fn measure(path: &Path) -> (u64, Vec<(PathBuf, u64)>) {
    fn walk(p: &Path, depth: usize, total: &mut u64, videos: &mut Vec<(PathBuf, u64)>) {
        let Ok(meta) = std::fs::symlink_metadata(p) else { return };
        if meta.is_file() {
            *total += meta.len();
            if is_video(p) {
                videos.push((p.to_path_buf(), meta.len()));
            }
        } else if meta.is_dir() && depth < 6 {
            for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
                walk(&e.path(), depth + 1, total, videos);
            }
        }
    }
    let (mut total, mut videos) = (0, Vec::new());
    walk(path, 0, &mut total, &mut videos);
    (total, videos)
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
