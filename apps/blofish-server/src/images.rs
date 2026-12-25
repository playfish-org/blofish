//! Image cache. Pictures from TMDB, the Cover Art Archive, Wikimedia, Audible and OpenLibrary
//! are fetched once by the server and kept under `<config>/cache/images`; the browser then
//! loads them from Blofish, with a long cache lifetime. Grids ask for a width and get a smaller
//! copy, made once and kept next to the original. Covers read from the library's own folders
//! get the same resized copies.
//!
//! Only known image hosts are fetched (and followed through redirects), so the endpoint can't be
//! used to reach anything else. A picture a host doesn't have is remembered for a day.

use anyhow::{anyhow, bail, Context};
use once_cell::sync::{Lazy, OnceCell};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

static DIR: OnceCell<PathBuf> = OnceCell::new();
/// Fetches from image hosts at once.
static FETCHES: Lazy<tokio::sync::Semaphore> = Lazy::new(|| tokio::sync::Semaphore::new(8));
/// One fetch or resize per picture at a time (striped by key).
static LOCKS: Lazy<Vec<tokio::sync::Mutex<()>>> = Lazy::new(|| (0..64).map(|_| tokio::sync::Mutex::new(())).collect());
static HTTP: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .user_agent(concat!("blofish/", env!("CARGO_PKG_VERSION"), " ( self-hosted media manager )"))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(|a| if a.previous().len() < 5 && allowed(a.url()) { a.follow() } else { a.stop() }))
        .build()
        .expect("image http client")
});

/// The widths copies are made in; a request is rounded up to the next one.
pub const WIDTHS: &[u32] = &[100, 200, 300, 500, 800, 1280];
const MISSING_FOR: Duration = Duration::from_secs(24 * 3600);
const KEEP_UNUSED: Duration = Duration::from_secs(60 * 24 * 3600);

pub fn init(config_dir: &Path) {
    let dir = config_dir.join("cache").join("images");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        tracing::warn!("image cache: cannot create {}: {e}", dir.display());
    }
    let _ = DIR.set(dir);
}

fn dir() -> anyhow::Result<&'static Path> {
    DIR.get().map(PathBuf::as_path).ok_or_else(|| anyhow!("image cache not set up"))
}

/// Hosts pictures are fetched from.
pub fn allowed(u: &url::Url) -> bool {
    if !matches!(u.scheme(), "https" | "http") {
        return false;
    }
    let Some(host) = u.host_str() else { return false };
    const EXACT: &[&str] = &["image.tmdb.org", "coverartarchive.org", "covers.openlibrary.org", "thumb.wikimedia.org", "upload.wikimedia.org", "m.media-amazon.com"];
    const SUFFIX: &[&str] = &[".archive.org", ".ssl-images-amazon.com", ".media-amazon.com", ".fanart.tv", ".audnex.us"];
    host == "archive.org" || EXACT.contains(&host) || SUFFIX.iter().any(|s| host.ends_with(s))
}

pub fn key(source: &str) -> String {
    let h = Sha256::digest(source.as_bytes());
    h.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

fn path_for(key: &str, suffix: &str) -> anyhow::Result<PathBuf> {
    Ok(dir()?.join(&key[..2]).join(format!("{key}{suffix}")))
}

pub fn snap(w: u32) -> Option<u32> {
    if w == 0 {
        return None;
    }
    Some(WIDTHS.iter().copied().find(|x| *x >= w).unwrap_or(*WIDTHS.last().unwrap()))
}

pub fn mime(bytes: &[u8]) -> &'static str {
    match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => "image/png",
        Ok(image::ImageFormat::WebP) => "image/webp",
        Ok(image::ImageFormat::Gif) => "image/gif",
        _ => "image/jpeg",
    }
}

/// Mark a file as used now (for clean-up), at most once a day.
fn touch(p: &Path) {
    if let Ok(m) = std::fs::metadata(p)
        && m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(24 * 3600))
        && let Ok(f) = std::fs::File::options().append(true).open(p)
    {
        let _ = f.set_modified(SystemTime::now());
    }
}

async fn write_atomic(p: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = p.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let tmp = p.with_extension("part");
    tokio::fs::write(&tmp, bytes).await?;
    tokio::fs::rename(&tmp, p).await?;
    Ok(())
}

