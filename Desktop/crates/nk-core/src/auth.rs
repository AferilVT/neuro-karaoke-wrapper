//! Sign-in state that outlives the process: the JWT, its claims, and pairing-code checks.
//!
//! On Windows the saved token is encrypted for the Windows account (DPAPI). On Linux and macOS it
//! is a file only the user can read. Files from older versions (plain JSON) are still read.
use crate::{cache, protect, NkError};
use base64::engine::{general_purpose::GeneralPurposeConfig, DecodePaddingMode, GeneralPurpose};
use base64::Engine;
use serde_json::{json, Value};
use std::path::Path;

const ID_CLAIM: &str = "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/nameidentifier";
const NAME_CLAIM: &str = "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/name";
const AVATAR_CLAIM: &str = "urn:discord:avatar";

/// Who is signed in, read from the JWT payload (not verified: the server does that).
#[derive(Debug, Clone, PartialEq)]
pub struct Claims {
    pub user_id: String,
    pub username: String,
    /// Discord avatar hash.
    pub avatar: Option<String>,
    /// Expiry, seconds since the Unix epoch.
    pub exp: Option<u64>,
}

impl Claims {
    pub fn is_expired(&self, now_secs: u64) -> bool {
        self.exp.is_some_and(|exp| exp <= now_secs)
    }

    pub fn avatar_url(&self) -> String {
        match &self.avatar {
            Some(hash) => format!("https://cdn.discordapp.com/avatars/{}/{hash}.png", self.user_id),
            None => {
                let n = self.user_id.parse::<u64>().map_or(0, |id| id % 5);
                format!("https://cdn.discordapp.com/embed/avatars/{n}.png")
            }
        }
    }
}

const URL_SAFE_ANY_PADDING: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::URL_SAFE,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

pub fn decode(jwt: &str) -> Option<Claims> {
    let mut parts = jwt.split('.');
    let (_, payload, _, None) = (parts.next()?, parts.next()?, parts.next()?, parts.next()) else {
        return None;
    };
    let bytes = URL_SAFE_ANY_PADDING.decode(payload).ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    let text = |key: &str| v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    Some(Claims {
        user_id: text(ID_CLAIM)?,
        username: text(NAME_CLAIM)?,
        avatar: text(AVATAR_CLAIM),
        exp: v.get("exp").and_then(Value::as_u64),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeError {
    Length,
    Characters,
}

/// Pairing codes are 6 characters from `A-HJ-NP-Z2-9` (no 0/O/1/I). Spaces and dashes typed
/// by the user are dropped and letters uppercased.
pub fn normalize_code(input: &str) -> Result<String, CodeError> {
    let code: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if code.chars().count() != 6 {
        return Err(CodeError::Length);
    }
    let valid = |c: char| matches!(c, 'A'..='H' | 'J'..='N' | 'P'..='Z' | '2'..='9');
    if !code.chars().all(valid) {
        return Err(CodeError::Characters);
    }
    Ok(code)
}

pub fn load_token(path: &Path) -> Option<String> {
    read_token(path).map(|(token, _)| token)
}

/// The saved token, and whether it was protected the way this version does it.
fn read_token(path: &Path) -> Option<(String, bool)> {
    let v: Value = serde_json::from_slice(&cache::read(path)?).ok()?;
    if let Some(text) = v.get("protected").and_then(Value::as_str) {
        let sealed = base64::engine::general_purpose::STANDARD.decode(text).ok()?;
        let token = String::from_utf8(protect::open(&sealed)?).ok()?;
        return Some((token, true)).filter(|(t, _)| !t.is_empty());
    }
    v.get("token").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(|t| (t.to_owned(), false))
}

pub fn save_token(path: &Path, token: &str) -> Result<(), NkError> {
    let body = match protect::seal(token.as_bytes()) {
        Some(sealed) => json!({ "protected": base64::engine::general_purpose::STANDARD.encode(sealed) }),
        None => json!({ "token": token }),
    };
    cache::write_private(path, body.to_string().as_bytes())
}

/// Best effort: a stale token file is not worth failing sign-out over.
pub fn clear_token(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// The stored token and its claims, if it decodes and has not expired. An expired file is removed.
pub fn restore(path: &Path, now_secs: u64) -> Option<(String, Claims)> {
    let (token, protected) = read_token(path)?;
    let claims = decode(&token)?;
    if claims.is_expired(now_secs) {
        clear_token(path);
        return None;
    }
    if !protected {
        // Saved by an older version, or on a system without encryption: rewrite it protected.
        let _ = save_token(path, &token);
    }
    Some((token, claims))
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
