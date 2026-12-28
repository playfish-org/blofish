// apps/blofish-server/src/api_keys.rs
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// Read-only API keys that let other apps such as Playfish read the library.

//! API keys, for other apps (Playfish) to read the library. A key acts as the admin who made it,
//! but only for reading the library: GET requests to the paths in `allowed`. Only a SHA-256 of
//! each key is stored; the key itself is shown once, when it's made.

use crate::auth::User;
use crate::db;
use once_cell::sync::Lazy;
use rand::RngCore;
use regex::Regex;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

/// Keys start with this, so they're easy to recognise (and to find if one leaks).
const PREFIX: &str = "bfk_";

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ApiKey {
    pub id: i64,
    pub name: String,
    /// The key's first characters, e.g. "bfk_3f9a0c1d".
    pub prefix: String,
    /// Who made it; the key acts as them.
    pub username: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

pub fn hash(key: &str) -> String {
    Sha256::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// A new key and the shown part of it.
fn generate() -> (String, String) {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let key = format!("{PREFIX}{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let shown = key[..PREFIX.len() + 8].to_string();
    (key, shown)
}

pub async fn list(db: &SqlitePool) -> sqlx::Result<Vec<ApiKey>> {
    sqlx::query_as(
        "SELECT k.id, k.name, k.prefix, u.username, k.created_at, k.last_used_at
         FROM api_keys k JOIN users u ON u.id = k.user_id ORDER BY k.created_at",
    )
    .fetch_all(db)
    .await
}

/// Makes a key for `user_id`; returns it (the only time it can be seen) and its listing.
pub async fn create(db: &SqlitePool, user_id: i64, name: &str) -> sqlx::Result<(String, ApiKey)> {
    let (key, shown) = generate();
    let id: i64 = sqlx::query_scalar("INSERT INTO api_keys (name, key_hash, prefix, user_id, created_at) VALUES (?, ?, ?, ?, ?) RETURNING id")
        .bind(name)
        .bind(hash(&key))
        .bind(&shown)
        .bind(user_id)
        .bind(db::now())
        .fetch_one(db)
        .await?;
    let made = list(db).await?.into_iter().find(|k| k.id == id).ok_or(sqlx::Error::RowNotFound)?;
    Ok((key, made))
}

pub async fn delete(db: &SqlitePool, id: i64) -> sqlx::Result<bool> {
    Ok(sqlx::query("DELETE FROM api_keys WHERE id = ?").bind(id).execute(db).await?.rows_affected() > 0)
}

/// The user a key acts as, noting when it was used (at most once a minute).
pub async fn user_for_key(db: &SqlitePool, key: &str) -> sqlx::Result<Option<User>> {
    let h = hash(key.trim());
    let user: Option<User> =
        sqlx::query_as("SELECT u.id, u.username, u.role, u.created_at FROM api_keys k JOIN users u ON u.id = k.user_id WHERE k.key_hash = ?")
            .bind(&h)
            .fetch_optional(db)
            .await?;
    if user.is_some() {
        let minute_ago = db::from_now(chrono::Duration::minutes(-1));
        sqlx::query("UPDATE api_keys SET last_used_at = ? WHERE key_hash = ? AND (last_used_at IS NULL OR last_used_at < ?)")
            .bind(db::now())
            .bind(&h)
            .bind(minute_ago)
            .execute(db)
            .await?;
    }
    Ok(user)
}

/// What a key may do: read the library, its pictures and its changes. Nothing that searches
/// indexers, changes anything or shows settings (which hold other services' passwords).
pub fn allowed(method: &axum::http::Method, path: &str) -> bool {
    static PATHS: Lazy<Regex> = Lazy::new(|| {
        Regex::new(concat!(
            r"^/(?:",
            r"(?:movies|series|artists|authors|libraries)",
            r"|(?:movies|series|episodes|artists|albums|authors|books)/\d+",
            r"|(?:albums|books)/\d+/cover",
            r"|movies/\d+/frame",
            r"|(?:movies|series)/\d+/trailer",
            r"|sync|events|img",
            r")/?$"
        ))
        .unwrap()
    });
    let path = path.strip_prefix("/api").unwrap_or(path);
    (method == axum::http::Method::GET || method == axum::http::Method::HEAD) && PATHS.is_match(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Method;

    #[test]
    fn keys() {
        let (key, shown) = generate();
        assert!(key.starts_with("bfk_") && key.len() == 68);
        assert!(key.starts_with(&shown) && shown.len() == 12);
        assert_eq!(hash(&key).len(), 64);
        assert_ne!(generate().0, key);
    }

    #[test]
    fn what_keys_may_do() {
        for p in [
            "/api/movies",
            "/movies",
            "/movies/12",
            "/movies/12/trailer",
            "/series/3/trailer",
            "/series/3",
            "/episodes/9",
            "/artists",
            "/albums/4",
            "/albums/4/cover",
            "/authors/2",
            "/books/7/cover",
            "/movies/12/frame",
            "/libraries",
            "/sync",
            "/events",
            "/img",
        ] {
            assert!(allowed(&Method::GET, p), "{p}");
        }
        for p in ["/settings", "/movies/12/releases", "/movies/12/search", "/users", "/keys", "/library/duplicates", "/indexers", "/movies/x"] {
            assert!(!allowed(&Method::GET, p), "{p}");
        }
        assert!(!allowed(&Method::DELETE, "/movies/12"));
        assert!(!allowed(&Method::POST, "/movies"));
    }
}
