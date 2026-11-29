//! The API's media-URL conventions. Ported from DesktopNative MediaUrlResolver.
use crate::endpoints::{CF_ACCOUNT_HASH, IDK, IMAGES, STORAGE};
use serde_json::Value;

fn strip_leading_slash(s: &str) -> &str {
    s.strip_prefix('/').unwrap_or(s)
}

fn strip_suffix_once<'a>(s: &'a str, suffix: &str) -> &'a str {
    s.strip_suffix(suffix).unwrap_or(s)
}

/// Percent-encodes every byte that may not appear raw in a URL (spaces, non-ASCII, quotes, ...)
/// while leaving URL syntax and existing `%XX` escapes alone, so pre-encoded paths are unchanged.
pub fn encode_url(s: &str) -> String {
    encode(s, b"-._~!$&'()*+,;=:@/?#[]")
}

/// For a bare storage path: like `encode_url`, but `?`, `#`, `[`, `]` are file-name characters
/// there, not URL syntax.
/// For one query-string value: everything but unreserved characters is escaped.
pub fn encode_component(s: &str) -> String {
    encode(s, b"-._~")
}

pub fn encode_path(s: &str) -> String {
    encode(s, b"-._~!$&'()*+,;=:@/")
}

fn encode(s: &str, keep_raw: &[u8]) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in b.iter().enumerate() {
        let keep = c.is_ascii_alphanumeric()
            || keep_raw.contains(&c)
            || (c == b'%' && b.len() > i + 2 && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit());
        if keep {
            out.push(c as char);
        } else {
            out.push_str(&format!("%{c:02X}"));
        }
    }
    out
}

fn usable(s: &str) -> bool {
    !s.trim().is_empty() && s != "null"
}

fn str_field<'a>(obj: &'a Value, key: &str) -> &'a str {
    obj.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn resolve_audio_url(raw: &str) -> Option<String> {
    if raw.trim().is_empty() {
        return None;
    }
    if raw.starts_with("http") {
        return Some(encode_url(raw));
    }
    let base = if raw.starts_with("uploads/") || raw.starts_with("/uploads/") { IDK } else { STORAGE };
    Some(format!("{base}/{}", encode_path(strip_leading_slash(raw))))
}

/// Cloudflare-hosted cover: by id, or by an absolutePath under the account hash.
fn cloudflare_thumbnail(obj: &Value) -> Option<String> {
    let cf_id = str_field(obj, "cloudflareId");
    if usable(cf_id) {
        return Some(format!("{IMAGES}/{CF_ACCOUNT_HASH}/{cf_id}/thumbnail"));
    }
    let abs = str_field(obj, "absolutePath");
    if abs.starts_with(&format!("/{CF_ACCOUNT_HASH}/")) {
        // Order matters: /public is stripped before /thumbnail.
        let trimmed = strip_suffix_once(strip_suffix_once(abs, "/public"), "/thumbnail");
        return Some(format!("{IMAGES}{trimmed}/thumbnail"));
    }
    None
}

/// Song `coverArt` field: a string URL or a media object.
pub fn resolve_cover_art(cover_art: &Value) -> Option<String> {
    match cover_art {
        Value::String(s) => usable(s).then(|| encode_url(s)),
        Value::Object(_) => cloudflare_thumbnail(cover_art).or_else(|| {
            let abs = str_field(cover_art, "absolutePath");
            usable(abs).then(|| format!("{STORAGE}/{}", encode_path(strip_leading_slash(abs))))
        }),
        _ => None,
    }
}

/// Media objects (playlist covers, badge icons): like cover art, but an absolutePath that is
/// already a full URL passes through unchanged.
pub fn resolve_media_object(media: &Value) -> Option<String> {
    if !media.is_object() {
        return None;
    }
    cloudflare_thumbnail(media).or_else(|| {
        let abs = str_field(media, "absolutePath");
        if !usable(abs) {
            None
        } else if abs.starts_with("http") {
            Some(encode_url(abs))
        } else {
            Some(format!("{STORAGE}/{}", encode_path(strip_leading_slash(abs))))
        }
    })
}