/// A smaller copy: JPEG (PNG when the picture has transparency). None when it's already small.
fn shrink(bytes: &[u8], width: u32) -> anyhow::Result<Option<Vec<u8>>> {
    let img = image::load_from_memory(bytes).context("not an image")?;
    if img.width() <= width {
        return Ok(None);
    }
    let h = ((img.height() as u64 * width as u64) / img.width() as u64).max(1) as u32;
    let small = img.resize_exact(width, h, image::imageops::FilterType::CatmullRom);
    let mut out = std::io::Cursor::new(Vec::new());
    if small.color().has_alpha() {
        small.write_to(&mut out, image::ImageFormat::Png)?;
    } else {
        let rgb = small.to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82).encode_image(&rgb)?;
    }
    Ok(Some(out.into_inner()))
}

/// The picture at `width` (None: as it came), from `original` (fetched or read on a miss).
async fn sized<F, Fut>(key: &str, width: Option<u32>, original: F) -> anyhow::Result<Vec<u8>>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<Vec<u8>>>,
{
    let orig_path = path_for(key, "")?;
    let sized_path = match width {
        Some(w) => path_for(key, &format!("-w{w}"))?,
        None => orig_path.clone(),
    };
    if let Ok(b) = tokio::fs::read(&sized_path).await {
        touch(&sized_path);
        return Ok(b);
    }
    let _guard = LOCKS[usize::from_str_radix(&key[..2], 16).unwrap_or(0) % LOCKS.len()].lock().await;
    // Made while we waited?
    if let Ok(b) = tokio::fs::read(&sized_path).await {
        return Ok(b);
    }
    let orig = match tokio::fs::read(&orig_path).await {
        Ok(b) => b,
        Err(_) => {
            let b = original().await?;
            write_atomic(&orig_path, &b).await?;
            b
        }
    };
    let Some(w) = width else { return Ok(orig) };
    let src = orig.clone();
    let small = tokio::task::spawn_blocking(move || shrink(&src, w)).await??;
    match small {
        Some(out) => {
            write_atomic(&sized_path, &out).await?;
            Ok(out)
        }
        // Already small enough: the copy is a link to the original (no extra space; the next
        // request is a plain read).
        None => {
            if tokio::fs::hard_link(&orig_path, &sized_path).await.is_err() {
                write_atomic(&sized_path, &orig).await?;
            }
            Ok(orig)
        }
    }
}

pub enum Miss {
    /// Not an image host we fetch from.
    NotAllowed,
    /// The host doesn't have it (or didn't answer); remembered for a day.
    NotFound,
}

/// A remote picture, from the cache or fetched now.
pub async fn remote(url: &str, width: Option<u32>) -> Result<Vec<u8>, Miss> {
    let parsed = url::Url::parse(url).map_err(|_| Miss::NotAllowed)?;
    if !allowed(&parsed) {
        return Err(Miss::NotAllowed);
    }
    let k = key(url);
    let missing = path_for(&k, ".missing").map_err(|_| Miss::NotFound)?;
    if let Ok(m) = std::fs::metadata(&missing)
        && m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < MISSING_FOR)
    {
        return Err(Miss::NotFound);
    }
    let r = sized(&k, width, || async {
        let _permit = FETCHES.acquire().await?;
        let resp = HTTP.get(parsed).send().await?;
        if !resp.status().is_success() {
            bail!("{} returned {}", url, resp.status());
        }
        let bytes = resp.bytes().await?.to_vec();
        image::guess_format(&bytes).context("not an image")?;
        Ok(bytes)
    })
    .await;
    match r {
        Ok(b) => Ok(b),
        Err(e) => {
            tracing::debug!("image cache: {url}: {e:#}");
            let _ = write_atomic(&missing, b"").await;
            Err(Miss::NotFound)
        }
    }
}

