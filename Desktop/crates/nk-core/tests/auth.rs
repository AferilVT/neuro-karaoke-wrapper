use base64::Engine;
use nk_core::auth::{self, Claims, CodeError};
use serde_json::{json, Value};
use std::path::PathBuf;

const ID: &str = "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/nameidentifier";
const NAME: &str = "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/name";

fn jwt(payload: &Value) -> String {
    let p = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload.to_string());
    format!("e30.{p}.sig")
}

fn claims_json(exp: u64) -> Value {
    json!({ ID: "123", NAME: "neuro", "urn:discord:avatar": "abc", "exp": exp })
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nk-auth-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d.join("token.json")
}

#[test]
fn decodes_aspnet_claims() {
    let c = auth::decode(&jwt(&claims_json(2_000_000_000))).unwrap();
    assert_eq!(
        c,
        Claims { user_id: "123".into(), username: "neuro".into(), avatar: Some("abc".into()), exp: Some(2_000_000_000) }
    );
}

#[test]
fn decode_accepts_padded_payload() {
    let p = base64::engine::general_purpose::URL_SAFE.encode(json!({ ID: "1", NAME: "ab" }).to_string());
    assert!(p.ends_with('='), "fixture should need padding: {p}");
    let c = auth::decode(&format!("e30.{p}.sig")).unwrap();
    assert_eq!(c.username, "ab");
}

#[test]
fn decode_rejects_garbage() {
    assert_eq!(auth::decode(""), None);
    assert_eq!(auth::decode("a.b"), None);
    assert_eq!(auth::decode("a.!!!.c"), None);
    assert_eq!(auth::decode(&jwt(&json!({ ID: "1" }))), None);
}

#[test]
fn avatar_url_with_and_without_hash() {
    let mut c = auth::decode(&jwt(&claims_json(1))).unwrap();
    assert_eq!(c.avatar_url(), "https://cdn.discordapp.com/avatars/123/abc.png");
    c.avatar = None;
    assert_eq!(c.avatar_url(), "https://cdn.discordapp.com/embed/avatars/3.png");
}

#[test]
fn is_expired_boundaries() {
    let mut c = auth::decode(&jwt(&claims_json(100))).unwrap();
    assert!(c.is_expired(100));
    assert!(!c.is_expired(99));
    c.exp = None;
    assert!(!c.is_expired(u64::MAX));
}

#[test]
fn normalize_code_accepts_loose_input() {
    assert_eq!(auth::normalize_code(" abc-234 "), Ok("ABC234".to_owned()));
}

#[test]
fn normalize_code_rejects_bad_input() {
    assert_eq!(auth::normalize_code("ABC23"), Err(CodeError::Length));
    assert_eq!(auth::normalize_code("ABC2345"), Err(CodeError::Length));
    assert_eq!(auth::normalize_code("ABC1O4"), Err(CodeError::Characters));
    assert_eq!(auth::normalize_code("ABC2!4"), Err(CodeError::Characters));
}

#[test]
fn token_round_trip_and_clear() {
    let p = tmp("rt");
    auth::save_token(&p, "tok").unwrap();
    assert_eq!(auth::load_token(&p).as_deref(), Some("tok"));
    auth::clear_token(&p);
    assert_eq!(auth::load_token(&p), None);
}

#[test]
fn expired_token_is_not_restored() {
    let p = tmp("exp");
    auth::save_token(&p, &jwt(&claims_json(100))).unwrap();
    assert_eq!(auth::restore(&p, 101), None);
    assert!(!p.exists(), "expired token file is cleared");
    let t = jwt(&claims_json(200));
    auth::save_token(&p, &t).unwrap();
    let (tok, c) = auth::restore(&p, 101).unwrap();
    assert_eq!(tok, t);
    assert_eq!(c.username, "neuro");
}

#[test]
fn corrupt_token_file_is_ignored() {
    let p = tmp("corrupt");
    nk_core::cache::write_atomic(&p, b"{").unwrap();
    assert_eq!(auth::restore(&p, 0), None);
}

#[test]
fn login_token_field_and_fallback() {
    use nk_core::api;
    assert_eq!(api::auth::token_from_body(&json!({"token":" a.b.c "})), Some("a.b.c".into()));
    assert_eq!(api::auth::token_from_body(&json!({"accessToken":"x.y.z"})), Some("x.y.z".into()));
    assert_eq!(api::auth::token_from_body(&json!({"token":""})), None);
    assert!(api::auth::login_url().ends_with("/api/auth/login"));
}

#[cfg(windows)]
#[test]
fn the_saved_token_is_not_readable_in_the_file() {
    let p = tmp("encrypted");
    auth::save_token(&p, "very-secret-token").unwrap();
    assert!(!String::from_utf8_lossy(&std::fs::read(&p).unwrap()).contains("very-secret-token"));
    assert_eq!(auth::load_token(&p).as_deref(), Some("very-secret-token"));
}

#[cfg(unix)]
#[test]
fn only_the_owner_can_read_the_saved_token() {
    use std::os::unix::fs::PermissionsExt;
    let p = tmp("private");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    // A leftover from an older version, readable by everyone.
    std::fs::write(&p, "{}").unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o644)).unwrap();
    auth::save_token(&p, "tok").unwrap();
    assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_token_saved_by_an_older_version_still_works_and_is_protected() {
    let p = tmp("older");
    let t = jwt(&claims_json(100));
    nk_core::cache::write_atomic(&p, json!({ "token": t }).to_string().as_bytes()).unwrap();
    assert_eq!(auth::restore(&p, 50).unwrap().0, t);
    let after = std::fs::read_to_string(&p).unwrap();
    assert_eq!(after.contains(&t), !cfg!(windows));
    assert_eq!(auth::restore(&p, 50).unwrap().0, t);
}

#[test]
fn a_damaged_protected_token_means_signed_out() {
    let p = tmp("damaged");
    nk_core::cache::write_atomic(&p, br#"{"protected":"AAAA"}"#).unwrap();
    assert_eq!(auth::load_token(&p), None);
}
