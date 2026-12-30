// apps/blofish-server/src/api/session.rs
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// API routes for sign-in, sign-out, first-run setup and Plex login.

use crate::auth::{self, COOKIE, CurrentUser, User};
use crate::db;
use crate::error::{AppError, AppResult, bad};
use crate::plex_auth::{self, Access};
use crate::settings::Settings;
use crate::state::AppState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use axum_extra::extract::cookie::{Cookie, CookieJar};
use serde::Deserialize;
use serde_json::{Value, json};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/auth/status", get(status))
        .route("/me", get(me))
        .route("/auth/setup", post(setup))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/plex/start", post(plex_start))
        .route("/auth/plex/finish", post(plex_finish))
}

#[derive(Deserialize)]
struct Credentials {
    username: String,
    password: String,
}

async fn user_count(state: &AppState) -> AppResult<i64> {
    Ok(sqlx::query_scalar("SELECT COUNT(*) FROM users").fetch_one(&state.db).await?)
}

async fn status(State(state): State<AppState>, jar: CookieJar) -> AppResult<Json<Value>> {
    let user = match auth::session_token(&jar) {
        Some(t) => auth::user_for_token(&state, &t).await?,
        None => None,
    };
    let s = state.settings().await;
    Ok(Json(
        json!({ "setup_required": user_count(&state).await? == 0, "user": user, "plex_sign_in": plex_enabled(&s), "uncached_image_kinds": crate::libraries::KINDS.iter().filter(|k| !s.caches_images(k)).collect::<Vec<_>>() }),
    ))
}

/// Who the call is for: the signed-in user, or the person a service key acts for (with the role
/// it gives them).
async fn me(auth::CurrentUser(u): auth::CurrentUser) -> Json<User> {
    Json(u)
}

async fn setup(State(state): State<AppState>, jar: CookieJar, Json(c): Json<Credentials>) -> AppResult<(CookieJar, Json<User>)> {
    if user_count(&state).await? > 0 {
        return Err(AppError::Forbidden);
    }
    let user = create_user(&state, &c.username, &c.password, "admin").await?;
    let cookie = auth::create_session(&state, user.id).await?;
    Ok((jar.add(cookie), Json(user)))
}

pub async fn create_user(state: &AppState, username: &str, password: &str, role: &str) -> AppResult<User> {
    let username = username.trim();
    if username.is_empty() || username.len() > 64 {
        return Err(bad("username must be 1-64 characters"));
    }
    if role != "admin" && role != "user" {
        return Err(bad("role must be admin or user"));
    }
    let hash = auth::hash_password(password)?;
    let id = sqlx::query("INSERT INTO users (username, password_hash, role, created_at) VALUES (?,?,?,?)")
        .bind(username)
        .bind(hash)
        .bind(role)
        .bind(db::now())
        .execute(&state.db)
        .await
        .map_err(|e| match AppError::from(e) {
            AppError::Conflict(_) => AppError::Conflict("username is taken".into()),
            other => other,
        })?
        .last_insert_rowid();
    Ok(sqlx::query_as("SELECT id, username, role, created_at FROM users WHERE id = ?").bind(id).fetch_one(&state.db).await?)
}

async fn login(State(state): State<AppState>, jar: CookieJar, Json(c): Json<Credentials>) -> AppResult<(CookieJar, Json<User>)> {
    let row: Option<(i64, String)> =
        sqlx::query_as("SELECT id, password_hash FROM users WHERE username = ?").bind(c.username.trim()).fetch_optional(&state.db).await?;
    let ok = match &row {
        Some((_, hash)) => auth::verify_password(&c.password, hash),
        None => {
            // Spend similar time on unknown users.
            let _ = auth::verify_password(&c.password, "$argon2id$v=19$m=19456,t=2,p=1$c29tZXNhbHQ$2xPnQ0mnbDbZxk8JcLDBsbcDQCJyZbmIwpY4lNPg2Jk");
            false
        }
    };
    if !ok {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        return Err(AppError::BadRequest("wrong username or password".into()));
    }
    let id = row.unwrap().0;
    sqlx::query("DELETE FROM sessions WHERE expires_at < ?").bind(db::now()).execute(&state.db).await?;
    let cookie = auth::create_session(&state, id).await?;
    let user: User = sqlx::query_as("SELECT id, username, role, created_at FROM users WHERE id = ?").bind(id).fetch_one(&state.db).await?;
    Ok((jar.add(cookie), Json(user)))
}

async fn logout(State(state): State<AppState>, _u: CurrentUser, jar: CookieJar) -> AppResult<(CookieJar, StatusCode)> {
    if let Some(t) = auth::session_token(&jar) {
        sqlx::query("DELETE FROM sessions WHERE token = ?").bind(t).execute(&state.db).await?;
    }
    let jar = jar.remove(Cookie::build(COOKIE).path("/")).remove(Cookie::build(auth::OLD_COOKIE).path("/"));
    Ok((jar, StatusCode::NO_CONTENT))
}

// ------------------------------------------------------------------ sign in with Plex

/// How long a Plex sign-in may take before it has to be started again.
const PLEX_PIN_LIFETIME: std::time::Duration = std::time::Duration::from_secs(15 * 60);

fn plex_enabled(s: &Settings) -> bool {
    s.plex_sign_in && !s.plex_url.is_empty() && !s.plex_token.is_empty()
}

