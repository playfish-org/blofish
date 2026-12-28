// apps/blofish-server/src/scan.rs
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// Library scan that keeps the database in step with the media folders on disk.

//! Library scan: keeps the database in step with the media folders on disk, so Blofish knows
//! what you already have and never downloads it again.
//!
//! Network shares (NFS/SMB) don't report changes made from other machines, so instead of
//! waiting for file events the scan runs on a timer (Settings → Media Management), at start-up
//! and when a root folder is added. Each run:
//! - forgets files the database lists that are gone from disk,
//! - attaches video files in a library item's folder that the database doesn't know about,
//! - adds folders it doesn't know to the library, matched on TMDB by folder name
//!   ("Title (Year)", optionally with a "{tmdb-123}" tag).
//!
//! A root folder that can't be read, or is empty while the library says it holds files, is
//! skipped: an unmounted share must never empty the library.

use crate::db;
use crate::history;
use crate::import::{SAMPLE_MAX, is_video};
use crate::library::{self, AddOptions, AddSeriesOptions, EpisodeRow, MonitorMode, MovieRow, RootFolder, SeriesRow};
use crate::parser;
use crate::quality::{self, Quality};
use crate::requests;
use crate::state::AppState;
use crate::tmdb::{self, SearchItem};
use anyhow::{Context, anyhow};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Folders that didn't match on TMDB are retried after this long, not on every scan.
const RETRY_UNMATCHED: Duration = Duration::from_secs(24 * 3600);
/// How deep to look for video files inside a movie / series folder.
const MOVIE_DEPTH: usize = 3;
const SERIES_DEPTH: usize = 4;
/// How deep to look in a folder of videos that aren't on TMDB (collections nest).
const LOCAL_DEPTH: usize = 8;

/// Folder path → (when it last failed to match, why).
/// When a path failed to match, why, and the library entry it copies (if it's a duplicate).
type Failed = (Instant, String, Option<i64>);
static UNMATCHED: Lazy<Mutex<HashMap<String, Failed>>> = Lazy::new(|| Mutex::new(HashMap::new()));
/// Held while the scan runs and while files are renamed (rename.rs), so neither sees the other's
/// half-done work: a file mid-rename looks deleted to the scan.
pub static LIBRARY_LOCK: Lazy<tokio::sync::Mutex<()>> = Lazy::new(|| tokio::sync::Mutex::new(()));
/// What the last finished scan could not add.
static LAST_UNMATCHED: Lazy<Mutex<Vec<Unmatched>>> = Lazy::new(|| Mutex::new(Vec::new()));

/// A folder or file in a root folder that the scan could not add to the library.
#[derive(Debug, Clone, Serialize)]
pub struct Unmatched {
    pub path: String,
    pub name: String,
    pub media_type: String,
    pub reason: String,
    /// The library entry this is another copy of (see duplicates.rs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duplicate_of: Option<i64>,
}

/// A folder or file that is another copy of something already in the library.
#[derive(Debug)]
struct AnotherCopy {
    what: &'static str,
    id: i64,
    path: String,
}

impl std::fmt::Display for AnotherCopy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "another copy of the {} in {}", self.what, self.path)
    }
}

impl std::error::Error for AnotherCopy {}

/// Forget a folder or file the scan could not add (it was deleted).
pub fn forget_unmatched(path: &str) {
    UNMATCHED.lock().unwrap().remove(path);
    LAST_UNMATCHED.lock().unwrap().retain(|u| u.path != path);
}

/// The folders and files the last scan could not add, sorted by name.
pub fn unmatched() -> Vec<Unmatched> {
    LAST_UNMATCHED.lock().unwrap().clone()
}

#[derive(Default)]
pub(crate) struct Report {
    pub added: usize,
    pub found: usize,
    pub missing: usize,
    pub removed: usize,
    /// Music files whose tags were (re)read into the catalog.
    pub catalogued: usize,
    /// Book and audiobook files whose tags were (re)read.
    pub book_files: usize,
    /// Books placed in the library from disk this scan.
    pub books_added: usize,
    pub unmatched: Vec<Unmatched>,
    pub problems: Vec<String>,
}

impl Report {
    fn summary(&self) -> String {
        let mut parts = vec![format!("{} added, {} files found, {} files gone", self.added, self.found, self.missing)];
        if self.removed > 0 {
            parts.push(format!("{} removed (folder deleted, not requested)", self.removed));
        }
        if !self.unmatched.is_empty() {
            parts.push(format!("{} could not be added (listed under Settings → Media Management)", self.unmatched.len()));
        }
        if self.catalogued > 0 {
            parts.push(format!("{} music files catalogued (matched with MusicBrainz in the background)", self.catalogued));
        }
        if self.books_added > 0 {
            parts.push(format!("{} books added from {} files (matched with Audible and OpenLibrary in the background)", self.books_added, self.book_files));
        } else if self.book_files > 0 {
            parts.push(format!("{} book files checked", self.book_files));
        }
        if !self.problems.is_empty() {
            parts.push(format!("skipped: {}", self.problems.join("; ")));
        }
        parts.join(". ")
    }
}

