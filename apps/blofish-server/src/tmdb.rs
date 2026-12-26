// apps/blofish-server/src/tmdb.rs
// Blofish: https://playfish.org
// Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
//
// TMDB v3 client for movie and TV metadata.

//! TMDB v3 client (movies and TV metadata).

use anyhow::{Context, anyhow, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;

const BASE: &str = "https://api.themoviedb.org/3";

/// A key compiled into the binary (like Seerr ships its own), taken from the
/// `BLOFISH_TMDB_API_KEY` environment variable at build time. Kept out of the source.
const BUILT_IN_KEY: Option<&str> = match option_env!("BLOFISH_TMDB_API_KEY") {
    Some(k) => Some(k),
    None => option_env!("ARGUS_TMDB_API_KEY"),
};

pub fn has_built_in_key() -> bool {
    BUILT_IN_KEY.is_some_and(|k| !k.trim().is_empty())
}

/// The key from Settings when one is entered, otherwise the built-in key.
pub fn effective_key(configured: &str) -> &str {
    match configured.trim() {
        "" => BUILT_IN_KEY.unwrap_or("").trim(),
        k => k,
    }
}

/// `BLOFISH_TMDB_URL` overrides the API base (used by tests and for proxies).
fn base() -> String {
    crate::env("TMDB_URL").unwrap_or_else(|_| BASE.to_string())
}
pub const POSTER: &str = "https://image.tmdb.org/t/p/w500";
pub const BACKDROP: &str = "https://image.tmdb.org/t/p/w1280";
pub const STILL: &str = "https://image.tmdb.org/t/p/w780";

pub fn poster(path: &Option<String>) -> Option<String> {
    path.as_ref().filter(|p| !p.is_empty()).map(|p| format!("{POSTER}{p}"))
}
pub fn backdrop(path: &Option<String>) -> Option<String> {
    path.as_ref().filter(|p| !p.is_empty()).map(|p| format!("{BACKDROP}{p}"))
}
pub fn still(path: &Option<String>) -> Option<String> {
    path.as_ref().filter(|p| !p.is_empty()).map(|p| format!("{STILL}{p}"))
}
pub fn year_of(date: &Option<String>) -> Option<i64> {
    date.as_ref().and_then(|d| d.get(..4)).and_then(|y| y.parse().ok())
}

#[derive(Clone)]
pub struct Tmdb {
    http: reqwest::Client,
    key: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SearchItem {
    #[serde(default)]
    pub media_type: Option<String>,
    pub id: i64,
    #[serde(default, alias = "name")]
    pub title: Option<String>,
    #[serde(default, alias = "first_air_date")]
    pub release_date: Option<String>,
    #[serde(default, alias = "original_name")]
    pub original_title: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub poster_path: Option<String>,
    #[serde(default)]
    pub backdrop_path: Option<String>,
    #[serde(default)]
    pub vote_average: Option<f64>,
}

/// A YouTube video: watch at https://www.youtube.com/watch?v={key}.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Trailer {
    pub key: String,
    pub name: String,
}

/// One page of TMDB results. TMDB serves 20 per page and at most 500 pages.
#[derive(Debug, Deserialize)]
pub struct Paged<T> {
    pub results: Vec<T>,
    #[serde(default = "first_page")]
    pub page: u32,
    #[serde(default = "first_page")]
    pub total_pages: u32,
}

fn first_page() -> u32 {
    1
}

pub const MAX_PAGE: u32 = 500;

#[derive(Debug, Clone, Deserialize)]
pub struct Genre {
    pub name: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ExternalIds {
    pub imdb_id: Option<String>,
    pub tvdb_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MovieDetail {
    pub id: i64,
    pub title: String,
    pub release_date: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub imdb_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeasonSummary {
    pub season_number: i64,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub episode_count: i64,
    pub air_date: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TvDetail {
    pub id: i64,
    pub name: String,
    pub first_air_date: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub seasons: Vec<SeasonSummary>,
    #[serde(default)]
    pub external_ids: ExternalIds,
}

impl TvDetail {
    pub fn series_status(&self) -> &'static str {
        match self.status.as_deref() {
            Some("Ended") | Some("Canceled") => "ended",
            Some(_) => "continuing",
            None => "unknown",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct EpisodeInfo {
    pub episode_number: i64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overview: Option<String>,
    pub air_date: Option<String>,
    #[serde(default)]
    pub still_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SeasonDetail {
    #[serde(default)]
    pub episodes: Vec<EpisodeInfo>,
}

impl Tmdb {
    pub fn new(http: reqwest::Client, key: &str) -> Self {
        Self { http, key: key.trim().to_string() }
    }

    pub(crate) async fn get_json<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> anyhow::Result<T> {
        self.get(path, query).await
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> anyhow::Result<T> {
        if self.key.is_empty() {
            bail!("No TMDB API key: enter one in Settings → General, or build Blofish with BLOFISH_TMDB_API_KEY set");
        }
        let mut req = self.http.get(format!("{}{path}", base())).query(query);
        // v3 keys are 32 hex chars; anything longer is a v4 read-access token.
        req = if self.key.len() <= 40 { req.query(&[("api_key", &self.key)]) } else { req.bearer_auth(&self.key) };
        let resp = req.send().await.context("TMDB unreachable")?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(anyhow!("TMDB returned {status}: {}", body.chars().take(200).collect::<String>()));
        }
        resp.json().await.context("TMDB response")
    }

    pub async fn search(&self, q: &str, page: u32) -> anyhow::Result<Paged<SearchItem>> {
        let page = page.clamp(1, MAX_PAGE).to_string();
        let mut p: Paged<SearchItem> = self.get("/search/multi", &[("query", q), ("include_adult", "false"), ("page", &page)]).await?;
        p.results.retain(|r| matches!(r.media_type.as_deref(), Some("movie") | Some("tv")));
        p.total_pages = p.total_pages.min(MAX_PAGE);
        Ok(p)
    }

    /// Movie search, for matching a folder name. `year` narrows it to that release year.
    pub async fn search_movie(&self, q: &str, year: Option<i64>) -> anyhow::Result<Vec<SearchItem>> {
        let y = year.map(|y| y.to_string()).unwrap_or_default();
        let mut query = vec![("query", q), ("include_adult", "false")];
        if year.is_some() {
            query.push(("year", &y));
        }
        let p: Paged<SearchItem> = self.get("/search/movie", &query).await?;
        Ok(p.results
            .into_iter()
            .map(|mut r| {
                r.media_type = Some("movie".into());
                r
            })
            .collect())
    }

    /// TV search, for matching a folder name. `year` is the first-air year.
    pub async fn search_tv(&self, q: &str, year: Option<i64>) -> anyhow::Result<Vec<SearchItem>> {
        let y = year.map(|y| y.to_string()).unwrap_or_default();
        let mut query = vec![("query", q), ("include_adult", "false")];
        if year.is_some() {
            query.push(("first_air_date_year", &y));
        }
        let p: Paged<SearchItem> = self.get("/search/tv", &query).await?;
        Ok(p.results
            .into_iter()
            .map(|mut r| {
                r.media_type = Some("tv".into());
                r
            })
            .collect())
    }

    pub async fn trending(&self, media: &str, page: u32) -> anyhow::Result<Paged<SearchItem>> {
        let media = match media {
            "movie" | "tv" => media,
            _ => "all",
        };
        let page = page.clamp(1, MAX_PAGE).to_string();
        let mut p: Paged<SearchItem> = self.get(&format!("/trending/{media}/week"), &[("page", &page)]).await?;
        for r in &mut p.results {
            if r.media_type.is_none() && media != "all" {
                r.media_type = Some(media.to_string());
            }
        }
        p.results.retain(|r| matches!(r.media_type.as_deref(), Some("movie") | Some("tv")));
        p.total_pages = p.total_pages.min(MAX_PAGE);
        Ok(p)
    }

    pub async fn movie(&self, id: i64) -> anyhow::Result<MovieDetail> {
        self.get(&format!("/movie/{id}"), &[]).await
    }

    pub async fn tv(&self, id: i64) -> anyhow::Result<TvDetail> {
        self.get(&format!("/tv/{id}"), &[("append_to_response", "external_ids")]).await
    }

    pub async fn season(&self, id: i64, season: i64) -> anyhow::Result<SeasonDetail> {
        self.get(&format!("/tv/{id}/season/{season}"), &[]).await
    }

    /// TMDB's genre names for movies or TV (English).
    /// The best trailer TMDB lists for a movie ("movie") or a series ("tv"): an official YouTube
    /// trailer in English first, then any trailer, then a teaser.
    pub async fn trailer(&self, kind: &str, id: i64) -> anyhow::Result<Option<Trailer>> {
        #[derive(Deserialize)]
        struct Videos {
            results: Vec<Video>,
        }
        #[derive(Deserialize)]
        struct Video {
            key: String,
            name: String,
            site: String,
            #[serde(rename = "type")]
            kind: String,
            #[serde(default)]
            official: bool,
            #[serde(default)]
            iso_639_1: Option<String>,
        }
        let v: Videos = self.get(&format!("/{kind}/{id}/videos"), &[]).await?;
        let score = |x: &Video| {
            let kind = match x.kind.as_str() {
                "Trailer" => 4,
                "Teaser" => 2,
                _ => 0,
            };
            kind + u8::from(x.official) * 2 + u8::from(x.iso_639_1.as_deref() == Some("en"))
        };
        Ok(v.results.into_iter().filter(|x| x.site == "YouTube" && score(x) >= 2).max_by_key(score).map(|x| Trailer { key: x.key, name: x.name }))
    }

    pub async fn genres(&self, kind: &str) -> anyhow::Result<Vec<String>> {
        #[derive(Deserialize)]
        struct List {
            genres: Vec<Genre>,
        }
        let l: List = self.get(&format!("/genre/{}/list", if kind == "tv" { "tv" } else { "movie" }), &[]).await?;
        Ok(l.genres.into_iter().map(|g| g.name).collect())
    }

    pub async fn test(&self) -> anyhow::Result<()> {
        let _: serde_json::Value = self.get("/configuration", &[]).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn configured_key_wins() {
        assert_eq!(super::effective_key("  abc  "), "abc");
        if !super::has_built_in_key() {
            assert_eq!(super::effective_key(""), "");
        }
    }
}
