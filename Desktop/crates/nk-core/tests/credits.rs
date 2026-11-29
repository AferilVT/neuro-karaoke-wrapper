use nk_core::catalog::Catalog;
use nk_core::credits::{self, CreditsCache};
use nk_core::models::Singer;
use serde_json::{json, Value};

fn catalog() -> Catalog { nk_core::catalog::from_bytes(include_bytes!("fixtures/setlists.json")).unwrap() }
fn detail() -> Value { serde_json::from_str(include_str!("fixtures/credits_setlist1.json")).unwrap() }
const SETLIST1: &str = "e9bb01f9-3930-4d7d-a30d-8bb7d960de02";

#[test] fn parses_string_credits() {
    let c = credits::parse(&detail()).unwrap();
    assert_eq!(c.len(), 4);
    assert!(c.values().any(|x| x.artist == "Evanescence" && x.cover_artists == "Evil")); }
#[test] fn parses_list_credits() {
    let c = credits::parse(&json!({"songs":[{"audioUrl":"audio/a.mp3","originalArtists":["A","B"],"coverArtists":["Evil"]}]})).unwrap();
    let x = c.values().next().unwrap();
    assert_eq!((x.artist.as_str(), x.cover_artists.as_str()), ("A, B", "Evil")); }
#[test] fn non_object_is_parse_error() { assert!(credits::parse(&json!([1])).is_err()); }
#[test] fn raw_and_encoded_urls_share_a_key() {
    assert_eq!(credits::match_key("https://storage.neurokaraoke.com/audio/x-Haunted (evil).mp3"),
               credits::match_key("https://storage.neurokaraoke.com/audio/x-Haunted%20(evil).mp3")); }
#[test] fn apply_fills_artist_cover_and_singer() {
    let mut cat = catalog();
    let mut cache = CreditsCache::default();
    cache.insert(SETLIST1, cat.setlists[1].songs.len(), credits::parse(&detail()).unwrap());
    assert_eq!(cat.apply_credits(&cache), 4);
    let haunted = cat.setlists[1].songs.iter().find(|s| s.title == "Haunted").unwrap();
    assert_eq!((haunted.artist.as_str(), haunted.singer), ("Evanescence", Singer::Evil));
    let duet = cat.setlists[1].songs.iter().find(|s| s.cover_artists == "Neuro & Evil").unwrap();
    assert_eq!(duet.singer, Singer::Duet); }
#[test] fn missing_lists_new_and_changed_setlists() {
    let cat = catalog();
    let mut cache = CreditsCache::default();
    assert_eq!(cache.missing(&cat).len(), 3);
    cache.insert(SETLIST1, cat.setlists[1].songs.len(), credits::parse(&detail()).unwrap());
    assert_eq!(cache.missing(&cat).len(), 2);
    cache.insert(SETLIST1, 99, credits::parse(&detail()).unwrap()); // song count changed since
    assert!(cache.missing(&cat).contains(&SETLIST1.to_string())); }
#[test] fn cache_roundtrips_and_corrupt_is_empty() {
    let mut cache = CreditsCache::default();
    cache.insert(SETLIST1, 4, credits::parse(&detail()).unwrap());
    let back = CreditsCache::from_bytes(&cache.to_bytes());
    assert_eq!(back.missing(&catalog()).len(), 2);
    assert_eq!(CreditsCache::from_bytes(b"{oops").missing(&catalog()).len(), 3); }
#[test] fn apply_songs_updates_queued_copies() {
    let cat = catalog();
    let mut queued = cat.setlists[1].songs.clone();
    let mut cache = CreditsCache::default();
    cache.insert(SETLIST1, queued.len(), credits::parse(&detail()).unwrap());
    assert_eq!(cache.apply_songs(SETLIST1, &mut queued), 4);
    assert!(queued.iter().any(|s| s.artist == "Evanescence" && s.singer == Singer::Evil)); }