/// Start a Plex sign-in: a plex.tv PIN, kept here under a secret only this browser gets, and the
/// Plex page to sign in on.
async fn plex_start(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let s = state.settings().await;
    if !plex_enabled(&s) {
        return Err(bad("Plex sign-in is turned off"));
    }
    let pin = plex_auth::create_pin(&state.http, &s.plex_client_id).await.map_err(|e| AppError::Upstream(e.to_string()))?;
    let secret = random_hex();
    {
        let mut pins = state.plex_pins.lock().unwrap();
        pins.retain(|_, (_, at)| at.elapsed() < PLEX_PIN_LIFETIME);
        pins.insert(secret.clone(), (pin.id, std::time::Instant::now()));
    }
    Ok(Json(json!({ "id": secret, "auth_url": plex_auth::auth_url(&s.plex_client_id, &pin.code) })))
}

#[derive(Deserialize)]
struct PlexFinish {
    id: String,
}

/// Poll a Plex sign-in. `{"status":"pending"}` until the person has signed in to Plex; then the
/// account's access to this Plex server is checked and they're signed in to Blofish.
async fn plex_finish(State(state): State<AppState>, jar: CookieJar, Json(b): Json<PlexFinish>) -> AppResult<(CookieJar, Json<Value>)> {
    let s = state.settings().await;
    if !plex_enabled(&s) {
        return Err(bad("Plex sign-in is turned off"));
    }
    let pin_id = match state.plex_pins.lock().unwrap().get(&b.id) {
        Some((id, at)) if at.elapsed() < PLEX_PIN_LIFETIME => *id,
        _ => return Err(bad("This Plex sign-in has expired: start again")),
    };
    let upstream = |e: anyhow::Error| AppError::Upstream(e.to_string());
    let pin = plex_auth::check_pin(&state.http, &s.plex_client_id, pin_id).await.map_err(upstream)?;
    let Some(token) = pin.auth_token.filter(|t| !t.is_empty()) else {
        return Ok((jar, Json(json!({ "status": "pending" }))));
    };
    state.plex_pins.lock().unwrap().remove(&b.id);

    let account = plex_auth::account(&state.http, &s.plex_client_id, &token).await.map_err(upstream)?;
    let machine = crate::plex::machine_id(&state.http, &s.plex_url, &s.plex_token).await.map_err(upstream)?;
    let access = plex_auth::access(&state.http, &s.plex_client_id, &token, &machine).await.map_err(upstream)?;
    if access == Access::None {
        tracing::info!(plex_user = account.name(), "Plex sign-in refused: no access to this Plex server");
        return Err(bad(format!("The Plex account {} doesn't have access to this Plex server", account.name())));
    }
    let id = plex_user(&state, &account, access == Access::Owner).await?;
    sqlx::query("DELETE FROM sessions WHERE expires_at < ?").bind(db::now()).execute(&state.db).await?;
    let cookie = auth::create_session(&state, id).await?;
    let user: User = sqlx::query_as("SELECT id, username, role, created_at, plex_username FROM users WHERE id = ?").bind(id).fetch_one(&state.db).await?;
    Ok((jar.add(cookie), Json(json!({ "status": "ok", "user": user }))))
}

/// The Blofish user for a Plex account: the one already linked to it; for the server's owner, the
/// first admin not yet linked to a Plex account (the person who set Blofish up); otherwise a new
/// account (role User, or Admin for the owner).
async fn plex_user(state: &AppState, account: &plex_auth::PlexAccount, owner: bool) -> AppResult<i64> {
    let name = account.name().to_string();
    if let Some(id) = sqlx::query_scalar::<_, i64>("SELECT id FROM users WHERE plex_id = ?").bind(account.id).fetch_optional(&state.db).await? {
        sqlx::query("UPDATE users SET plex_username = ? WHERE id = ?").bind(&name).bind(id).execute(&state.db).await?;
        return Ok(id);
    }
    if owner
        && let Some(id) =
            sqlx::query_scalar::<_, i64>("SELECT id FROM users WHERE role = 'admin' AND plex_id IS NULL ORDER BY id LIMIT 1").fetch_optional(&state.db).await?
    {
        sqlx::query("UPDATE users SET plex_id = ?, plex_username = ? WHERE id = ?").bind(account.id).bind(&name).bind(id).execute(&state.db).await?;
        tracing::info!(plex_user = %name, user_id = id, "Plex account of the server owner linked to the admin");
        return Ok(id);
    }
    let base = if name.is_empty() { format!("plex-{}", account.id) } else { name.clone() };
    let role = if owner { "admin" } else { "user" };
    for n in 1..100 {
        let username = if n == 1 { base.clone() } else { format!("{base} {n}") };
        let r = sqlx::query(
            "INSERT INTO users (username, password_hash, role, created_at, plex_id, plex_username) VALUES (?, '!', ?, ?, ?, ?)
             ON CONFLICT(username) DO NOTHING",
        )
        .bind(&username)
        .bind(role)
        .bind(db::now())
        .bind(account.id)
        .bind(&name)
        .execute(&state.db)
        .await?;
        if r.rows_affected() == 1 {
            tracing::info!(plex_user = %name, %username, role, "new account from a Plex sign-in");
            return Ok(r.last_insert_rowid());
        }
    }
    Err(AppError::Conflict(format!("no free username for {base}")))
}

fn random_hex() -> String {
    use rand::RngCore;
    let mut b = [0u8; 24];
    rand::rngs::OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}
