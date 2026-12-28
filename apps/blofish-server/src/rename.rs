// apps/blofish-server/src/rename.rs
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// Previews and applies renames so library files match the naming formats.

//! Bring files already in the library in line with the naming formats (see naming.rs):
//! preview what would change, then do exactly that.
//!
//! A movie's or series' folder is renamed to its folder format, and each video file (with the
//! subtitles and .nfo next to it that share its name) to its file format, when renaming is on.
//! A loose movie file in the root folder moves into a folder of its own. An artist's folder is
//! renamed to the artist folder format, each album's folder (with its cover and anything else
//! in it) to the album folder format inside it, and each track to the track format. Nothing is
//! ever overwritten: a name already taken is reported and skipped.

use crate::db;
use crate::history;
use crate::library::{self, EpisodeRow, MovieRow, SeriesRow};
use crate::naming;
use crate::quality;
use crate::state::AppState;
use anyhow::{Context, anyhow, bail};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Files that travel with a video when they share its name ("Movie.en.srt", "Movie.nfo").
pub(crate) const SIDECAR_EXT: &[&str] = &["srt", "ass", "ssa", "sub", "idx", "sup", "vtt", "nfo", "lrc"];

#[derive(Debug, Serialize, Clone)]
pub struct Change {
    pub from: String,
    pub to: String,
}

/// What renaming one movie or series would do.
#[derive(Debug, Serialize)]
pub struct Plan {
    pub media_type: &'static str,
    pub id: i64,
    pub title: String,
    /// The folder as it is, and as it will be (the same when it stays).
    pub path: String,
    pub new_path: String,
    /// Files, as they are now → where they end up.
    pub files: Vec<Change>,
    /// Why something won't be renamed.
    pub problems: Vec<String>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.path == self.new_path && self.files.is_empty()
    }
}

#[derive(Debug, Serialize, Default)]
pub struct Outcome {
    pub renamed: usize,
    pub failed: Vec<Failure>,
}

#[derive(Debug, Serialize)]
pub struct Failure {
    pub title: String,
    pub error: String,
}

// ------------------------------------------------------------------ planning

pub async fn plan_movie(state: &AppState, m: &MovieRow) -> anyhow::Result<Plan> {
    let set = state.settings().await;
    let mut plan = Plan { media_type: "movie", id: m.id, title: m.display(), path: m.path.clone(), new_path: m.path.clone(), files: vec![], problems: vec![] };
    // A video that isn't on TMDB keeps the name it came with.
    if m.tmdb_id.is_none() {
        return Ok(plan);
    }
    let parent = Path::new(&m.path).parent().map(Path::to_path_buf).unwrap_or_default();
    let nm = naming::Movie { title: &m.title, year: m.year, imdb_id: m.imdb_id.as_deref(), tmdb_id: m.tmdb_id };
    let wanted = parent.join(naming::movie_folder(&set, &nm)).to_string_lossy().into_owned();
    let folder_exists = is_dir(&m.path).await;
    if wanted != m.path {
        if let Some(why) = folder_blocked(state, "movie", m.id, &m.path, &wanted, folder_exists).await? {
            plan.problems.push(why);
        } else {
            plan.new_path = wanted;
        }
    }
    let Some(fp) = m.file_path.as_deref() else { return Ok(plan) };
    if !is_file(fp).await {
        return Ok(plan);
    }
    let video = Path::new(fp);
    let name = if set.rename_movies {
        let q = quality::by_id(m.file_quality.as_deref().unwrap_or("unknown"));
        format!("{}{}", naming::movie_file(&set, &nm, q.name), dot_ext(video))
    } else {
        file_name(video)
    };
    // A loose file (not inside the movie's folder) moves into the folder.
    let dest = Path::new(&plan.new_path).join(&name);
    add_with_sidecars(&mut plan, video, &dest).await;
    Ok(plan)
}

