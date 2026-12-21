//! Plex: connection test and library refresh after imports.

use anyhow::{anyhow, Context};
use serde::Deserialize;

#[derive(Deserialize)]
struct Root {
    #[serde(rename = "MediaContainer")]
    container: Container,
}
#[derive(Deserialize)]
struct Container {
    #[serde(rename = "Directory", default)]
    directories: Vec<Section>,
    #[serde(rename = "friendlyName", default)]
    friendly_name: Option<String>,
}
#[derive(Deserialize)]
struct Section {
    key: String,
    #[serde(rename = "type")]
    kind: String,
    title: String,
    #[serde(rename = "Location", default)]
    locations: Vec<Location>,
}
#[derive(Deserialize)]
struct Location {
    path: String,
}

async fn get(http: &reqwest::Client, base: &str, token: &str, path: &str, query: &[(&str, &str)]) -> anyhow::Result<reqwest::Response> {
    let resp = http
        .get(format!("{}{path}", base.trim_end_matches('/')))
        .query(query)
        .header("X-Plex-Token", token)
        .header("Accept", "application/json")
        .header("X-Plex-Client-Identifier", "argus")
        .header("X-Plex-Product", "argus")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .context("Plex unreachable")?;
    if !resp.status().is_success() {
        return Err(anyhow!("Plex returned {}", resp.status()));
    }
    Ok(resp)
}

pub async fn test(http: &reqwest::Client, base: &str, token: &str) -> anyhow::Result<String> {
    let root: Root = get(http, base, token, "/", &[]).await?.json().await.context("Plex response")?;
    let sections: Root = get(http, base, token, "/library/sections", &[]).await?.json().await?;
    Ok(format!(
        "Connected to {} — libraries: {}",
        root.container.friendly_name.unwrap_or_else(|| "Plex".into()),
        sections.container.directories.iter().map(|s| s.title.as_str()).collect::<Vec<_>>().join(", ")
    ))
}

/// Refresh the Plex sections of `media_type` ("movie" | "tv"). If a section's location contains
/// `folder`, only that folder is scanned; otherwise every section of that type is refreshed.
pub async fn refresh(http: &reqwest::Client, base: &str, token: &str, media_type: &str, folder: &str) -> anyhow::Result<()> {
    if base.is_empty() {
        return Ok(());
    }
    let kind = if media_type == "tv" { "show" } else { "movie" };
    let root: Root = get(http, base, token, "/library/sections", &[]).await?.json().await?;
    let sections: Vec<&Section> = root.container.directories.iter().filter(|s| s.kind == kind).collect();
    let exact: Vec<&&Section> = sections.iter().filter(|s| s.locations.iter().any(|l| folder.starts_with(&l.path))).collect();
    if !exact.is_empty() {
        for s in exact {
            get(http, base, token, &format!("/library/sections/{}/refresh", s.key), &[("path", folder)]).await?;
        }
    } else {
        for s in sections {
            get(http, base, token, &format!("/library/sections/{}/refresh", s.key), &[]).await?;
        }
    }
    Ok(())
}
