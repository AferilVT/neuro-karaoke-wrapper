use nk_core::api::home::{self, CoverDistribution};
use serde_json::json;

fn trending_song(title: &str, plays: u64) -> serde_json::Value {
    json!({ "id": format!("id-{title}"), "title": title, "absolutePath": format!("audio/{title}.mp3"),
            "playCount": plays, "duration": 155, "coverArtists": ["Evil"], "originalArtists": ["TAK"], "coverArt": null })
}

#[test]
fn urls_point_at_the_public_endpoints() {
    assert!(home::trending_url().ends_with("/api/explore/trendings?days=7"));
    assert!(home::cover_distribution_url().ends_with("/api/stats/cover-distribution"));
    assert!(home::genres_url().ends_with("/api/genres/explore"));
}

#[test]
fn trending_keeps_order_plays_and_limit() {
    let body = json!([trending_song("A", 90), trending_song("B", 50), trending_song("C", 10)]);
    let t = home::parse_trending(&body, 2);
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].song.title, "A");
    assert_eq!(t[0].plays, 90);
    assert_eq!(t[1].song.title, "B");
    assert!(t[0].song.audio_url.ends_with("audio/A.mp3"));
}

#[test]
fn trending_skips_songs_without_audio_and_tolerates_junk() {
    let body = json!([{ "title": "no audio" }, 5, trending_song("B", 1)]);
    let t = home::parse_trending(&body, 10);
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].song.title, "B");
    assert!(home::parse_trending(&json!({"oops": 1}), 10).is_empty());
}

#[test]
fn trending_without_play_count_is_zero() {
    let mut s = trending_song("A", 0);
    s.as_object_mut().unwrap().remove("playCount");
    assert_eq!(home::parse_trending(&json!([s]), 10)[0].plays, 0);
}

#[test]
fn cover_distribution_parses() {
    let body = json!({"totalSongs":1608,"neuroCount":652,"evilCount":573,"duetCount":228,"otherCount":155});
    assert_eq!(home::parse_cover_distribution(&body),
        Some(CoverDistribution { total: 1608, neuro: 652, evil: 573, duet: 228, other: 155 }));
}

#[test]
fn cover_distribution_needs_a_total() {
    assert_eq!(home::parse_cover_distribution(&json!({"neuroCount": 3})), None);
    assert_eq!(home::parse_cover_distribution(&json!({"totalSongs": 0})), None);
}

#[test]
fn cover_distribution_fractions_sum_to_one() {
    let d = CoverDistribution { total: 10, neuro: 4, evil: 3, duet: 2, other: 1 };
    let f = d.fractions();
    assert!((f.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    assert!((f[0] - 0.4).abs() < 1e-6);
}

#[test]
fn genres_parse_sorted_and_limited() {
    let body = json!([{"name":"Pop","songCount":330},{"name":"Electronic","songCount":486},{"name":"","songCount":9},{"name":"Rock","songCount":225}]);
    let g = home::parse_genres(&body, 2);
    assert_eq!(g, vec![("Electronic".to_owned(), 486), ("Pop".to_owned(), 330)]);
}

#[test]
fn genres_of_junk_is_empty() {
    assert!(home::parse_genres(&json!({"genres": 1}), 8).is_empty());
}