pub async fn plan_series(state: &AppState, s: &SeriesRow) -> anyhow::Result<Plan> {
    let set = state.settings().await;
    let mut plan = Plan { media_type: "tv", id: s.id, title: s.title.clone(), path: s.path.clone(), new_path: s.path.clone(), files: vec![], problems: vec![] };
    let parent = Path::new(&s.path).parent().map(Path::to_path_buf).unwrap_or_default();
    let nx = naming::Series { title: &s.title, year: s.year, imdb_id: s.imdb_id.as_deref(), tvdb_id: s.tvdb_id, tmdb_id: s.tmdb_id };
    let wanted = parent.join(naming::series_folder(&set, &nx)).to_string_lossy().into_owned();
    let folder_exists = is_dir(&s.path).await;
    if wanted != s.path {
        if !folder_exists {
            // Nothing on disk yet: the next import creates it under the new name.
            plan.new_path = wanted;
        } else if let Some(why) = folder_blocked(state, "tv", s.id, &s.path, &wanted, true).await? {
            plan.problems.push(why);
        } else {
            plan.new_path = wanted;
        }
    }
    let anime = crate::libraries::of_root(&state.db, s.root_folder_id).await?.is_some_and(|l| l.anime);
    // One file can hold several episodes.
    let mut files: BTreeMap<String, Vec<EpisodeRow>> = BTreeMap::new();
    for e in library::episodes(&state.db, s.id).await? {
        if let Some(fp) = e.file_path.clone() {
            files.entry(fp).or_default().push(e);
        }
    }
    for (fp, mut eps) in files {
        if !is_file(&fp).await {
            continue;
        }
        eps.sort_by_key(|e| (e.season, e.episode));
        let season = eps[0].season;
        let video = Path::new(&fp);
        let name = if set.rename_episodes && eps.iter().all(|e| e.season == season) {
            let q = quality::by_id(eps[0].file_quality.as_deref().unwrap_or("unknown"));
            let list: Vec<naming::Episode> = eps
                .iter()
                .map(|e| naming::Episode { episode: e.episode, absolute: e.absolute_number, title: &e.title, air_date: e.air_date.as_deref() })
                .collect();
            format!("{}{}", naming::episode_file(&set, &nx, season, &list, q.name, anime), dot_ext(video))
        } else {
            file_name(video)
        };
        let dest = Path::new(&plan.new_path).join(naming::season_folder(&set, season)).join(name);
        add_with_sidecars(&mut plan, video, &dest).await;
    }
    Ok(plan)
}

