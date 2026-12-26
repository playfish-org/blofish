// apps/blofish-server/src/plex_auth.rs
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// Sign in with Plex using plex.tv's PIN flow.

//! Sign in with Plex (plex.tv's PIN flow, as Overseerr/Seerr do it):
//! 1. Blofish asks plex.tv for a PIN and sends the browser to app.plex.tv/auth with its code.
//! 2. The person signs in to Plex there; plex.tv attaches an auth token to the PIN.
//! 3. Blofish polls the PIN, reads the Plex account with that token and checks that the account can
//!    reach this Blofish's Plex server (it owns it or the server is shared with it).
//!
//! The Plex token itself is never stored or sent to the browser.

use anyhow::{anyhow, Context};
use serde::Deserialize;

const PLEX_TV: &str = "https://plex.tv/api/v2";
pub const PRODUCT: &str = "Blofish";

#[derive(Debug, Deserialize)]
pub struct Pin {
    pub id: i64,
    pub code: String,
    #[serde(rename = "authToken")]
    pub auth_token: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PlexAccount {
    pub id: i64,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub title: String,
}

impl PlexAccount {
    /// Plex Home members may have no username; their title is the name they're shown by.
    pub fn name(&self) -> &str {
        if self.username.trim().is_empty() { self.title.trim() } else { self.username.trim() }
    }
}

#[derive(Debug, Deserialize)]
struct Resource {
    #[serde(rename = "clientIdentifier")]
    client_identifier: String,
    #[serde(default)]
    owned: bool,
}

/// How the account relates to this Blofish's Plex server.
#[derive(Debug, PartialEq, Eq)]
pub enum Access {
    Owner,
    Shared,
    None,
}

fn plex_tv(http: &reqwest::Client, method: reqwest::Method, path: &str, client_id: &str) -> reqwest::RequestBuilder {
    http.request(method, format!("{PLEX_TV}{path}"))
        .header("Accept", "application/json")
        .header("X-Plex-Product", PRODUCT)
        .header("X-Plex-Client-Identifier", client_id)
        .timeout(std::time::Duration::from_secs(15))
}

async fn json<T: serde::de::DeserializeOwned>(req: reqwest::RequestBuilder, what: &str) -> anyhow::Result<T> {
    let resp = req.send().await.with_context(|| format!("plex.tv unreachable ({what})"))?;
    if !resp.status().is_success() {
        return Err(anyhow!("plex.tv answered {} ({what})", resp.status()));
    }
    resp.json().await.with_context(|| format!("plex.tv {what}"))
}

pub async fn create_pin(http: &reqwest::Client, client_id: &str) -> anyhow::Result<Pin> {
    json(plex_tv(http, reqwest::Method::POST, "/pins?strong=true", client_id), "new PIN").await
}

pub async fn check_pin(http: &reqwest::Client, client_id: &str, id: i64) -> anyhow::Result<Pin> {
    json(plex_tv(http, reqwest::Method::GET, &format!("/pins/{id}"), client_id), "PIN").await
}

/// Where the browser signs in to Plex.
pub fn auth_url(client_id: &str, code: &str) -> String {
    let q = |s: &str| url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>();
    format!(
        "https://app.plex.tv/auth#?clientID={}&code={}&context%5Bdevice%5D%5Bproduct%5D={}",
        q(client_id),
        q(code),
        q(PRODUCT)
    )
}

pub async fn account(http: &reqwest::Client, client_id: &str, token: &str) -> anyhow::Result<PlexAccount> {
    json(plex_tv(http, reqwest::Method::GET, "/user", client_id).header("X-Plex-Token", token), "account").await
}

/// Whether the account (by its token) can reach the server with `machine_id`.
pub async fn access(http: &reqwest::Client, client_id: &str, token: &str, machine_id: &str) -> anyhow::Result<Access> {
    let resources: Vec<Resource> = json(
        plex_tv(http, reqwest::Method::GET, "/resources?includeHttps=1", client_id).header("X-Plex-Token", token),
        "servers",
    )
    .await?;
    Ok(access_in(&resources, machine_id))
}

fn access_in(resources: &[Resource], machine_id: &str) -> Access {
    match resources.iter().find(|r| r.client_identifier == machine_id) {
        Some(r) if r.owned => Access::Owner,
        Some(_) => Access::Shared,
        None => Access::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_access() {
        let rs: Vec<Resource> = serde_json::from_str(
            r#"[{"name":"Player","clientIdentifier":"p1","owned":true,"provides":"player"},
                {"name":"Home","clientIdentifier":"abc","owned":false,"provides":"server"},
                {"name":"Mine","clientIdentifier":"xyz","owned":true,"provides":"server"}]"#,
        )
        .unwrap();
        assert_eq!(access_in(&rs, "abc"), Access::Shared);
        assert_eq!(access_in(&rs, "xyz"), Access::Owner);
        assert_eq!(access_in(&rs, "nope"), Access::None);
    }

    #[test]
    fn names_and_url() {
        let a: PlexAccount = serde_json::from_str(r#"{"id":1,"username":"","title":"Kid"}"#).unwrap();
        assert_eq!(a.name(), "Kid");
        let u = auth_url("id 1", "c&d");
        assert!(u.starts_with("https://app.plex.tv/auth#?clientID=id+1&code=c%26d&"));
    }
}