/// A picture from the library's folders (an album or audiobook cover), resized and cached.
/// The file's size and time are part of the key, so a replaced cover is picked up.
pub async fn local(path: &Path, width: Option<u32>) -> anyhow::Result<Vec<u8>> {
    let Some(w) = width else { return Ok(tokio::fs::read(path).await?) };
    let m = tokio::fs::metadata(path).await?;
    let stamp = m.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    let k = key(&format!("file:{}:{}:{stamp}", path.display(), m.len()));
    let p = path.to_path_buf();
    // Only the resized copy is kept: the original is on disk already.
    let sized_path = path_for(&k, &format!("-w{w}"))?;
    if let Ok(b) = tokio::fs::read(&sized_path).await {
        touch(&sized_path);
        return Ok(b);
    }
    let orig = tokio::fs::read(&p).await?;
    let src = orig.clone();
    let out = tokio::task::spawn_blocking(move || shrink(&src, w)).await??.unwrap_or(orig);
    write_atomic(&sized_path, &out).await?;
    Ok(out)
}

/// The cover picture in a folder: one named cover/folder/front first, else the first by name.
pub fn folder_cover(dir: &Path) -> Option<PathBuf> {
    let mut images: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png")))
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .collect();
    let rank = |p: &PathBuf| {
        let n = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        if n.contains("cover") || n.contains("folder") || n.contains("front") { 0 } else { 1 }
    };
    images.sort_by_key(|p| (rank(p), p.clone()));
    images.into_iter().next()
}

/// The HTTP answer with a cached picture.
pub fn response(bytes: Vec<u8>, max_age: u32) -> axum::response::Response {
    use axum::response::IntoResponse;
    let cache = if max_age >= 86400 * 30 { format!("public, max-age={max_age}, immutable") } else { format!("private, max-age={max_age}") };
    ([(axum::http::header::CONTENT_TYPE, mime(&bytes).to_string()), (axum::http::header::CACHE_CONTROL, cache)], bytes).into_response()
}

/// A folder's cover at `width`, for `/api/albums/{id}/cover` and `/api/books/{id}/cover`.
pub async fn folder_cover_response(dir: PathBuf, width: Option<u32>) -> crate::error::AppResult<axum::response::Response> {
    use crate::error::AppError;
    let path = tokio::task::spawn_blocking(move || if dir.is_dir() { folder_cover(&dir) } else { None }).await.map_err(|e| AppError::Internal(e.into()))?.ok_or(AppError::NotFound)?;
    let bytes = local(&path, width.and_then(snap)).await.map_err(|_| AppError::NotFound)?;
    Ok(response(bytes, 86400))
}

#[derive(serde::Deserialize)]
pub struct WidthQ {
    #[serde(default)]
    pub w: u32,
}

#[derive(Debug, Default, serde::Serialize)]
pub struct Stats {
    pub files: u64,
    pub bytes: u64,
}

fn walk(d: &Path, f: &mut dyn FnMut(&Path, &std::fs::Metadata)) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        match e.metadata() {
            Ok(m) if m.is_dir() => walk(&p, f),
            Ok(m) => f(&p, &m),
            Err(_) => {}
        }
    }
}

pub async fn stats() -> Stats {
    let Ok(d) = dir() else { return Stats::default() };
    let d = d.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut s = Stats::default();
        walk(&d, &mut |_, m| {
            use std::os::unix::fs::MetadataExt;
            s.files += 1;
            // Hard-linked copies share their space.
            s.bytes += m.len() / m.nlink().max(1);
        });
        s
    })
    .await
    .unwrap_or_default()
}

pub async fn clear() -> anyhow::Result<()> {
    let d = dir()?.to_path_buf();
    tokio::task::spawn_blocking(move || {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    })
    .await?;
    Ok(())
}