pub async fn plan_artist(state: &AppState, a: &crate::music::ArtistRow) -> anyhow::Result<Plan> {
    let set = state.settings().await;
    let mut plan =
        Plan { media_type: "music", id: a.id, title: a.name.clone(), path: a.path.clone(), new_path: a.path.clone(), files: vec![], problems: vec![] };
    let parent = Path::new(&a.path).parent().map(Path::to_path_buf).unwrap_or_default();
    let na = naming::Artist { name: &a.name, mbid: &a.mbid };
    let wanted = parent.join(naming::artist_folder(&set, &na)).to_string_lossy().into_owned();
    let folder_exists = is_dir(&a.path).await;
    if wanted != a.path {
        if !folder_exists {
            plan.new_path = wanted;
        } else if let Some(why) = folder_blocked(state, "music", a.id, &a.path, &wanted, true).await? {
            plan.problems.push(why);
        } else {
            plan.new_path = wanted;
        }
    }
    for album in crate::music::albums(&state.db, a.id).await? {
        let mut tracks: Vec<crate::music::TrackRow> = Vec::new();
        for t in crate::music::tracks(&state.db, album.id).await? {
            if let Some(fp) = &t.file_path
                && is_file(fp).await
            {
                tracks.push(t);
            }
        }
        if tracks.is_empty() {
            continue;
        }
        let media = album_media(state, &tracks).await;
        let nb = naming::Album { title: &album.title, year: album.year(), album_type: &album.album_type, mbid: &album.mbid, media };
        let album_dir = Path::new(&plan.new_path).join(naming::album_folder(&set, &na, &nb));
        let discs = tracks
            .iter()
            .map(|t| t.disc)
            .max()
            .unwrap_or(1)
            .max(sqlx::query_scalar::<_, i64>("SELECT COALESCE(MAX(disc), 1) FROM tracks WHERE album_id = ?").bind(album.id).fetch_one(&state.db).await?);
        // Where the files are now; the album's folder moves as a whole when it holds just them.
        let dirs: std::collections::BTreeSet<PathBuf> =
            tracks.iter().filter_map(|t| Path::new(t.file_path.as_deref().unwrap_or_default()).parent().map(Path::to_path_buf)).collect();
        let mut base: Option<PathBuf> = None; // the album's folder after its move, if it moves
        if dirs.len() == 1 {
            let dir = dirs.iter().next().cloned().unwrap_or_default();
            let dir_s = dir.to_string_lossy().into_owned();
            let now = PathBuf::from(moved(&dir_s, &plan.path, &plan.new_path));
            let ours = tracks.iter().filter_map(|t| t.file_path.clone()).collect::<std::collections::HashSet<_>>();
            let only_ours = audio_in(&dir).await.iter().all(|f| ours.contains(f));
            if now != album_dir && Path::new(&dir_s) != Path::new(&a.path) && only_ours {
                let target = album_dir.to_string_lossy().into_owned();
                if is_dir(&target).await && !same_ignoring_case(&now.to_string_lossy(), &target) {
                    plan.problems.push(format!("{target} already exists, so {} keeps its folder", album.title));
                } else {
                    plan.files.push(Change { from: dir_s.clone(), to: target });
                    base = Some(album_dir.clone());
                }
            } else if now == album_dir {
                base = Some(album_dir.clone());
            }
        }
        for t in &tracks {
            let fp = t.file_path.clone().unwrap_or_default();
            let file = Path::new(&fp);
            let name = if set.rename_tracks {
                let q = quality::by_id(t.file_quality.as_deref().unwrap_or("audio-unknown"));
                format!(
                    "{}{}",
                    naming::track_file(&set, &na, &nb, &naming::Track { disc: t.disc, number: t.number, title: &t.title }, discs, q.name),
                    dot_ext(file)
                )
            } else {
                file_name(file)
            };
            // From where the folder moves put it.
            let (from, to) = match &base {
                Some(b) => (b.join(file_name(file)), b.join(&name)),
                None => (file.to_path_buf(), album_dir.join(&name)),
            };
            if from != to {
                add_with_sidecars(&mut plan, &from, &to).await;
            }
        }
    }
    Ok(plan)
}

/// The album's audio details, from what import or scan stored; files from before that was
/// stored are read (one per album) and remembered.
async fn album_media(state: &AppState, tracks: &[crate::music::TrackRow]) -> naming::MediaInfo {
    if tracks.iter().all(|t| t.sample_rate.is_none())
        && let Some(fp) = tracks.iter().find_map(|t| t.file_path.clone())
    {
        let path = PathBuf::from(&fp);
        if let Ok(info) = tokio::task::spawn_blocking(move || crate::music_import::read_file(&path, 0)).await {
            for t in tracks {
                let _ = sqlx::query("UPDATE tracks SET bit_depth = ?, sample_rate = ? WHERE id = ?")
                    .bind(info.bit_depth)
                    .bind(info.sample_rate)
                    .bind(t.id)
                    .execute(&state.db)
                    .await;
            }
            return crate::music_import::album_media(tracks.iter().map(|t| (info.bit_depth, info.sample_rate, t.file_quality.as_deref())));
        }
    }
    crate::music_import::album_media(tracks.iter().map(|t| (t.bit_depth, t.sample_rate, t.file_quality.as_deref())))
}

