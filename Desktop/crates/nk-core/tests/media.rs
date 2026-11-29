use nk_core::api::media::{self, Range};
use nk_core::models::Singer;
use serde_json::json;

fn soundbite(title: &str, tag: u64) -> serde_json::Value {
    json!({ "id": format!("id-{title}"), "title": title, "duration": 14, "tag": tag,
            "audioUrl": format!("https://storage.neurokaraoke.com/soundbites/{title}.mp3"),
            "uploadedBy": "rachinova", "imageUrl": "https://neurokaraoke.com/cdn-cgi/imagedelivery/x/y/512x512",
            "playCount": 26, "uploadedAt": "2026-11-14T00:00:00" })
}

#[test]
fn soundbite_url_has_page_tag_and_search() {
    let u = media::soundbites_url(2, Some("Evil"), "nurse & co");
    assert!(u.ends_with("/api/soundbites?page=2&pageSize=50&tag=Evil&search=nurse%20%26%20co"), "{u}");
    assert!(media::soundbites_url(1, None, " ").ends_with("/api/soundbites?page=1&pageSize=50"));
}

#[test]
fn soundbites_parse_with_total() {
    let body = json!({ "items": [soundbite("A", 1), {"title": "no audio"}, 3], "totalCount": 23754 });
    let p = media::parse_soundbites(&body);
    assert_eq!(p.total, 23754);
    assert_eq!(p.items.len(), 1);
    let s = &p.items[0];
    assert_eq!((s.title.as_str(), s.duration_s, s.play_count, s.tag), ("A", 14, 26, 1));
    assert_eq!(s.uploaded_by, "rachinova");
}

#[test]
fn soundbite_becomes_a_playable_song() {
    let s = &media::parse_soundbites(&json!({ "items": [soundbite("Evil NURSE!", 1)] })).items[0];
    let song = s.to_song();
    assert_eq!(song.title, "Evil NURSE!");
    assert_eq!(song.artist, "Evil");
    assert_eq!(song.singer, Singer::Evil);
    assert_eq!(song.duration_ms, 14_000);
    assert!(song.audio_url.ends_with("Evil NURSE!.mp3"));
    assert!(song.server_id.is_none(), "soundbite ids are not song ids");
}

#[test]
fn soundbite_tag_labels() {
    assert_eq!(media::soundbite_tag_label(0), "Neuro");
    assert_eq!(media::soundbite_tag_label(2), "Vedal");
    assert_eq!(media::soundbite_tag_label(3), "Other");
    assert_eq!(media::soundbite_tag_label(9), "Other");
}

#[test]
fn quotes_url_has_character_and_search() {
    assert!(media::quotes_url(1, Some(3), "").ends_with("/api/quotes?page=1&pageSize=50&character=3"));
    assert!(media::quotes_url(3, None, "sausage").ends_with("/api/quotes?page=3&pageSize=50&search=sausage"));
}

#[test]
fn quotes_parse_text_clip_and_source() {
    let body = json!({ "totalCount": 207, "items": [{
        "id": "q1", "character": 1, "quoteText": "  Congratulations!  ", "date": "2026-10-04T00:00:00",
        "submitterName": "deathbyprograms", "upvotes": 11, "sourceUrl": "https://youtu.be/x?t=1",
        "video": { "url": "https://vz.example/clip/play.mp4", "thumbnailUrl": "https://vz.example/t.jpg" }
    }, { "id": "q2", "character": 0, "quoteText": "", "video": null }, { "id": "q3", "character": 3, "quoteText": "Hi", "sourceUrl": "" }]});
    let p = media::parse_quotes(&body);
    assert_eq!(p.total, 207);
    assert_eq!(p.items.len(), 2, "empty quotes are skipped");
    let q = &p.items[0];
    assert_eq!(q.text, "Congratulations!");
    assert_eq!(q.character, 1);
    assert_eq!(q.date.as_deref(), Some("2026-10-04"));
    assert_eq!(q.submitter, "deathbyprograms");
    assert_eq!(q.upvotes, 11);
    assert_eq!(q.clip_url.as_deref(), Some("https://vz.example/clip/play.mp4"));
    assert_eq!(q.source_url.as_deref(), Some("https://youtu.be/x?t=1"));
    assert_eq!(p.items[1].source_url, None, "blank source is none");
}

#[test]
fn quote_character_labels() {
    assert_eq!(media::quote_character_label(0), "Neuro");
    assert_eq!(media::quote_character_label(1), "Evil");
    assert_eq!(media::quote_character_label(3), "Neuro (Hiyori)");
}