pub async fn run(state: &AppState) -> anyhow::Result<String> {
    let _lock = LIBRARY_LOCK.lock().await;
    let roots: Vec<RootFolder> = sqlx::query_as("SELECT id, path, media_type FROM root_folders ORDER BY id").fetch_all(&state.db).await?;
    if roots.is_empty() {
        return Ok("no root folders".into());
    }
    let add_new = state.settings().await.library_scan_add_new;
    let mut r = Report::default();
    let mut books_seen = false;
    for root in &roots {
        let entries = match list_dir(&root.path).await {
            Ok(e) => e,
            Err(e) => {
                r.problems.push(format!("{} ({e})", root.path));
                continue;
            }
        };
        let res = if root.media_type == "audiobook" || root.media_type == "book" {
            crate::book_scan::catalog(state, root, &entries, &mut r).await.map(|n| {
                r.book_files += n;
                books_seen = true;
            })
        } else if root.media_type == "music" {
            crate::music_scan::catalog(state, root, &entries, &mut r).await.map(|n| r.catalogued += n)
        } else if root.media_type == "movie" {
            scan_movies(state, root, &entries, add_new, &mut r).await
        } else {
            scan_series(state, root, &entries, add_new, &mut r).await
        };
        if let Err(e) = res {
            r.problems.push(format!("{} ({e:#})", root.path));
        }
    }
    // New books: into the library now (quick, local), then linked with Audible / OpenLibrary.
    if books_seen || has_new_books(state).await {
        match crate::book_scan::build_local(state).await {
            Ok((books, files)) if files > 0 => {
                r.books_added += books;
                tracing::info!("books: {books} books ({files} files) added to the library from disk");
            }
            Ok(_) => {}
            Err(e) => tracing::warn!("book library: {e:#}"),
        }
        state.tasks.trigger("book_match");
    }
    // New music in the catalog: into the library now (quick, local), then linked with
    // MusicBrainz in the background.
    if r.catalogued > 0 || has_new_music(state).await {
        match crate::music_scan::build_local(state).await {
            Ok((albums, files)) if files > 0 => tracing::info!("music: {albums} albums ({files} files) added to the library from disk"),
            Ok(_) => {}
            Err(e) => tracing::warn!("music library: {e:#}"),
        }
        state.tasks.trigger("music_match");
    }
    let msg = r.summary();
    r.unmatched.sort_by_key(|u| u.name.to_lowercase());
    *LAST_UNMATCHED.lock().unwrap() = r.unmatched;
    if r.added + r.found + r.missing + r.removed + r.catalogued + r.book_files > 0 {
        tracing::info!("library scan: {msg}");
    }
    Ok(msg)
}

async fn has_new_books(state: &AppState) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM book_files WHERE status = 'new'").fetch_one(&state.db).await.is_ok_and(|n| n > 0)
}

async fn has_new_music(state: &AppState) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM music_files WHERE status = 'new'").fetch_one(&state.db).await.is_ok_and(|n| n > 0)
}

// ------------------------------------------------------------------ disk

#[derive(Debug, Clone)]
pub(crate) struct DirEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Debug, Clone)]
struct Video {
    path: PathBuf,
    size: u64,
}

pub(crate) fn skip_name(name: &str) -> bool {
    name.starts_with('.') || name.starts_with('@') || name.starts_with("#recycle") || name.eq_ignore_ascii_case("lost+found")
}

/// Plex's folders for a title's extras ("Featurettes/Bourne Orientation.mkv"): never the title itself.
const EXTRAS_DIRS: &[&str] =
    &["behind the scenes", "deleted scenes", "featurettes", "interviews", "scenes", "shorts", "trailers", "other", "extras", "bonus", "bonus features"];
/// Plex's name endings for extras next to the video ("Alien-featurette.mkv").
const EXTRAS_SUFFIXES: &[&str] = &["-behindthescenes", "-deleted", "-featurette", "-interview", "-scene", "-short", "-trailer", "-other"];

pub(crate) fn is_extras_dir(name: &str) -> bool {
    EXTRAS_DIRS.contains(&name.to_lowercase().as_str())
}

/// Is this video an extra: in an extras folder below `title_dir`, or named like one.
pub(crate) fn is_extra(title_dir: &str, video: &str) -> bool {
    let rel = video.strip_prefix(title_dir).unwrap_or(video);
    let p = Path::new(rel);
    let in_dir = p.parent().is_some_and(|d| d.components().any(|c| is_extras_dir(&c.as_os_str().to_string_lossy())));
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    in_dir || EXTRAS_SUFFIXES.iter().any(|x| stem.ends_with(x))
}

pub(crate) async fn list_dir(path: &str) -> anyhow::Result<Vec<DirEntry>> {
    let path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<DirEntry>> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(&path).with_context(|| "cannot read the folder".to_string())? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            if skip_name(&name) {
                continue;
            }
            // Follow symlinks: a folder may link elsewhere on the share.
            let is_dir = std::fs::metadata(e.path()).map(|m| m.is_dir()).unwrap_or(false);
            out.push(DirEntry { name, path: e.path(), is_dir });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    })
    .await?
}

/// Video files under `dir` (up to `depth` levels), without samples, trailers and extras.
async fn videos_in(dir: &Path, depth: usize) -> Vec<Video> {
    videos_under(dir, depth, false).await
}

/// Video files under `dir` (up to `depth` levels), without samples; with what looks like an extra
/// when `all` (in a folder of videos that aren't on TMDB, "Scenes/…" is the videos themselves).
async fn videos_under(dir: &Path, depth: usize, all: bool) -> Vec<Video> {
    let dir = dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        fn walk(dir: &Path, depth: usize, all: bool, out: &mut Vec<Video>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if skip_name(&name) {
                    continue;
                }
                let p = e.path();
                let Ok(meta) = std::fs::metadata(&p) else { continue };
                if meta.is_dir() {
                    if depth > 0 && (all || !is_extras_dir(&name)) {
                        walk(&p, depth - 1, all, out);
                    }
                } else if is_video(&p) {
                    let lower = name.to_lowercase();
                    let extra = lower.contains("sample") || lower.contains("trailer");
                    let plex_extra = EXTRAS_SUFFIXES.iter().any(|x| p.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase().ends_with(x)));
                    if !(extra && meta.len() < SAMPLE_MAX) && (all || !plex_extra) {
                        out.push(Video { path: p, size: meta.len() });
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(&dir, depth, all, &mut out);
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    })
    .await
    .unwrap_or_default()
}

/// Is `p` really gone? Only when the system says it doesn't exist. Any other error (a stale NFS
/// handle, a timeout, a share that's half there) means "can't tell", and the library keeps it:
/// treating those as gone once dropped the files of hundreds of titles while a share hiccuped.
pub(crate) async fn gone(p: &str) -> bool {
    match tokio::fs::metadata(p).await {
        Ok(_) => false,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            tracing::warn!("can't tell whether {p} is still there ({e}); keeping it");
            false
        }
    }
}

/// Is the root folder still there and not empty? Checked again right before forgetting files,
/// in case the share dropped out during the scan.
pub(crate) async fn root_ok(root: &RootFolder) -> bool {
    list_dir(&root.path).await.is_ok_and(|e| !e.is_empty())
}