/// Audio files right inside `dir`.
async fn audio_in(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(mut rd) = tokio::fs::read_dir(dir).await else { return out };
    while let Ok(Some(e)) = rd.next_entry().await {
        if crate::music_import::is_audio(&e.path()) {
            out.push(e.path().to_string_lossy().into_owned());
        }
    }
    out
}

/// Why the folder can't become `wanted`, if it can't.
async fn folder_blocked(state: &AppState, media_type: &str, id: i64, current: &str, wanted: &str, exists: bool) -> anyhow::Result<Option<String>> {
    if is_dir(wanted).await && !same_ignoring_case(current, wanted) {
        return Ok(Some(format!("{wanted} already exists")));
    }
    if !exists {
        return Ok(None);
    }
    // Another library entry keeps files in this folder: moving it would lose them.
    let prefix = format!("{}/%", current.trim_end_matches('/'));
    let others: i64 = if media_type == "movie" {
        sqlx::query_scalar("SELECT COUNT(*) FROM movies WHERE id != ? AND (path = ? OR path LIKE ? OR file_path LIKE ?)")
            .bind(id)
            .bind(current)
            .bind(&prefix)
            .bind(&prefix)
            .fetch_one(&state.db)
            .await?
    } else if media_type == "music" {
        sqlx::query_scalar("SELECT COUNT(*) FROM artists WHERE id != ? AND (path = ? OR path LIKE ?)")
            .bind(id)
            .bind(current)
            .bind(&prefix)
            .fetch_one(&state.db)
            .await?
    } else {
        sqlx::query_scalar("SELECT COUNT(*) FROM series WHERE id != ? AND (path = ? OR path LIKE ?)")
            .bind(id)
            .bind(current)
            .bind(&prefix)
            .fetch_one(&state.db)
            .await?
    };
    Ok((others > 0).then(|| format!("{current} also holds another library entry, so it keeps its name")))
}

/// The video and its sidecars, where their names change (a file that only moves along with its
/// folder isn't listed). `from` is where they are now.
async fn add_with_sidecars(plan: &mut Plan, video: &Path, dest: &Path) {
    let mut push = |from: String, to: String| {
        if moved(&from, &plan.path, &plan.new_path) != to {
            plan.files.push(Change { from, to });
        }
    };
    push(video.to_string_lossy().into_owned(), dest.to_string_lossy().into_owned());
    let (Some(dir), Some(stem), Some(new_stem)) = (video.parent(), video.file_stem(), dest.file_stem()) else { return };
    let (stem, new_stem) = (stem.to_string_lossy().into_owned(), new_stem.to_string_lossy().into_owned());
    let Ok(mut rd) = tokio::fs::read_dir(dir).await else { return };
    while let Ok(Some(entry)) = rd.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix(&stem) else { continue };
        let ext = Path::new(&name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !rest.starts_with('.') || !SIDECAR_EXT.contains(&ext.as_str()) {
            continue;
        }
        push(entry.path().to_string_lossy().into_owned(), dest.with_file_name(format!("{new_stem}{rest}")).to_string_lossy().into_owned());
    }
}

// ------------------------------------------------------------------ doing

