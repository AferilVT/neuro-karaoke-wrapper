use nk_core::urls::{resolve_audio_url, resolve_cover_art, resolve_media_object};
use serde_json::{json, Value};

#[test] fn audio_relative_goes_to_storage() {
    assert_eq!(resolve_audio_url("audio/a%20b.mp3").as_deref(),
        Some("https://storage.neurokaraoke.com/audio/a%20b.mp3")); }
#[test] fn audio_uploads_goes_to_idk() {
    assert_eq!(resolve_audio_url("/uploads/x.mp3").as_deref(),
        Some("https://idk.neurokaraoke.com/uploads/x.mp3")); }
#[test] fn audio_http_passes_through() {
    assert_eq!(resolve_audio_url("https://e.com/x.mp3").as_deref(), Some("https://e.com/x.mp3")); }
#[test] fn audio_blank_is_none() { assert_eq!(resolve_audio_url("  "), None); }

#[test] fn cover_cloudflare_id_uses_thumbnail() {
    let v = json!({"cloudflareId":"abc","absolutePath":"/WxURxyML82UkE7gY-PiBKw/abc"});
    assert_eq!(resolve_cover_art(&v).as_deref(),
        Some("https://images.neurokaraoke.com/WxURxyML82UkE7gY-PiBKw/abc/thumbnail")); }
#[test] fn cover_cf_path_strips_public_then_thumbnail() {
    let v = json!({"cloudflareId":null,"absolutePath":"/WxURxyML82UkE7gY-PiBKw/abc/public"});
    assert_eq!(resolve_cover_art(&v).as_deref(),
        Some("https://images.neurokaraoke.com/WxURxyML82UkE7gY-PiBKw/abc/thumbnail")); }
#[test] fn cover_plain_path_goes_to_storage() {
    let v = json!({"absolutePath":"/images/c.jpg"});
    assert_eq!(resolve_cover_art(&v).as_deref(), Some("https://storage.neurokaraoke.com/images/c.jpg")); }
#[test] fn cover_string_passes_through_unless_literal_null() {
    assert_eq!(resolve_cover_art(&json!("https://x/y.jpg")).as_deref(), Some("https://x/y.jpg"));
    assert_eq!(resolve_cover_art(&json!("null")), None); }
#[test] fn cover_null_is_none() { assert_eq!(resolve_cover_art(&Value::Null), None); }

#[test] fn media_http_path_passes_through() {
    assert_eq!(resolve_media_object(&json!({"absolutePath":"https://cdn/x.png"})).as_deref(),
        Some("https://cdn/x.png")); }
#[test] fn media_null_is_none() { assert_eq!(resolve_media_object(&Value::Null), None); }

// Newer API paths carry raw spaces/parentheses; older ones are pre-encoded. Both must end up valid.
#[test] fn audio_raw_spaces_are_percent_encoded() {
    assert_eq!(resolve_audio_url("audio/x-Haunted (evil).mp3").as_deref(),
        Some("https://storage.neurokaraoke.com/audio/x-Haunted%20(evil).mp3"));
}
#[test] fn audio_pre_encoded_is_not_double_encoded() {
    assert_eq!(resolve_audio_url("audio/A%20x%20B.mp3").as_deref(),
        Some("https://storage.neurokaraoke.com/audio/A%20x%20B.mp3"));
}
#[test] fn audio_full_url_with_spaces_is_encoded() {
    assert_eq!(resolve_audio_url("https://h.com/a b.mp3").as_deref(), Some("https://h.com/a%20b.mp3"));
}
#[test] fn audio_non_ascii_is_utf8_percent_encoded() {
    assert_eq!(resolve_audio_url("audio/é.mp3").as_deref(), Some("https://storage.neurokaraoke.com/audio/%C3%A9.mp3"));
}
#[test] fn cover_plain_path_with_space_is_encoded() {
    assert_eq!(resolve_cover_art(&json!({"absolutePath": "/covers/a b.png"})).as_deref(),
        Some("https://storage.neurokaraoke.com/covers/a%20b.png"));
}
#[test] fn relative_path_encodes_fragment_and_query_chars() {
    assert_eq!(resolve_audio_url("audio/Song #2 [live]?.mp3").as_deref(),
        Some("https://storage.neurokaraoke.com/audio/Song%20%232%20%5Blive%5D%3F.mp3"));
}
#[test] fn full_url_keeps_its_query() {
    assert_eq!(resolve_audio_url("https://h.com/a.mp3?x=1#t").as_deref(), Some("https://h.com/a.mp3?x=1#t"));
}