pub(crate) fn norm(p: &str) -> String {
    p.trim_end_matches('/').to_string()
}

pub(crate) fn under(path: &str, root: &str) -> bool {
    let root = norm(root);
    path.strip_prefix(&root).is_some_and(|rest| rest.starts_with('/'))
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Quality from the file name, or else from its folder's name.
fn quality_of(p: &Path) -> Quality {
    let q = parser::parse(&file_name(p)).quality;
    if q.id != "unknown" {
        return q;
    }
    p.parent().map(|d| parser::parse(&file_name(d)).quality).unwrap_or(quality::UNKNOWN)
}

fn log_found(media_type: &'static str, movie_id: Option<i64>, series_id: Option<i64>, title: String, message: String) -> history::Entry<'static> {
    history::Entry { event: "found", media_type: Some(media_type), movie_id, series_id, episode_id: None, title, message }
}

// ------------------------------------------------------------------ names → TMDB

#[derive(Debug, PartialEq)]
struct Guess {
    title: String,
    year: Option<i64>,
    tmdb_id: Option<i64>,
}

static TMDB_TAG: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)[\[{(]\s*tmdb(?:id)?\s*[-=: ]\s*(\d+)\s*[\]})]").unwrap());
static OTHER_TAG: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)[\[{(]\s*(?:imdb|tvdb)(?:id)?\s*[-=: ][^\]})]*[\]})]").unwrap());
static PLEX_STYLE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(.+?)\s*\(((?:19|20)\d{2})\)").unwrap());
/// Edition and version words that are not part of the title.
static EDITION: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\b(?:extended(?: (?:cut|edition))?|unrated|uncut|remastered|imax|theatrical(?: cut)?|director'?s'? ?cut|dc|special edition|super duper cut|upscaled|repack|v\d)\b").unwrap()
});
static BARE_YEAR: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b(?:19|20)\d{2}\b").unwrap());
/// Empty brackets, and country tags that tell remakes apart ("(US)") but aren't in TMDB's title.
static EMPTY_PARENS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\(\s*(?:us|uk|au|ca|nz)?\s*\)|\[\s*\]").unwrap());

/// A title without edition words and the separators they leave behind.
fn tidy(title: &str) -> String {
    let t = EDITION.replace_all(title, " ");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    t.trim_matches(|c: char| c == '-' || c == '.' || c == '_' || c == ',' || c.is_whitespace()).to_string()
}

/// Read a title, year and maybe a TMDB id out of a folder or file name.
fn identify(name: &str) -> Guess {
    let tmdb_id = TMDB_TAG.captures(name).and_then(|c| c[1].parse().ok());
    let without_ids = TMDB_TAG.replace_all(name, "").into_owned();
    let without_ids = OTHER_TAG.replace_all(&without_ids, "").into_owned();
    let rest = EMPTY_PARENS.replace_all(&without_ids, "").trim().to_string();
    if let Some(c) = PLEX_STYLE.captures(&rest) {
        return Guess { title: tidy(&c[1]), year: c[2].parse().ok(), tmdb_id };
    }
    // "Title 2009 (1080p …)", "Title.2009.1080p…": the first plausible year after some title.
    let latest = chrono::Datelike::year(&chrono::Utc::now()) as i64 + 2;
    for m in BARE_YEAR.find_iter(&rest) {
        let year: i64 = m.as_str().parse().unwrap_or(0);
        let title = tidy(&rest[..m.start()].replace(['.', '_'], " "));
        if year <= latest && !title.is_empty() {
            return Guess { title, year: Some(year), tmdb_id };
        }
    }
    let p = parser::parse(&rest);
    let title = if p.title.trim().is_empty() { rest.clone() } else { p.title.clone() };
    Guess { title: tidy(&title), year: p.year.map(i64::from), tmdb_id }
}

/// Titles to try on TMDB, best first: the whole title, then each side of a " - "
/// ("Sinbad the Sailor - Fantasy", "Star Wars Episode VII - The Force Awakens").
fn candidates(g: &Guess) -> Vec<Guess> {
    let mut out = vec![Guess { title: g.title.clone(), year: g.year, tmdb_id: None }];
    if g.year.is_some()
        && let Some((left, right)) = g.title.split_once(" - ")
    {
        for part in [left, right] {
            let part = tidy(part);
            if part.len() >= 3 && !out.iter().any(|c| c.title == part) {
                out.push(Guess { title: part, year: g.year, tmdb_id: None });
            }
        }
    }
    out
}

/// The search result that is clearly this title, if one is.
fn pick(results: &[SearchItem], g: &Guess, year_slack: i64) -> Option<i64> {
    let want = parser::clean_title(&g.title);
    let year_ok = |r: &SearchItem| match g.year {
        None => true,
        Some(y) => tmdb::year_of(&r.release_date).is_some_and(|ry| (ry - y).abs() <= year_slack),
    };
    let same_title = |r: &SearchItem| [&r.title, &r.original_title].iter().any(|t| t.as_deref().is_some_and(|t| parser::clean_title(t) == want));
    // Of the results with this exact title, the one closest to the year (remakes share titles).
    let distance = |r: &SearchItem| match (g.year, tmdb::year_of(&r.release_date)) {
        (Some(y), Some(ry)) => (ry - y).abs(),
        _ => 0,
    };
    if let Some(r) = results.iter().filter(|r| same_title(r) && year_ok(r)).min_by_key(|r| distance(r)) {
        return Some(r.id);
    }
    // A folder named in another language: trust TMDB's top hit when the year agrees exactly.
    // Not when the hit's title holds every word of ours: then it's a longer title about the same
    // thing ("James Bond Spectre" → "James Bond's Spectre with Jonathan Ross", a TV special).
    match (results.first(), g.year) {
        (Some(r), Some(y)) if tmdb::year_of(&r.release_date) == Some(y) && !extends(r.title.as_deref().unwrap_or(""), &g.title) => Some(r.id),
        _ => None,
    }
}

/// Every word of `ours` is in `theirs`.
fn extends(theirs: &str, ours: &str) -> bool {
    let words = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<HashSet<_>>();
    let (theirs, ours) = (words(theirs), words(ours));
    !ours.is_empty() && ours.is_subset(&theirs)
}

