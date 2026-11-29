//! Artist biographies (`/api/artists`). Only names, summaries and images are used.
use crate::api::http::Client;
use crate::endpoints::{api, STORAGE};
use crate::urls::encode_path;
use crate::NkError;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistInfo {
    pub name: String,
    pub summary: String,
    pub image_url: Option<String>,
}

/// The API's default page is 30; 771 artists exist (2026-11), so ask for them all at once.
pub fn url() -> String {
    format!("{}/api/artists?startIndex=0&pageSize=1000", api())
}

pub fn fetch(client: &Client) -> Result<Vec<ArtistInfo>, NkError> {
    parse(&client.get_json(&url())?)
}

pub fn parse(body: &Value) -> Result<Vec<ArtistInfo>, NkError> {
    let items = body.as_array().ok_or_else(|| NkError::Parse("artists: expected a list".into()))?;
    Ok(items
        .iter()
        .filter_map(|a| {
            let name = a.get("name")?.as_str()?.trim();
            if name.is_empty() {
                return None;
            }
            let text = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
            // Images are served from storage (idk and api return 404 for these paths).
            let image_url = a
                .get("imagePath")
                .and_then(Value::as_str)
                .filter(|p| !p.trim().is_empty())
                .map(|p| format!("{STORAGE}/{}", encode_path(p.trim_start_matches('/'))));
            Some(ArtistInfo { name: name.to_owned(), summary: text("summary"), image_url })
        })
        .collect())
}