/// Every picture the library shows (posters, backdrops, photos and covers on image hosts).
async fn library_urls(db: &sqlx::SqlitePool, kinds: &[String]) -> anyhow::Result<Vec<(String, u32)>> {
    let on = |k: &str| kinds.iter().any(|x| x == k);
    // Kinds come from a fixed list, so they can go into the SQL as they are.
    let list = |ks: &[&str]| ks.iter().filter(|k| on(k)).map(|k| format!("'{k}'")).collect::<Vec<_>>().join(",");
    let mut queries: Vec<String> = Vec::new();
    if on("movie") {
        queries.push("SELECT poster_url AS u FROM movies".into());
    }
    if on("tv") {
        queries.push("SELECT poster_url AS u FROM series".into());
    }
    if on("music") {
        queries.push("SELECT image_url AS u FROM artists".into());
        queries.push("SELECT cover_url AS u FROM albums".into());
    }
    let books = list(&["book", "audiobook"]);
    if !books.is_empty() {
        queries.push(format!("SELECT image_url AS u FROM authors WHERE kind IN ({books})"));
        queries.push(format!("SELECT b.cover_url AS u FROM books b JOIN authors a ON a.id = b.author_id WHERE a.kind IN ({books})"));
    }
    let requested = list(crate::libraries::KINDS);
    if !requested.is_empty() {
        queries.push(format!("SELECT poster_url AS u FROM requests WHERE media_type IN ({requested})"));
    }
    let mut out = Vec::new();
    for q in queries {
        // Grids ask for 300 pixels wide.
        let urls: Vec<String> = sqlx::query_scalar(&format!("SELECT DISTINCT u FROM ({q}) WHERE u LIKE 'http%'")).fetch_all(db).await?;
        out.extend(urls.into_iter().map(|u| (u, 300)));
    }
    Ok(out)
}

/// Task: fetch the library's pictures not cached yet (at grid size), for the kinds that use the
/// cache, and remove cached pictures nobody has looked at for two months that the library no
/// longer uses (pictures of a kind switched off age out that way too).
pub async fn maintain(state: &crate::state::AppState) -> anyhow::Result<String> {
    use futures::StreamExt;
    let kinds = state.settings().await.image_cache_kinds;
    let urls = library_urls(&state.db, &kinds).await?;
    let wanted: std::collections::HashSet<String> = urls.iter().map(|(u, _)| key(u)).collect();
    let todo: Vec<(String, u32)> = urls.into_iter().filter(|(u, w)| path_for(&key(u), &format!("-w{w}")).is_ok_and(|p| !p.exists())).collect();
    let total = todo.len();
    let fetched = futures::stream::iter(todo)
        .map(|(u, w)| async move { remote(&u, Some(w)).await.is_ok() })
        .buffer_unordered(6)
        .filter(|ok| std::future::ready(*ok))
        .count()
        .await;
    let d = dir()?.to_path_buf();
    let removed = tokio::task::spawn_blocking(move || {
        let mut removed = 0;
        walk(&d, &mut |p, m| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let k: String = name.chars().take(32).collect();
            let old = m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > KEEP_UNUSED);
            let stale_part = name.ends_with(".part") && m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > Duration::from_secs(3600));
            if stale_part || (old && !wanted.contains(&k)) {
                if std::fs::remove_file(p).is_ok() {
                    removed += 1;
                }
            }
        });
        removed
    })
    .await?;
    let s = stats().await;
    Ok(format!("{fetched} of {total} new pictures cached, {removed} unused removed; {} files, {} MB", s.files, s.bytes / 1_048_576))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        let ok = |u: &str| allowed(&url::Url::parse(u).unwrap());
        assert!(ok("https://image.tmdb.org/t/p/w500/x.jpg"));
        assert!(ok("https://coverartarchive.org/release-group/x/front-500"));
        assert!(ok("https://ia800505.us.archive.org/x.jpg"));
        assert!(ok("https://m.media-amazon.com/images/I/x.jpg"));
        assert!(ok("https://images-na.ssl-images-amazon.com/images/S/x.jpg"));
        assert!(!ok("http://10.0.0.1/x.jpg"));
        assert!(!ok("https://evilarchive.org/x.jpg"));
        assert!(!ok("file:///etc/passwd"));
    }

    #[test]
    fn widths() {
        assert_eq!(snap(0), None);
        assert_eq!(snap(150), Some(200));
        assert_eq!(snap(300), Some(300));
        assert_eq!(snap(5000), Some(1280));
    }

    #[test]
    fn shrinks() {
        let img = image::RgbImage::from_pixel(1000, 1500, image::Rgb([200, 30, 30]));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let small = shrink(png.get_ref(), 300).unwrap().unwrap();
        let back = image::load_from_memory(&small).unwrap();
        assert_eq!((back.width(), back.height()), (300, 450));
        assert_eq!(mime(&small), "image/jpeg");
        assert!(shrink(&small, 500).unwrap().is_none(), "already small enough");
    }
}
