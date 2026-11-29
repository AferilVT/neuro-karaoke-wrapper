use nk_core::api::profile::{
    parse_profile_response, parse_upload_limits, profile_url, resolve_badge_icon, upload_limits_url,
};
use serde_json::json;

#[test]
fn urls_match_api_contract() {
    assert!(profile_url().ends_with("/api/badge/profile"));
    assert!(upload_limits_url().ends_with("/api/user/upload-limits"));
}

#[test]
fn parses_profile_coins_xp_and_badges() {
    let body = json!({
        "profile": {
            "userId": "u-1",
            "displayName": "listener.",
            "avatarUrl": "https://images.neurokaraoke.com/WxURxyML82UkE7gY-PiBKw/abc/avatar",
            "level": 12,
            "levelTitle": "Virtuoso",
            "totalXP": 5120,
            "xpToNextLevel": 380,
            "levelProgress": 82.5,
            "totalBadges": 30,
            "unlockedBadges": 9,
            "neuroCoin": 1200,
            "evilCoin": 3400,
            "twinsCoin": 15
        },
        "badges": [
            {
                "id": "b1",
                "name": "Sonatina Initiate",
                "description": "Reach level 5",
                "requirement": "Reach Level 5",
                "rarity": 0,
                "category": "Level",
                "unlocked": true,
                "currentProgress": 12,
                "conditionValue": 5,
                "media": { "cloudflareId": "cf-badge-1" }
            },
            {
                "id": "b2",
                "name": "Legend",
                "description": "Reach level 100",
                "rarity": 3,
                "unlocked": false,
                "currentProgress": 12,
                "conditionValue": 100,
                "media": { "absolutePath": "/badges/legend.png", "mediaStorageType": 2 }
            }
        ]
    });

    let parsed = parse_profile_response(&body).unwrap();
    assert_eq!(parsed.profile.display_name, "listener.");
    assert_eq!(parsed.profile.level, 12);
    assert_eq!(parsed.profile.total_xp, 5120);
    assert_eq!(parsed.profile.xp_to_next_level, 380);
    assert!((parsed.profile.level_progress - 0.825).abs() < 0.001);
    assert_eq!(parsed.profile.neuro_coin, 1200);
    assert_eq!(parsed.profile.evil_coin, 3400);
    assert_eq!(parsed.profile.twins_coin, 15);
    assert_eq!(parsed.profile.unlocked_badges, 9);
    assert_eq!(parsed.profile.total_badges, 30);

    assert_eq!(parsed.badges.len(), 2);
    assert_eq!(parsed.badges[0].name, "Sonatina Initiate");
    assert!(parsed.badges[0].unlocked);
    assert_eq!(
        parsed.badges[0].icon_url.as_deref(),
        Some("https://images.neurokaraoke.com/WxURxyML82UkE7gY-PiBKw/cf-badge-1/public")
    );
    assert_eq!(parsed.badges[1].rarity, 3);
    assert!(!parsed.badges[1].unlocked);
    assert_eq!(
        parsed.badges[1].icon_url.as_deref(),
        Some("https://images.neurokaraoke.com/badges/legend.png/public")
    );
}

#[test]
fn badge_icon_resolution_handles_blob_and_full_url() {
    assert_eq!(
        resolve_badge_icon(&json!({ "absolutePath": "https://cdn.example/b.png" })).as_deref(),
        Some("https://cdn.example/b.png")
    );
    assert_eq!(
        resolve_badge_icon(&json!({ "absolutePath": "/WxURxyML82UkE7gY-PiBKw/id1/thumbnail" })).as_deref(),
        Some("https://images.neurokaraoke.com/WxURxyML82UkE7gY-PiBKw/id1/public")
    );
    assert_eq!(
        resolve_badge_icon(&json!({ "absolutePath": "/badges/x.png", "mediaStorageType": 0 })).as_deref(),
        Some("https://storage.neurokaraoke.com/badges/x.png")
    );
    assert_eq!(resolve_badge_icon(&json!({})), None);
}

#[test]
fn rejects_missing_profile_object() {
    assert!(parse_profile_response(&json!({ "badges": [] })).is_err());
}

#[test]
fn parses_upload_limits() {
    let body = json!({
        "maxSongs": 50,
        "currentSongCount": 4,
        "maxStorageBytes": 1_000_000_000u64,
        "usedStorageBytes": 24_641_536u64,
        "playlistLimit": 50,
        "currentPlaylistCount": 3,
        "songPerPlaylistLimit": 500
    });
    let limits = parse_upload_limits(&body).unwrap();
    assert_eq!(limits.max_songs, 50);
    assert_eq!(limits.current_song_count, 4);
    assert_eq!(limits.max_storage_bytes, 1_000_000_000);
    assert_eq!(limits.used_storage_bytes, 24_641_536);
    assert_eq!(limits.playlist_limit, 50);
    assert_eq!(limits.current_playlist_count, 3);
    assert_eq!(limits.song_per_playlist_limit, 500);
    assert!(parse_upload_limits(&json!([])).is_err());
}
