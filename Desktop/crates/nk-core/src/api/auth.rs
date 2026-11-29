//! Sign-in that ends in a NeuroKaraoke bearer token: pairing code or username and password.
use crate::api::http::Client;
use crate::{endpoints, NkError};
use serde_json::{json, Value};

pub fn redeem_url() -> String {
    format!("{}/api/auth/redeem-code", endpoints::api())
}

pub fn login_url() -> String {
    format!("{}/api/auth/login", endpoints::api())
}

/// The token in a sign-in response: `token`, else `accessToken`; trimmed, never empty.
pub fn token_from_body(body: &Value) -> Option<String> {
    ["token", "accessToken"]
        .iter()
        .filter_map(|k| body.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .find(|t| !t.is_empty())
        .map(str::to_owned)
}

fn token_or_err(body: Value) -> Result<String, NkError> {
    token_from_body(&body).ok_or_else(|| NkError::Parse("sign-in response has no token".into()))
}

/// Exchanges a normalised code for a bearer token. 404: invalid, expired or used; 429: rate limited.
pub fn redeem(client: &Client, code: &str) -> Result<String, NkError> {
    token_or_err(client.post_json(&redeem_url(), &json!({ "code": code }))?)
}

/// Username and password sign-in. 401 (or 400): wrong username or password; 429: rate limited.
pub fn login(client: &Client, username: &str, password: &str) -> Result<String, NkError> {
    token_or_err(client.post_json(&login_url(), &json!({ "username": username, "password": password }))?)
}
