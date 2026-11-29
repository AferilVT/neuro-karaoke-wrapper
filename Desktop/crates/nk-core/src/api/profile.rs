//! Authenticated user profile, badges, coins, and storage/upload limits.
use crate::api::http::Client;
use crate::endpoints::{self, CF_ACCOUNT_HASH, IMAGES, STORAGE};
use crate::urls::{encode_path, encode_url};
use crate::NkError;
use serde_json::Value;

pub fn profile_url() -> String {
    format!("{}/api/badge/profile", endpoints::api())
}

pub fn upload_limits_url() -> String {
    format!("{}/api/user/upload-limits", endpoints::api())
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct UserProfile {
    pub user_id: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub level: u32,
    pub level_title: String,
    pub total_xp: u32,
    pub xp_to_next_level: u32,
    /// Normalized 0.0..=1.0 progress toward the next level.
    pub level_progress: f32,
    pub total_badges: u32,
    pub unlocked_badges: u32,
    pub neuro_coin: u32,
    pub evil_coin: u32,
    pub twins_coin: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Badge {
    pub id: String,
    pub name: String,
    pub description: String,
    pub requirement: String,
    /// 0 = Common, 1 = Rare, 2 = Epic, 3 = Legendary.
    pub rarity: u8,
    pub category: String,
    pub unlocked: bool,
    pub current_progress: u32,
    pub condition_value: u32,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProfileResponse {
    pub profile: UserProfile,
    pub badges: Vec<Badge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UploadLimits {
    pub max_songs: u32,
    pub current_song_count: u32,
    pub max_storage_bytes: u64,
    pub used_storage_bytes: u64,
    pub playlist_limit: u32,
    pub current_playlist_count: u32,
    pub song_per_playlist_limit: u32,
}

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).map(str::trim).unwrap_or_default().to_owned()
}

fn opt_s(v: &Value, key: &str) -> Option<String> {
    let val = s(v, key);
    (!val.is_empty() && val != "null").then_some(val)
}

fn u32_field(v: &Value, key: &str) -> u32 {
    v.get(key)
        .and_then(|x| x.as_u64().or_else(|| x.as_i64().filter(|&n| n > 0).map(|n| n as u64)))
        .map(|n| n.min(u32::MAX as u64) as u32)
        .unwrap_or(0)
}

fn u64_field(v: &Value, key: &str) -> u64 {
    v.get(key)
        .and_then(|x| x.as_u64().or_else(|| x.as_i64().filter(|&n| n > 0).map(|n| n as u64)))
        .unwrap_or(0)
}

fn f32_field(v: &Value, key: &str) -> f32 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32
}

fn normalize_progress(raw: f32) -> f32 {
    if !raw.is_finite() || raw <= 0.0 {
        return 0.0;
    }
    let frac = if raw > 1.0 { raw / 100.0 } else { raw };
    frac.clamp(0.0, 1.0)
}

/// Badge icons use Cloudflare's `/public` variant rather than `/thumbnail`.
pub fn resolve_badge_icon(media: &Value) -> Option<String> {
    if !media.is_object() {
        return None;
    }
    if let Some(cf) = opt_s(media, "cloudflareId") {
        return Some(format!("{IMAGES}/{CF_ACCOUNT_HASH}/{cf}/public"));
    }
    let abs = opt_s(media, "absolutePath")?;
    if abs.starts_with("http://") || abs.starts_with("https://") {
        return Some(encode_url(&abs));
    }
    let cf_prefix = format!("/{CF_ACCOUNT_HASH}/");
    if abs.starts_with(&cf_prefix) {
        let trimmed = abs.strip_suffix("/public").or_else(|| abs.strip_suffix("/thumbnail")).unwrap_or(&abs);
        return Some(format!("{IMAGES}{trimmed}/public"));
    }
    let clean = abs.strip_prefix('/').unwrap_or(&abs);
    let storage_type = media.get("mediaStorageType").and_then(Value::as_i64);
    if storage_type == Some(0) {
        Some(format!("{STORAGE}/{}", encode_path(clean)))
    } else {
        let trimmed = clean.strip_suffix("/public").or_else(|| clean.strip_suffix("/thumbnail")).unwrap_or(clean);
        Some(format!("{IMAGES}/{}/public", encode_path(trimmed)))
    }
}

fn resolve_avatar(raw: Option<String>) -> Option<String> {
    let s = raw?;
    if s.starts_with("http://") || s.starts_with("https://") {
        Some(encode_url(&s))
    } else if s.starts_with('/') {
        Some(format!("https://neurokaraoke.com{}", encode_path(&s)))
    } else {
        None
    }
}

pub fn parse_profile_response(body: &Value) -> Result<ProfileResponse, NkError> {
    let p = body
        .get("profile")
        .filter(|v| v.is_object())
        .ok_or_else(|| NkError::Parse("profile response has no profile object".into()))?;
    let badges: Vec<Badge> = body
        .get("badges")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|b| {
                    if !b.is_object() {
                        return None;
                    }
                    let id = s(b, "id");
                    let name = s(b, "name");
                    if id.is_empty() && name.is_empty() {
                        return None;
                    }
                    Some(Badge {
                        id,
                        name,
                        description: s(b, "description"),
                        requirement: s(b, "requirement"),
                        rarity: u32_field(b, "rarity").min(3) as u8,
                        category: s(b, "category"),
                        unlocked: b.get("unlocked").and_then(Value::as_bool).unwrap_or(false),
                        current_progress: u32_field(b, "currentProgress"),
                        condition_value: u32_field(b, "conditionValue"),
                        icon_url: b.get("media").and_then(resolve_badge_icon),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let unlocked_count = u32_field(p, "unlockedBadges");
    let total_count = u32_field(p, "totalBadges");
    let unlocked_badges = if unlocked_count > 0 || badges.is_empty() {
        unlocked_count
    } else {
        badges.iter().filter(|b| b.unlocked).count() as u32
    };
    let total_badges = if total_count > 0 { total_count } else { badges.len() as u32 };

    let profile = UserProfile {
        user_id: s(p, "userId"),
        display_name: s(p, "displayName"),
        avatar_url: resolve_avatar(opt_s(p, "avatarUrl")),
        level: u32_field(p, "level"),
        level_title: s(p, "levelTitle"),
        total_xp: u32_field(p, "totalXP"),
        xp_to_next_level: u32_field(p, "xpToNextLevel"),
        level_progress: normalize_progress(f32_field(p, "levelProgress")),
        total_badges,
        unlocked_badges,
        neuro_coin: u32_field(p, "neuroCoin"),
        evil_coin: u32_field(p, "evilCoin"),
        twins_coin: u32_field(p, "twinsCoin"),
    };
    Ok(ProfileResponse { profile, badges })
}

pub fn parse_upload_limits(body: &Value) -> Result<UploadLimits, NkError> {
    if !body.is_object() {
        return Err(NkError::Parse("upload limits response is not an object".into()));
    }
    Ok(UploadLimits {
        max_songs: u32_field(body, "maxSongs"),
        current_song_count: u32_field(body, "currentSongCount"),
        max_storage_bytes: u64_field(body, "maxStorageBytes"),
        used_storage_bytes: u64_field(body, "usedStorageBytes"),
        playlist_limit: u32_field(body, "playlistLimit"),
        current_playlist_count: u32_field(body, "currentPlaylistCount"),
        song_per_playlist_limit: u32_field(body, "songPerPlaylistLimit"),
    })
}

pub fn fetch_profile(client: &Client, token: &str) -> Result<ProfileResponse, NkError> {
    parse_profile_response(&client.get_json_authed(&profile_url(), token)?)
}

pub fn fetch_upload_limits(client: &Client, token: &str) -> Result<UploadLimits, NkError> {
    parse_upload_limits(&client.get_json_authed(&upload_limits_url(), token)?)
}
