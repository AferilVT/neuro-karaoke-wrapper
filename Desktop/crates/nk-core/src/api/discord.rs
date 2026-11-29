//! "Continue with Discord": OAuth2 authorization code with PKCE (no client secret), the same flow
//! and Discord application as the Android app. Discord sends the browser back to
//! `neurokaraoke://auth?code=…&state=…`; the code becomes a Discord access token, which the
//! NeuroKaraoke server swaps for its own bearer token.
use crate::api::http::Client;
use crate::urls::encode_component;
use crate::{endpoints, NkError};
use base64::Engine;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const CLIENT_ID: &str = "1447802634621943850";
pub const REDIRECT_URI: &str = "neurokaraoke://auth";
const AUTHORIZE: &str = "https://discord.com/oauth2/authorize";
const TOKEN: &str = "https://discord.com/api/oauth2/token";

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn random(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    getrandom::fill(&mut buf).expect("OS random source");
    buf
}

/// One sign-in attempt's secrets. `Debug` never prints the verifier.
#[derive(Clone, PartialEq, Eq)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
    pub state: String,
}

impl std::fmt::Debug for Pkce {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pkce").field("verifier", &"<redacted>").field("state", &self.state).finish()
    }
}

impl Pkce {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Pkce {
        let verifier = b64(&random(64));
        Pkce { challenge: challenge_for(&verifier), verifier, state: b64(&random(16)) }
    }
}

/// S256: base64url without padding of SHA-256(verifier).
pub fn challenge_for(verifier: &str) -> String {
    b64(&Sha256::digest(verifier.as_bytes()))
}

pub fn authorize_url(p: &Pkce) -> String {
    format!(
        "{AUTHORIZE}?client_id={CLIENT_ID}&redirect_uri={}&response_type=code&scope=identify&code_challenge={}&code_challenge_method=S256&state={}",
        encode_component(REDIRECT_URI),
        encode_component(&p.challenge),
        encode_component(&p.state),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Callback {
    Code { code: String, state: String },
    /// The user pressed Cancel on Discord's page.
    Denied,
    Invalid,
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads the link Discord sends the browser back to. Only `neurokaraoke://auth` is accepted.
pub fn parse_callback(url: &str) -> Callback {
    let Some(rest) = url.strip_prefix(REDIRECT_URI) else { return Callback::Invalid };
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let Some(query) = rest.strip_prefix('?') else { return Callback::Invalid };
    let (mut code, mut state, mut error) = (None, None, None);
    for (k, v) in query.split('&').filter_map(|kv| kv.split_once('=')) {
        let v = percent_decode(v);
        match k {
            "code" => code = Some(v),
            "state" => state = Some(v),
            "error" => error = Some(v),
            _ => {}
        }
    }
    match (error, code, state) {
        (Some(_), _, _) => Callback::Denied,
        (None, Some(code), Some(state)) if !code.is_empty() => Callback::Code { code, state },
        _ => Callback::Invalid,
    }
}

/// The NeuroKaraoke token in a `discord-token` response: a raw JWT, a quoted one, or JSON
/// with `token` / `accessToken`.
pub fn nk_token_from_text(body: &str) -> Option<String> {
    let body = body.trim();
    if body.starts_with('{') {
        return crate::api::auth::token_from_body(&serde_json::from_str::<Value>(body).ok()?);
    }
    let raw = body.trim_matches('"').trim();
    let jwt_like = raw.split('.').count() == 3
        && raw.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'));
    jwt_like.then(|| raw.to_owned())
}

/// Code → Discord access token → NeuroKaraoke token.
/// Errors: Discord rejecting the code comes back as `Http`; NeuroKaraoke refusing the Discord
/// token (or answering without one) as `Parse`; no connection as `Network`.
pub fn sign_in(client: &Client, code: &str, verifier: &str) -> Result<String, NkError> {
    let body = client.post_form(
        TOKEN,
        &[
            ("client_id", CLIENT_ID),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", REDIRECT_URI),
            ("code_verifier", verifier),
        ],
    )?;
    let access = body
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| NkError::Parse("Discord response has no access token".into()))?;
    let url = format!("{}/api/auth/discord-token", endpoints::IDK);
    let text = client.post_json_text(&url, &json!({ "accessToken": access })).map_err(|e| match e {
        NkError::Http(code) => NkError::Parse(format!("NeuroKaraoke refused the Discord sign-in ({code})")),
        other => other,
    })?;
    nk_token_from_text(&text).ok_or_else(|| NkError::Parse("NeuroKaraoke sent no token".into()))
}
