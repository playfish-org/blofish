use crate::db;
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use rand::RngCore;
use serde::Serialize;

pub const COOKIE: &str = "blofish_session";
/// The cookie's name before the rename, still accepted so nobody is signed out by it.
pub const OLD_COOKIE: &str = "argus_session";

/// The session token from either cookie.
pub fn session_token(jar: &CookieJar) -> Option<String> {
    jar.get(COOKIE).or_else(|| jar.get(OLD_COOKIE)).map(|c| c.value().to_string())
}
const SESSION_DAYS: i64 = 30;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub role: String,
    pub created_at: String,
    /// The Plex account this user signs in with, if any (only filled where a query selects it).
    #[sqlx(default)]
    pub plex_username: Option<String>,
}

impl User {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }
}

pub fn hash_password(password: &str) -> AppResult<String> {
    if password.len() < 6 {
        return Err(AppError::BadRequest("password must be at least 6 characters".into()));
    }
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::Internal(anyhow::anyhow!("hash: {e}")))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
        .unwrap_or(false)
}

pub async fn create_session(state: &AppState, user_id: i64) -> AppResult<Cookie<'static>> {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    sqlx::query("INSERT INTO sessions (token, user_id, created_at, expires_at) VALUES (?, ?, ?, ?)")
        .bind(&token)
        .bind(user_id)
        .bind(db::now())
        .bind(db::from_now(chrono::Duration::days(SESSION_DAYS)))
        .execute(&state.db)
        .await?;
    Ok(Cookie::build((COOKIE, token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .max_age(time_days(SESSION_DAYS))
        .build())
}

fn time_days(d: i64) -> cookie::time::Duration {
    cookie::time::Duration::days(d)
}

pub async fn user_for_token(state: &AppState, token: &str) -> AppResult<Option<User>> {
    Ok(sqlx::query_as::<_, User>(
        "SELECT u.id, u.username, u.role, u.created_at FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token = ? AND s.expires_at > ?",
    )
    .bind(token)
    .bind(db::now())
    .fetch_optional(&state.db)
    .await?)
}

/// Any logged-in user.
pub struct CurrentUser(pub User);
/// A logged-in admin.
pub struct Admin(pub User);

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_headers(&parts.headers);
        let token = session_token(&jar).ok_or(AppError::Unauthorized)?;
        user_for_token(state, &token).await?.map(CurrentUser).ok_or(AppError::Unauthorized)
    }
}

impl FromRequestParts<AppState> for Admin {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let CurrentUser(u) = CurrentUser::from_request_parts(parts, state).await?;
        if u.is_admin() { Ok(Admin(u)) } else { Err(AppError::Forbidden) }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn hash_roundtrip() {
        let h = super::hash_password("hunter22").unwrap();
        assert!(super::verify_password("hunter22", &h));
        assert!(!super::verify_password("hunter23", &h));
    }
}