#[test]
fn videos_url_and_parse() {
    assert!(media::videos_url(1, "freddy").ends_with("/api/videos?page=1&pageSize=50&search=freddy"));
    let body = json!({ "totalCount": 1461, "items": [{
        "id": "v1", "name": "Evil Watchalong - The Garden of Words", "description": "Full watchalong",
        "url": "https://player.mediadelivery.net/play/1/2", "thumbnailUrl": "https://vz.example/2/thumbnail.jpg",
        "duration": 3725, "createdDate": "2026-10-29T12:00:00", "isWatchalong": true, "totalViews": 120
    }, { "id": "v2", "name": "No link" }]});
    let p = media::parse_videos(&body);
    assert_eq!(p.total, 1461);
    assert_eq!(p.items.len(), 1, "videos without a URL can't be opened, so they're skipped");
    let v = &p.items[0];
    assert_eq!(v.name, "Evil Watchalong - The Garden of Words");
    assert_eq!(v.duration_s, 3725);
    assert_eq!(v.date.as_deref(), Some("2026-10-29"));
    assert!(v.watchalong);
    assert_eq!(v.thumbnail_url.as_deref(), Some("https://vz.example/2/thumbnail.jpg"));
}

#[test]
fn page_of_junk_is_empty() {
    assert!(media::parse_videos(&json!([1, 2])).items.is_empty());
    assert_eq!(media::parse_quotes(&json!({})).total, 0);
}

#[test]
fn range_params() {
    assert_eq!(Range::Today.param(), "today");
    assert_eq!(Range::Week.param(), "7d");
    assert_eq!(Range::Month.param(), "30d");
    assert_eq!(Range::All.param(), "all");
    assert!(media::dashboard_url(Range::Week).ends_with("/api/dashboard/summary?range=7d"));
}

#[test]
fn dashboard_parses_every_section() {
    let body = json!({
        "stats": { "plays": 11595, "uniqueListeners": 378, "avgSession": "116m 38s", "topGenre": "Electronic",
                   "uniqueSongsPlayed": 1480, "trends": { "playsVsPrev": -19, "uniqueListenersVsPrev": -10.4 } },
        "genres": { "genres": [{ "name": "Electronic", "plays": 3523 }, { "name": "Pop", "plays": 2193 }] },
        "playsOverTime": { "labels": ["19:00", "20:00", "21:00"], "data": [756, 643] },
        "topSongs": { "songs": [{ "id": "s1", "title": "TAK - LEMON MELON COOKIE (Evil)", "plays": 237 }] },
        "topArtists": { "artists": [{ "name": "Mili", "plays": 294 }] },
        "coverArtists": { "coverArtists": [{ "name": "Evil", "plays": 4722 }] }
    });
    let d = media::parse_dashboard(&body).unwrap();
    assert_eq!((d.plays, d.listeners, d.unique_songs), (11595, 378, 1480));
    assert_eq!(d.avg_session, "116m 38s");
    assert_eq!(d.top_genre, "Electronic");
    assert_eq!(d.plays_trend, Some(-19.0));
    assert_eq!(d.listeners_trend, Some(-10.4));
    assert_eq!(d.genres, vec![("Electronic".to_owned(), 3523), ("Pop".to_owned(), 2193)]);
    assert_eq!(d.over_time, vec![("19:00".to_owned(), 756), ("20:00".to_owned(), 643)], "labels and data zip to the shorter");
    assert_eq!(d.top_songs[0].server_id, "s1");
    assert_eq!(d.top_songs[0].title, "TAK - LEMON MELON COOKIE (Evil)");
    assert_eq!(d.top_songs[0].plays, 237);
    assert_eq!(d.top_artists, vec![("Mili".to_owned(), 294)]);
    assert_eq!(d.cover_artists, vec![("Evil".to_owned(), 4722)]);
}

#[test]
fn dashboard_needs_stats() {
    assert!(media::parse_dashboard(&json!({ "genres": {} })).is_none());
}

#[test]
fn trend_label_signs() {
    assert_eq!(media::trend_label(Some(-19.0)), "▼ 19% vs previous");
    assert_eq!(media::trend_label(Some(10.44)), "▲ 10.4% vs previous");
    assert_eq!(media::trend_label(Some(0.0)), "No change vs previous");
    assert_eq!(media::trend_label(None), "");
}

#[test]
fn duration_labels() {
    assert_eq!(media::duration_label(14), "0:14");
    assert_eq!(media::duration_label(3725), "1:02:05");
    assert_eq!(media::duration_label(0), "");
}

#[test]
fn iso_day_from_unix_seconds() {
    assert_eq!(media::iso_day(0), "1970-01-01");
    assert_eq!(media::iso_day(1_709_164_800), "2024-02-29");
    assert_eq!(media::iso_day(1_798_675_200), "2026-12-31");
}

#[test]
fn future_dates_are_dropped() {
    assert_eq!(media::not_after(Some("2030-10-29"), "2026-11-17"), None);
    assert_eq!(media::not_after(Some("2026-11-17"), "2026-11-17").as_deref(), Some("2026-11-17"));
    assert_eq!(media::not_after(Some("2024-05-11"), "2026-11-17").as_deref(), Some("2024-05-11"));
    assert_eq!(media::not_after(None, "2026-11-17"), None);
}