/// Carry out a plan made just now. Holds the library lock so a scan doesn't see the files
/// half-moved and mark them gone.
pub async fn apply(state: &AppState, plan: &Plan) -> anyhow::Result<()> {
    if plan.is_empty() {
        return Ok(());
    }
    let _lock = crate::scan::LIBRARY_LOCK.lock().await;
    let _attach = crate::music_scan::ATTACH_LOCK.lock().await;
    let busy: i64 = sqlx::query_scalar(&format!(
        "SELECT COUNT(*) FROM downloads WHERE {} = ? AND status = 'importing'",
        match plan.media_type {
            "movie" => "movie_id",
            "music" => "artist_id",
            _ => "series_id",
        }
    ))
    .bind(plan.id)
    .fetch_one(&state.db)
    .await?;
    if busy > 0 {
        bail!("a download is being imported into it right now; try again in a minute");
    }

    // 1. The folder.
    if plan.new_path != plan.path {
        if is_dir(&plan.path).await {
            rename(Path::new(&plan.path), Path::new(&plan.new_path)).await?;
        }
        let table = match plan.media_type {
            "movie" => "movies",
            "music" => "artists",
            _ => "series",
        };
        sqlx::query(&format!("UPDATE {table} SET path = ? WHERE id = ?")).bind(&plan.new_path).bind(plan.id).execute(&state.db).await?;
        // Paths in the database that pointed into the old folder.
        if plan.media_type == "movie" {
            let fp: Option<String> = sqlx::query_scalar("SELECT file_path FROM movies WHERE id = ?").bind(plan.id).fetch_one(&state.db).await?;
            if let Some(fp) = fp {
                sqlx::query("UPDATE movies SET file_path = ? WHERE id = ?")
                    .bind(moved(&fp, &plan.path, &plan.new_path))
                    .bind(plan.id)
                    .execute(&state.db)
                    .await?;
            }
        } else if plan.media_type == "music" {
            move_track_paths(state, &plan.path, &plan.new_path).await?;
        } else {
            for (id, fp) in sqlx::query_as::<_, (i64, String)>("SELECT id, file_path FROM episodes WHERE series_id = ? AND file_path IS NOT NULL")
                .bind(plan.id)
                .fetch_all(&state.db)
                .await?
            {
                sqlx::query("UPDATE episodes SET file_path = ? WHERE id = ?").bind(moved(&fp, &plan.path, &plan.new_path)).bind(id).execute(&state.db).await?;
            }
        }
    }

    // 2. The files, from wherever the folder rename left them.
    let mut emptied: Vec<PathBuf> = Vec::new();
    for c in &plan.files {
        let from = moved(&c.from, &plan.path, &plan.new_path);
        if from == c.to {
            continue;
        }
        if is_file(&c.to).await && !same_ignoring_case(&from, &c.to) {
            bail!("{} already exists", c.to);
        }
        if let Some(dir) = Path::new(&c.to).parent() {
            tokio::fs::create_dir_all(dir).await.with_context(|| format!("create {}", dir.display()))?;
        }
        let is_folder = is_dir(&from).await;
        if is_folder && is_dir(&c.to).await && !same_ignoring_case(&from, &c.to) {
            bail!("{} already exists", c.to);
        }
        rename(Path::new(&from), Path::new(&c.to)).await?;
        if is_folder {
            // An album's folder: the tracks in it move along.
            move_track_paths(state, &from, &c.to).await?;
            continue;
        }
        if let Some(dir) = Path::new(&from).parent() {
            emptied.push(dir.to_path_buf());
        }
        let table = match plan.media_type {
            "movie" => "movies",
            "music" => "tracks",
            _ => "episodes",
        };
        sqlx::query(&format!("UPDATE {table} SET file_path = ? WHERE file_path = ?")).bind(&c.to).bind(&from).execute(&state.db).await?;
    }

    // 3. Season folders left empty ("Season 1" when files now go in "Season 01"). Never the
    //    item's own folder or anything outside it.
    emptied.sort();
    emptied.dedup();
    for dir in emptied {
        let d = dir.to_string_lossy();
        if d.len() > plan.new_path.len() && d.starts_with(&format!("{}/", plan.new_path)) {
            let _ = tokio::fs::remove_dir(&dir).await; // fails unless empty
        }
    }

    history::add_music(
        &state.db,
        history::Entry {
            event: "renamed",
            media_type: Some(plan.media_type),
            movie_id: (plan.media_type == "movie").then_some(plan.id),
            series_id: (plan.media_type == "tv").then_some(plan.id),
            episode_id: None,
            title: plan.title.clone(),
            message: summary(plan),
        },
        (plan.media_type == "music").then_some(plan.id),
        None,
    )
    .await;
    Ok(())
}