async fn find_on_tmdb(state: &AppState, g: &Guess, media_type: &str) -> anyhow::Result<Option<i64>> {
    if let Some(id) = g.tmdb_id {
        return Ok(Some(id));
    }
    if g.title.is_empty() {
        return Ok(None);
    }
    let tmdb = state.tmdb().await;
    let search = |title: String, year| {
        let tmdb = tmdb.clone();
        let media_type = media_type.to_string();
        async move { if media_type == "movie" { tmdb.search_movie(&title, year).await } else { tmdb.search_tv(&title, year).await } }
    };
    for (i, c) in candidates(g).iter().enumerate() {
        if c.year.is_some()
            && let Some(id) = pick(&search(c.title.clone(), c.year).await?, c, 0)
        {
            return Ok(Some(id));
        }
        // Years in folder names are often off: festival or home-country premiere vs. TMDB's
        // release date (The Evil Dead: 1981 vs. 1983). Only for the whole title: half a title
        // needs the exact year to be trusted.
        if i == 0
            && let Some(id) = pick(&search(c.title.clone(), None).await?, c, 2)
        {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Skip a folder that recently failed to match; returns the remembered reason.
pub(crate) fn recently_unmatched(path: &str) -> Option<(String, Option<i64>)> {
    let map = UNMATCHED.lock().unwrap();
    map.get(path).filter(|(at, ..)| at.elapsed() < RETRY_UNMATCHED).map(|(_, why, dup)| (why.clone(), *dup))
}

pub(crate) fn remember_unmatched(path: &str, why: String, duplicate_of: Option<i64>) {
    UNMATCHED.lock().unwrap().insert(path.to_string(), (Instant::now(), why, duplicate_of));
}

/// The first video profile (music profiles can't hold movies or series).
async fn default_profile(state: &AppState) -> anyhow::Result<i64> {
    let profiles = library::profiles(&state.db).await.map_err(|e| anyhow!("{e}"))?;
    profiles.iter().find(|p| p.kind == "video").map(|p| p.id).ok_or_else(|| anyhow!("create a quality profile first"))
}

// ------------------------------------------------------------------ removing what's gone

/// An entry the scan added whose folder and files are gone, which nobody requested and nothing
/// is downloading for, is removed from the library: it was only there because it was on disk.
/// Entries added by hand or by a request, or that someone has since changed or searched for
/// (see `library::adopt`), are kept and simply show as missing.
#[allow(clippy::too_many_arguments)]
async fn forget_if_gone(
    state: &AppState,
    root: &RootFolder,
    media_type: &str,
    id: i64,
    tmdb_id: Option<i64>,
    title: &str,
    path: &str,
    files: &[&str],
) -> anyhow::Result<bool> {
    if !gone(path).await {
        return Ok(false);
    }
    for f in files {
        if !gone(f).await {
            return Ok(false);
        }
    }
    let requested: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM requests WHERE media_type = ? AND tmdb_id = ? AND status IN ('pending','approved','available')")
            .bind(media_type)
            .bind(tmdb_id)
            .fetch_one(&state.db)
            .await?;
    let column = if media_type == "movie" { "movie_id" } else { "series_id" };
    let downloading: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM downloads WHERE {column} = ? AND status IN ('queued','downloading','importing')"))
        .bind(id)
        .fetch_one(&state.db)
        .await?;
    // Last: is the share still there? A share that dropped out must not empty the library.
    if requested > 0 || downloading > 0 || !root_ok(root).await {
        return Ok(false);
    }
    let table = if media_type == "movie" { "movies" } else { "series" };
    sqlx::query(&format!("DELETE FROM {table} WHERE id = ?")).bind(id).execute(&state.db).await?;
    history::add(
        &state.db,
        history::Entry {
            event: "deleted",
            media_type: Some(if media_type == "movie" { "movie" } else { "tv" }),
            movie_id: None,
            series_id: None,
            episode_id: None,
            title: title.to_string(),
            message: format!("{path} was deleted from disk and nobody requested it"),
        },
    )
    .await;
    Ok(true)
}

// ------------------------------------------------------------------ movies

async fn scan_movies(state: &AppState, root: &RootFolder, entries: &[DirEntry], add_new: bool, r: &mut Report) -> anyhow::Result<()> {
    let all: Vec<MovieRow> = sqlx::query_as("SELECT * FROM movies").fetch_all(&state.db).await?;
    let mine: Vec<&MovieRow> = all.iter().filter(|m| m.root_folder_id == root.id || under(&m.path, &root.path)).collect();
    if entries.is_empty() && mine.iter().any(|m| m.file_path.is_some()) {
        r.problems.push(format!("{} is empty: is the share mounted?", root.path));
        return Ok(());
    }
    for m in &mine {
        let files: Vec<&str> = m.file_path.as_deref().into_iter().collect();
        if m.source == "scan" && forget_if_gone(state, root, "movie", m.id, m.tmdb_id, &m.display(), &m.path, &files).await? {
            r.removed += 1;
            continue;
        }
        check_movie(state, root, m, r).await?;
    }
    if !add_new {
        return Ok(());
    }
    let known_dirs: HashSet<String> = all.iter().map(|m| norm(&m.path)).collect();
    let known_files: HashSet<&str> = all.iter().filter_map(|m| m.file_path.as_deref()).collect();
    // Folders here holding videos that aren't on TMDB: new videos in them are added the same way.
    let local_dirs: HashSet<String> =
        all.iter().filter(|m| m.tmdb_id.is_none()).filter_map(|m| m.file_path.as_deref()).filter_map(|f| top_entry(&root.path, f)).collect();
    for e in entries {
        let key = e.path.to_string_lossy().into_owned();
        if known_dirs.contains(&norm(&key)) || known_files.contains(key.as_str()) || (!e.is_dir && !is_video(&e.path)) {
            continue;
        }
        if e.is_dir && local_dirs.contains(&norm(&key)) {
            match add_local(state, root, e, &known_files).await {
                Ok(n) => r.added += n,
                Err(err) => r.problems.push(format!("{key} ({err:#})")),
            }
            continue;
        }
        if let Some((why, duplicate_of)) = recently_unmatched(&key) {
            r.unmatched.push(Unmatched { path: key, name: e.name.clone(), media_type: "movie".into(), reason: why, duplicate_of });
            continue;
        }
        match add_movie_from_disk(state, root, e, &known_files).await {
            Ok(n) => r.added += n,
            Err(err) => {
                let why = format!("{err:#}");
                let duplicate_of = err.downcast_ref::<AnotherCopy>().map(|c| c.id);
                remember_unmatched(&key, why.clone(), duplicate_of);
                r.unmatched.push(Unmatched { path: key, name: e.name.clone(), media_type: "movie".into(), reason: why, duplicate_of });
            }
        }
    }
    Ok(())
}

async fn check_movie(state: &AppState, root: &RootFolder, m: &MovieRow, r: &mut Report) -> anyhow::Result<()> {
    let mut has_file = m.file_path.is_some();
    if let Some(fp) = &m.file_path
        && gone(fp).await
        && root_ok(root).await
    {
        sqlx::query("UPDATE movies SET file_path = NULL, file_size = NULL, file_quality = NULL, file_imported_at = NULL WHERE id = ?")
            .bind(m.id)
            .execute(&state.db)
            .await?;
        history::add(
            &state.db,
            history::Entry {
                event: "missing",
                media_type: Some("movie"),
                movie_id: Some(m.id),
                series_id: None,
                episode_id: None,
                title: m.display(),
                message: format!("{fp} is gone from disk"),
            },
        )
        .await;
        r.missing += 1;
        has_file = false;
        requests::refresh_availability(state, "movie", m.tmdb_id).await;
    }
    // An extra picked as the movie's file (older scans did, when the real file was out of
    // sight for a moment): pick again, if there's a real video.
    if has_file
        && let Some(fp) = &m.file_path
        && is_extra(&m.path, fp)
        && let Some(best) = videos_in(Path::new(&m.path), MOVIE_DEPTH).await.into_iter().max_by_key(|v| v.size)
    {
        history::add(
            &state.db,
            history::Entry {
                event: "missing",
                media_type: Some("movie"),
                movie_id: Some(m.id),
                series_id: None,
                episode_id: None,
                title: m.display(),
                message: format!("{fp} is an extra, not the movie"),
            },
        )
        .await;
        attach_movie(state, m, &best).await?;
        r.found += 1;
        return Ok(());
    }
    if !has_file && let Some(best) = videos_in(Path::new(&m.path), MOVIE_DEPTH).await.into_iter().max_by_key(|v| v.size) {
        attach_movie(state, m, &best).await?;
        r.found += 1;
    }
    Ok(())
}

async fn attach_movie(state: &AppState, m: &MovieRow, v: &Video) -> anyhow::Result<()> {
    let q = quality_of(&v.path);
    let path = v.path.to_string_lossy().into_owned();
    sqlx::query("UPDATE movies SET file_path = ?, file_size = ?, file_quality = ?, file_imported_at = ? WHERE id = ?")
        .bind(&path)
        .bind(v.size as i64)
        .bind(q.id)
        .bind(db::now())
        .bind(m.id)
        .execute(&state.db)
        .await?;
    history::add(&state.db, log_found("movie", Some(m.id), None, m.display(), format!("{path} ({})", q.name))).await;
    requests::refresh_availability(state, "movie", m.tmdb_id).await;
    Ok(())
}

/// The names to identify a movie by, best first. A video file named "Title (Year)" wins over its
/// folder: folders are often named before release ("Spider-Man 4 ()") or reused for another
/// movie, while the file is what Radarr (or Blofish) last renamed. Plex goes by the file too.
fn movie_guesses(folder: &str, video: &Path) -> Vec<Guess> {
    let from_folder = identify(folder);
    let stem = video.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let from_file = identify(&stem);
    let mut out = Vec::new();
    if from_file.year.is_some() || from_file.tmdb_id.is_some() {
        out.push(from_file);
    }
    if !out.iter().any(|g| g.title == from_folder.title && g.year == from_folder.year) {
        out.push(from_folder);
    }
    out
}

async fn match_movie(state: &AppState, folder: &str, video: &Path) -> anyhow::Result<Option<i64>> {
    for g in movie_guesses(folder, video) {
        if let Some(id) = find_on_tmdb(state, &g, "movie").await? {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// How many movies it added: none when there are no video files; one for a movie on TMDB; each
/// video when they aren't on TMDB. Err: could not be added.
async fn add_movie_from_disk(state: &AppState, root: &RootFolder, e: &DirEntry, known: &HashSet<&str>) -> anyhow::Result<usize> {
    let (name, best) = if e.is_dir {
        let Some(best) = videos_in(&e.path, MOVIE_DEPTH).await.into_iter().max_by_key(|v| v.size) else {
            // (Only extras-looking videos, e.g. "Scenes/…": those may be videos not on TMDB.)
            return add_local(state, root, e, known).await;
        };
        (e.name.clone(), best)
    } else {
        let size = tokio::fs::metadata(&e.path).await.map(|m| m.len()).unwrap_or(0);
        let stem = e.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        (stem, Video { path: e.path.clone(), size })
    };
    // (A failed search is an error, tried again later; only "not on TMDB" adds it as it is.)
    let Some(tmdb_id) = match_movie(state, &name, &best.path).await? else { return add_local(state, root, e, known).await };
    if let Some((id, path)) =
        sqlx::query_as::<_, (i64, String)>("SELECT id, path FROM movies WHERE tmdb_id = ?").bind(tmdb_id).fetch_optional(&state.db).await?
    {
        return Err(AnotherCopy { what: "movie", id, path }.into());
    }
    let opts = AddOptions {
        tmdb_id,
        quality_profile_id: default_profile(state).await?,
        root_folder_id: root.id,
        // Already on disk: don't go looking for upgrades unless asked to.
        monitored: false,
        // A loose file gets a folder of its own when it is next replaced.
        path: e.is_dir.then(|| e.path.to_string_lossy().into_owned()),
    };
    let m = library::add_movie(state, &opts).await.map_err(|e| anyhow!("{e}"))?;
    library::set_source(&state.db, "movie", m.id, "scan").await.map_err(|e| anyhow!("{e}"))?;
    attach_movie(state, &m, &best).await?;
    Ok(1)
}

/// The folder or file directly in `root` that `file` is in (or is), normalised.
fn top_entry(root: &str, file: &str) -> Option<String> {
    let first = Path::new(file).strip_prefix(root).ok()?.components().next()?;
    Some(norm(&Path::new(root).join(first).to_string_lossy()))
}

/// Videos that aren't on TMDB, added as they are (named after their file, or after their folder
/// when it holds just the one; a frame from the video is the poster): a loose file, or each video
/// in a folder that isn't in the library yet. Unmonitored: there's nothing to search for.
async fn add_local(state: &AppState, root: &RootFolder, e: &DirEntry, known: &HashSet<&str>) -> anyhow::Result<usize> {
    let videos = if e.is_dir {
        videos_under(&e.path, LOCAL_DEPTH, true).await
    } else {
        let size = tokio::fs::metadata(&e.path).await.map(|m| m.len()).unwrap_or(0);
        vec![Video { path: e.path.clone(), size }]
    };
    let one_in_folder = e.is_dir && videos.len() == 1;
    let profile = default_profile(state).await?;
    let mut added = 0;
    for v in videos.iter().filter(|v| !known.contains(v.path.to_string_lossy().as_ref())) {
        let name = if one_in_folder { e.name.clone() } else { v.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() };
        let g = identify(&name);
        let title = if g.title.is_empty() { name.trim().to_string() } else { g.title };
        let path = v.path.to_string_lossy().into_owned();
        let id = sqlx::query(
            "INSERT INTO movies (tmdb_id, title, year, overview, monitored, quality_profile_id, root_folder_id, path, added_at, source)
             VALUES (NULL, ?, ?, '', 0, ?, ?, ?, ?, 'scan')",
        )
        .bind(&title)
        .bind(g.year)
        .bind(profile)
        .bind(root.id)
        .bind(&path)
        .bind(db::now())
        .execute(&state.db)
        .await?
        .last_insert_rowid();
        // Its picture: a frame from the video (images::frame), made when it's first shown.
        let frame = format!("/api/movies/{id}/frame");
        sqlx::query("UPDATE movies SET poster_url = ?, backdrop_url = ? WHERE id = ?").bind(&frame).bind(&frame).bind(id).execute(&state.db).await?;
        let m = library::movie_row(&state.db, id).await.map_err(|e| anyhow!("{e}"))?;
        attach_movie(state, &m, v).await?;
        added += 1;
    }
    Ok(added)
}

// ------------------------------------------------------------------ series

async fn scan_series(state: &AppState, root: &RootFolder, entries: &[DirEntry], add_new: bool, r: &mut Report) -> anyhow::Result<()> {
    let all: Vec<SeriesRow> = sqlx::query_as("SELECT * FROM series").fetch_all(&state.db).await?;
    let mine: Vec<&SeriesRow> = all.iter().filter(|s| s.root_folder_id == root.id || under(&s.path, &root.path)).collect();
    if entries.is_empty() && !mine.is_empty() {
        let files: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM episodes e JOIN series s ON s.id = e.series_id WHERE s.root_folder_id = ? AND e.file_path IS NOT NULL")
                .bind(root.id)
                .fetch_one(&state.db)
                .await?;
        if files > 0 {
            r.problems.push(format!("{} is empty: is the share mounted?", root.path));
            return Ok(());
        }
    }
    for s in &mine {
        if s.source == "scan" {
            let files: Vec<String> = sqlx::query_scalar("SELECT DISTINCT file_path FROM episodes WHERE series_id = ? AND file_path IS NOT NULL")
                .bind(s.id)
                .fetch_all(&state.db)
                .await?;
            let files: Vec<&str> = files.iter().map(String::as_str).collect();
            if forget_if_gone(state, root, "tv", s.id, Some(s.tmdb_id), &s.title, &s.path, &files).await? {
                r.removed += 1;
                continue;
            }
        }
        sync_series(state, root, s, r).await?;
    }
    if !add_new {
        return Ok(());
    }
    let known_dirs: HashSet<String> = all.iter().map(|s| norm(&s.path)).collect();
    for e in entries.iter().filter(|e| e.is_dir) {
        let key = e.path.to_string_lossy().into_owned();
        if known_dirs.contains(&norm(&key)) {
            continue;
        }
        if let Some((why, duplicate_of)) = recently_unmatched(&key) {
            r.unmatched.push(Unmatched { path: key, name: e.name.clone(), media_type: "tv".into(), reason: why, duplicate_of });
            continue;
        }
        match add_series_from_disk(state, root, e, r).await {
            Ok(true) => r.added += 1,
            Ok(false) => {}
            Err(err) => {
                let why = format!("{err:#}");
                let duplicate_of = err.downcast_ref::<AnotherCopy>().map(|c| c.id);
                remember_unmatched(&key, why.clone(), duplicate_of);
                r.unmatched.push(Unmatched { path: key, name: e.name.clone(), media_type: "tv".into(), reason: why, duplicate_of });
            }
        }
    }
    Ok(())
}

async fn add_series_from_disk(state: &AppState, root: &RootFolder, e: &DirEntry, r: &mut Report) -> anyhow::Result<bool> {
    let videos = videos_in(&e.path, SERIES_DEPTH).await;
    if !videos.iter().any(|v| parser::parse(&file_name(&v.path)).season.is_some()) {
        return Ok(false);
    }
    let guess = identify(&e.name);
    let tmdb_id = find_on_tmdb(state, &guess, "tv").await?.ok_or_else(|| anyhow!("no match on TMDB"))?;
    if let Some((id, path)) =
        sqlx::query_as::<_, (i64, String)>("SELECT id, path FROM series WHERE tmdb_id = ?").bind(tmdb_id).fetch_optional(&state.db).await?
    {
        return Err(AnotherCopy { what: "series", id, path }.into());
    }
    let opts = AddSeriesOptions {
        base: AddOptions {
            tmdb_id,
            quality_profile_id: default_profile(state).await?,
            root_folder_id: root.id,
            monitored: true,
            path: Some(e.path.to_string_lossy().into_owned()),
        },
        // Get new episodes as they air; don't backfill or upgrade what's already there.
        monitor: MonitorMode::Future,
        seasons: vec![],
    };
    let s = library::add_series(state, &opts).await.map_err(|e| anyhow!("{e}"))?;
    library::set_source(&state.db, "tv", s.id, "scan").await.map_err(|e| anyhow!("{e}"))?;
    sync_series(state, root, &s, r).await?;
    Ok(true)
}

/// Episode numbers in a file name: "S01E02", "1x02", or "E02" inside a "Season 1" folder.
fn episode_of(path: &Path) -> Option<(i64, Vec<i64>)> {
    static SEASON_DIR: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^(?:season|series|s)[ ._-]*(\d{1,3})$").unwrap());
    static BARE_EP: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)(?:^|[ ._-])e(?:p(?:isode)?)?[ ._-]?(\d{1,3})(?:[ ._-]|$)").unwrap());
    let name = file_name(path);
    let p = parser::parse(&name);
    if let Some(season) = p.season
        && !p.episodes.is_empty()
    {
        return Some((season as i64, p.episodes.iter().map(|&e| e as i64).collect()));
    }
    let dir = path.parent().map(file_name).unwrap_or_default();
    let season = if dir.eq_ignore_ascii_case("specials") { Some(0) } else { SEASON_DIR.captures(&dir).and_then(|c| c[1].parse().ok()) }?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ep = BARE_EP.captures(&stem).and_then(|c| c[1].parse().ok())?;
    Some((season, vec![ep]))
}

async fn sync_series(state: &AppState, root: &RootFolder, s: &SeriesRow, r: &mut Report) -> anyhow::Result<()> {
    let mut eps: Vec<EpisodeRow> = library::episodes(&state.db, s.id).await?;
    let mut changed = false;

    // Files that are gone. Several episodes can share one file (multi-episode files).
    let mut is_gone: HashMap<String, bool> = HashMap::new();
    for e in &eps {
        if let Some(fp) = &e.file_path
            && !is_gone.contains_key(fp)
        {
            is_gone.insert(fp.clone(), gone(fp).await);
        }
    }
    let gone_eps: Vec<i64> = eps.iter().filter(|e| e.file_path.as_ref().is_some_and(|f| is_gone[f])).map(|e| e.id).collect();
    if !gone_eps.is_empty() && root_ok(root).await {
        for id in &gone_eps {
            sqlx::query("UPDATE episodes SET file_path = NULL, file_size = NULL, file_quality = NULL, file_imported_at = NULL WHERE id = ?")
                .bind(id)
                .execute(&state.db)
                .await?;
        }
        for e in eps.iter_mut().filter(|e| gone_eps.contains(&e.id)) {
            e.file_path = None;
        }
        history::add(
            &state.db,
            history::Entry {
                event: "missing",
                media_type: Some("tv"),
                movie_id: None,
                series_id: Some(s.id),
                episode_id: (gone_eps.len() == 1).then_some(gone_eps[0]),
                title: s.title.clone(),
                message: format!("{} episode file(s) are gone from disk", gone_eps.len()),
            },
        )
        .await;
        r.missing += gone_eps.len();
        changed = true;
    }

    // Files on disk the database doesn't know.
    let known: HashSet<String> = eps.iter().filter_map(|e| e.file_path.clone()).collect();
    let mut found = Vec::new();
    for v in videos_in(Path::new(&s.path), SERIES_DEPTH).await {
        let path = v.path.to_string_lossy().into_owned();
        if known.contains(&path) {
            continue;
        }
        // Anime files named by absolute number ("Show - 1071.mkv") when nothing else fits.
        let anime = || {
            let p = parser::parse(&file_name(&v.path));
            library::map_absolute(&eps, &p.absolute).map(|(s, e)| (s as i64, e.into_iter().map(i64::from).collect::<Vec<_>>()))
        };
        let Some((season, numbers)) = episode_of(&v.path).or_else(anime) else { continue };
        let q = quality_of(&v.path);
        for e in eps.iter_mut().filter(|e| e.season == season && numbers.contains(&e.episode) && e.file_path.is_none()) {
            sqlx::query("UPDATE episodes SET file_path = ?, file_size = ?, file_quality = ?, file_imported_at = ? WHERE id = ?")
                .bind(&path)
                .bind(v.size as i64)
                .bind(q.id)
                .bind(db::now())
                .bind(e.id)
                .execute(&state.db)
                .await?;
            e.file_path = Some(path.clone());
            found.push(e.code());
        }
    }
    if !found.is_empty() {
        let shown = if found.len() > 6 { format!("{} … {}", found[..3].join(", "), found[found.len() - 1]) } else { found.join(", ") };
        history::add(&state.db, log_found("tv", None, Some(s.id), s.title.clone(), format!("{} episode file(s): {shown}", found.len()))).await;
        r.found += found.len();
        changed = true;
    }
    if changed {
        requests::refresh_availability(state, "tv", s.tmdb_id).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extras() {
        let d = "/m/The Bourne Identity (2002)";
        assert!(is_extra(d, "/m/The Bourne Identity (2002)/Featurettes/Bourne Orientation.mkv"));
        assert!(is_extra(d, "/m/The Bourne Identity (2002)/Behind The Scenes/x.mkv"));
        assert!(is_extra(d, "/m/The Bourne Identity (2002)/Alien-featurette.mkv"));
        assert!(!is_extra(d, "/m/The Bourne Identity (2002)/The Bourne Identity (2002) Bluray-2160p.mkv"));
        assert!(!is_extra("/m/Other People (2016)", "/m/Other People (2016)/Other People (2016).mkv"));
    }

    fn item(id: i64, title: &str, date: &str) -> SearchItem {
        serde_json::from_value(serde_json::json!({ "id": id, "title": title, "release_date": date })).unwrap()
    }

    #[test]
    fn reads_folder_names() {
        assert_eq!(identify("The Matrix (1999)"), Guess { title: "The Matrix".into(), year: Some(1999), tmdb_id: None });
        assert_eq!(identify("1917 (2019)"), Guess { title: "1917".into(), year: Some(2019), tmdb_id: None });
        assert_eq!(identify("Blade Runner 2049 (2017) {tmdb-335984}"), Guess { title: "Blade Runner 2049".into(), year: Some(2017), tmdb_id: Some(335984) });
        assert_eq!(identify("Alien (1979) [imdbid-tt0078748] [tmdbid-348]").tmdb_id, Some(348));
        assert_eq!(identify("Alien (1979) [imdbid-tt0078748]").title, "Alien");
        let g = identify("The.Matrix.1999.1080p.BluRay.x264-GRP");
        assert_eq!((g.title.as_str(), g.year), ("The Matrix", Some(1999)));
        assert_eq!(identify("Breaking Bad"), Guess { title: "Breaking Bad".into(), year: None, tmdb_id: None });
        let t = |n: &str| {
            let g = identify(n);
            (g.title, g.year)
        };
        assert_eq!(t("Alien EXTENDED (1979) 2160p H265 10 bit ita eng AC3 5.1 sub ita eng Licdom"), ("Alien".into(), Some(1979)));
        assert_eq!(t("Inception - Directors Cut (2010)"), ("Inception".into(), Some(2010)));
        assert_eq!(t("Interstellar IMAX (2014) 2160p"), ("Interstellar".into(), Some(2014)));
        assert_eq!(t("Spider-Man Across the Spider-Verse v2 (2023)"), ("Spider-Man Across the Spider-Verse".into(), Some(2023)));
        assert_eq!(t("28 Years Later Part 2- The Bone Temple ()"), ("28 Years Later Part 2- The Bone Temple".into(), None));
        assert_eq!(t("Stargate (1994) DIRECTORS CUT 1080p BluRay"), ("Stargate".into(), Some(1994)));
        assert_eq!(t("Zombieland 2009  (1080p x265 q22 S78 Joy)"), ("Zombieland".into(), Some(2009)));
        assert_eq!(t("Whose Line Is It Anyway! (US)"), ("Whose Line Is It Anyway!".into(), None));
        assert_eq!(t("Blade.Runner.2049.2017.1080p.BluRay"), ("Blade Runner 2049".into(), Some(2017)));
        assert_eq!(t("1917.2019.1080p"), ("1917".into(), Some(2019)));
        assert_eq!(t("Captain America - The Winter Soldier 2014  (2160p x265 10bit S91 Joy)"), ("Captain America - The Winter Soldier".into(), Some(2014)));
        assert_eq!(t("Beverly.Hills.Cop.1984.REMASTERED.1080p.BluRay.H264.AAC-RBG"), ("Beverly Hills Cop".into(), Some(1984)));
        let sinbad = identify("Sinbad The Sailor - Fantasy 1947 Eng Rus Multi Subs [H264-mp4]");
        assert_eq!(sinbad.year, Some(1947));
        assert!(candidates(&sinbad).iter().any(|c| c.title == "Sinbad The Sailor"), "{:?}", candidates(&sinbad));
    }

    #[test]
    fn picks_only_clear_matches() {
        let g = identify("The Matrix (1999)");
        let res = vec![item(1, "The Matrix Reloaded", "2003-05-15"), item(603, "The Matrix", "1999-03-30")];
        assert_eq!(pick(&res, &g, 0), Some(603));
        // Off by a year: only with slack.
        let g = identify("The Matrix (2000)");
        assert_eq!(pick(&res[1..], &g, 0), None);
        assert_eq!(pick(&res[1..], &g, 1), Some(603));
        // No year and a different title: no guess.
        assert_eq!(pick(&[item(5, "Something Else", "2001-01-01")], &identify("Mystery"), 1), None);
        // Same title, several years: the closest one.
        let res = vec![item(10, "Dracula", "2025-07-30"), item(11, "Dracula", "1931-02-12"), item(12, "Dracula", "1992-11-13")];
        assert_eq!(pick(&res, &identify("Dracula (1992)"), 2), Some(12));
        // Top hit of the same year: trusted for another language, not for a longer title on ours.
        let res = vec![item(20, "James Bond's Spectre with Jonathan Ross", "2015-10-25")];
        assert_eq!(pick(&res, &identify("James.Bond.Spectre 2015 1080p BluRay x264 DTS-JYK"), 0), None);
        let res = vec![item(21, "The Intouchables", "2011-11-02")];
        assert_eq!(pick(&res, &identify("Intouchables (2011)"), 0), Some(21));
    }

    #[test]
    fn prefers_the_file_name() {
        let g = movie_guesses("Spider-Man 4 ()", Path::new("/m/Spider-Man 4 ()/Spider-Man- Brand New Day (2026) Remux-2160p.mkv"));
        assert_eq!((g[0].title.as_str(), g[0].year), ("Spider-Man- Brand New Day", Some(2026)));
        assert_eq!(g[1].title, "Spider-Man 4");
        // A file with no year in its name falls back to the folder alone.
        let g = movie_guesses("Heat (1995)", Path::new("/m/Heat (1995)/movie.mkv"));
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].title.as_str(), g[0].year), ("Heat", Some(1995)));
        // Same name on both: asked once.
        assert_eq!(movie_guesses("Heat (1995)", Path::new("/m/Heat (1995)/Heat (1995) Bluray-1080p.mkv")).len(), 1);
    }

    #[test]
    fn finds_episode_numbers() {
        assert_eq!(episode_of(Path::new("/tv/Show/Season 01/Show - S01E02 - Pilot.mkv")), Some((1, vec![2])));
        assert_eq!(episode_of(Path::new("/tv/Show/Season 1/show.1x03.mkv")), Some((1, vec![3])));
        assert_eq!(episode_of(Path::new("/tv/Show/Season 2/Episode 04.mkv")), Some((2, vec![4])));
        assert_eq!(episode_of(Path::new("/tv/Show/Specials/E01.mkv")), Some((0, vec![1])));
        assert_eq!(episode_of(Path::new("/tv/Show/S01E01E02.mkv")), Some((1, vec![1, 2])));
        assert_eq!(episode_of(Path::new("/tv/Show/extras/behind the scenes.mkv")), None);
    }

    #[test]
    fn root_prefix() {
        assert!(under("/media/movies/Alien (1979)", "/media/movies/"));
        assert!(!under("/media/movies2/Alien", "/media/movies"));
    }
}