/// Rename and report, item by item. Plex is told once per folder at the end.
pub async fn apply_all(state: &AppState, plans: &[Plan]) -> Outcome {
    let mut out = Outcome::default();
    for p in plans.iter().filter(|p| !p.is_empty()) {
        match apply(state, p).await {
            Ok(()) => {
                out.renamed += 1;
                crate::import::after_import(state, p.media_type, &p.new_path).await;
            }
            Err(e) => out.failed.push(Failure { title: p.title.clone(), error: format!("{e:#}") }),
        }
    }
    out
}

fn summary(p: &Plan) -> String {
    let mut parts = Vec::new();
    if p.path != p.new_path {
        parts.push(format!("{} → {}", p.path, p.new_path));
    }
    if !p.files.is_empty() {
        parts.push(format!("{} file(s) renamed", p.files.len()));
    }
    parts.join("; ")
}

/// Track paths inside folder `old` now under `new`.
async fn move_track_paths(state: &AppState, old: &str, new: &str) -> anyhow::Result<()> {
    let like = format!("{}/%", old.trim_end_matches('/').replace('%', "\\%").replace('_', "\\_"));
    for (id, fp) in
        sqlx::query_as::<_, (i64, String)>("SELECT id, file_path FROM tracks WHERE file_path LIKE ? ESCAPE '\\'").bind(&like).fetch_all(&state.db).await?
    {
        sqlx::query("UPDATE tracks SET file_path = ? WHERE id = ?").bind(moved(&fp, old, new)).bind(id).execute(&state.db).await?;
    }
    Ok(())
}

/// Rename, also when only the case changes on a share that ignores case (via a temporary name).
async fn rename(from: &Path, to: &Path) -> anyhow::Result<()> {
    let ctx = || format!("rename {} → {}", from.display(), to.display());
    if same_ignoring_case(&from.to_string_lossy(), &to.to_string_lossy()) {
        let tmp = to.with_file_name(format!(".blofish-rename-{}", db::now().replace([':', '.'], "")));
        tokio::fs::rename(from, &tmp).await.with_context(ctx)?;
        return tokio::fs::rename(&tmp, to).await.with_context(ctx);
    }
    if tokio::fs::try_exists(to).await.unwrap_or(false) {
        return Err(anyhow!("{} already exists", to.display()));
    }
    tokio::fs::rename(from, to).await.with_context(ctx)
}

// ------------------------------------------------------------------ helpers

/// `p` with the folder `old` swapped for `new`, if it is inside it.
fn moved(p: &str, old: &str, new: &str) -> String {
    match p.strip_prefix(old) {
        Some(rest) if rest.starts_with('/') => format!("{new}{rest}"),
        _ => p.to_string(),
    }
}

fn same_ignoring_case(a: &str, b: &str) -> bool {
    a != b && a.to_lowercase() == b.to_lowercase()
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn dot_ext(p: &Path) -> String {
    p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default()
}

async fn is_dir(p: &str) -> bool {
    tokio::fs::metadata(p).await.is_ok_and(|m| m.is_dir())
}

async fn is_file(p: &str) -> bool {
    tokio::fs::metadata(p).await.is_ok_and(|m| m.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_paths_inside_a_folder_only() {
        assert_eq!(moved("/m/Old (2000)/a.mkv", "/m/Old (2000)", "/m/New (2000)"), "/m/New (2000)/a.mkv");
        assert_eq!(moved("/m/Old (2000) 2/a.mkv", "/m/Old (2000)", "/m/New (2000)"), "/m/Old (2000) 2/a.mkv");
        assert_eq!(moved("/m/loose.mkv", "/m/Old (2000)", "/m/New (2000)"), "/m/loose.mkv");
        assert!(same_ignoring_case("/m/the matrix", "/m/The Matrix"));
        assert!(!same_ignoring_case("/m/a", "/m/a"));
    }
}
