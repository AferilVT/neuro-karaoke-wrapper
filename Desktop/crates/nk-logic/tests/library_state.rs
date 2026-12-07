use base64::Engine;
use nk_logic::state::{LibraryState, Session};
use nk_core::auth;
use nk_core::models::Song;
use nk_core::NkError;
use serde_json::{json, Value};

const EXPIRED: &str = "Your session expired. Sign in again.";

fn jwt(payload: &Value) -> String {
    let p = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload.to_string());
    format!("e30.{p}.sig")
}

fn token(exp: u64) -> String {
    jwt(&json!({
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/nameidentifier": "123",
        "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/name": "neuro",
        "exp": exp,
    }))
}

fn song(id: Option<&str>, title: &str) -> Song {
    Song { server_id: id.map(str::to_owned), title: title.into(), audio_url: format!("https://a/{title}.mp3"), ..Default::default() }
}

fn signed_in_with(favs: Vec<Song>) -> LibraryState {
    let t = token(2_000_000_000);
    let mut st = LibraryState::default();
    st.restored(t.clone(), auth::decode(&t).unwrap());
    st.on_favorites(Ok(favs));
    st
}

fn message(st: &LibraryState) -> Option<&str> {
    match &st.session {
        Session::SignedOut { message } => message.as_deref(),
        other => panic!("expected SignedOut, got {other:?}"),
    }
}

#[test]
fn begin_sign_in_normalises_or_explains() {
    let mut st = LibraryState::default();
    assert_eq!(st.begin_sign_in("abc"), Err("Enter the 6-character code.".to_owned()));
    assert!(matches!(st.session, Session::SignedOut { .. }));
    assert_eq!(
        st.begin_sign_in("ab1cd2"),
        Err("That isn't a valid code. Codes use letters and the digits 2–9.".to_owned())
    );
    assert_eq!(st.begin_sign_in("abc-234"), Ok("ABC234".to_owned()));
    assert!(matches!(st.session, Session::SigningIn));
}

#[test]
fn redeem_ok_signs_in() {
    let mut st = LibraryState::default();
    st.begin_sign_in("ABC234").unwrap();
    st.on_redeem(Ok(token(2_000_000_000)), 1_000);
    match &st.session {
        Session::SignedIn { claims, .. } => assert_eq!(claims.username, "neuro"),
        other => panic!("{other:?}"),
    }
    assert_eq!(st.token(), Some(token(2_000_000_000).as_str()));
}

#[test]
fn redeem_bad_or_expired_token_fails() {
    for t in ["garbage".to_owned(), token(10)] {
        let mut st = LibraryState::default();
        st.begin_sign_in("ABC234").unwrap();
        st.on_redeem(Ok(t), 1_000);
        assert_eq!(message(&st), Some("Sign-in failed. Try a new code."));
    }
}

#[test]
fn redeem_404_and_429_messages() {
    let cases = [
        (NkError::Http(404), "That code is invalid or expired. Create a new one and try again."),
        (NkError::Http(429), "Too many attempts. Wait a minute and try again."),
        (NkError::Network("x".into()), "Couldn't reach NeuroKaraoke. Check your connection and try again."),
    ];
    for (err, copy) in cases {
        let mut st = LibraryState::default();
        st.begin_sign_in("ABC234").unwrap();
        st.on_redeem(Err(err), 0);
        assert_eq!(message(&st), Some(copy));
    }
}

#[test]
fn unauthorized_signs_out() {
    let mut st = signed_in_with(vec![song(Some("1"), "a"), song(Some("2"), "b")]);
    st.on_favorites(Err(NkError::Http(401)));
    assert_eq!(message(&st), Some(EXPIRED));
    assert!(st.favorites.is_empty() && st.favorite_ids.is_empty());
    assert_eq!(st.token(), None);
}

#[test]
fn favorites_error_keeps_list() {
    let mut st = signed_in_with(vec![song(Some("1"), "a"), song(Some("2"), "b")]);
    st.on_favorites(Err(NkError::Network("down".into())));
    assert_eq!(st.favorites.len(), 2);
    assert!(st.favorite_ids.contains("2"));
}

#[test]
fn sign_out_clears_without_message() {
    let mut st = signed_in_with(vec![song(Some("1"), "a")]);
    st.sign_out();
    assert_eq!(message(&st), None);
    assert!(st.favorites.is_empty() && st.playlists.is_empty() && !st.favorites_loaded);
}

#[test]
fn stale_playlist_detail_is_dropped() {
    let mut st = LibraryState::default();
    let g1 = st.open_detail();
    let g2 = st.open_detail();
    assert!(!st.accept_detail(g1));
    assert!(st.accept_detail(g2));
}

#[test]
fn toggle_on_then_off() {
    let mut st = signed_in_with(vec![song(Some("1"), "a")]);
    let b = song(Some("2"), "b");
    assert!(!st.is_favorite(&b));
    assert_eq!(st.toggle_favorite(&b), Some(("2".to_owned(), true)));
    assert!(st.is_favorite(&b));
    assert_eq!(st.favorites.last().map(|s| s.title.as_str()), Some("b"));
    assert_eq!(st.toggle_favorite(&b), Some(("2".to_owned(), false)));
    assert!(!st.is_favorite(&b));
    assert_eq!(st.favorites.len(), 1);
}

#[test]
fn toggle_without_server_id_is_ignored() {
    let mut st = signed_in_with(vec![]);
    let s = song(None, "explore");
    assert_eq!(st.toggle_favorite(&s), None);
    assert!(st.favorites.is_empty() && !st.is_favorite(&s));
}

#[test]
fn toggle_signed_out_is_ignored() {
    let mut st = LibraryState::default();
    assert_eq!(st.toggle_favorite(&song(Some("1"), "a")), None);
}

#[test]
fn failed_toggle_reverts() {
    let a = song(Some("1"), "a");
    let mut st = signed_in_with(vec![a.clone()]);
    let b = song(Some("2"), "b");
    st.toggle_favorite(&b);
    st.on_favorite_result(&b, true, Err(NkError::Network("x".into())));
    assert!(!st.is_favorite(&b));
    assert_eq!(st.favorites, vec![a.clone()]);
    // Removing then failing puts it back.
    st.toggle_favorite(&a);
    st.on_favorite_result(&a, false, Err(NkError::Http(500)));
    assert!(st.is_favorite(&a));
    assert_eq!(st.favorites, vec![a]);
}

#[test]
fn toggle_401_signs_out() {
    let mut st = signed_in_with(vec![]);
    let b = song(Some("2"), "b");
    st.toggle_favorite(&b);
    st.on_favorite_result(&b, true, Err(NkError::Http(401)));
    assert_eq!(message(&st), Some(EXPIRED));
}

#[test]
fn response_from_an_earlier_session_is_ignored() {
    let mut st = signed_in_with(vec![song(Some("1"), "a")]);
    let old_session = st.session_gen();
    let ticket = st.begin_favorites();
    st.sign_out();
    let t = token(2_000_000_000);
    st.restored(t.clone(), auth::decode(&t).unwrap());
    assert!(!st.is_session(old_session), "a new session gets a new generation");
    // The old session's favourites (or its 401) must not land in the new one.
    assert!(!st.on_favorites_from(ticket, Ok(vec![song(Some("9"), "other user")])));
    assert!(!st.on_favorites_from(ticket, Err(NkError::Http(401))));
    assert!(st.favorites.is_empty());
    assert!(st.token().is_some(), "still signed in");
}

#[test]
fn refresh_started_before_a_toggle_is_dropped() {
    let mut st = signed_in_with(vec![song(Some("1"), "a")]);
    let ticket = st.begin_favorites();
    let b = song(Some("2"), "b");
    st.toggle_favorite(&b);
    assert!(!st.on_favorites_from(ticket, Ok(vec![song(Some("1"), "a")])));
    assert!(st.is_favorite(&b), "the toggle stays");
    let fresh = st.begin_favorites();
    assert!(st.on_favorites_from(fresh, Ok(vec![song(Some("1"), "a"), b.clone()])));
    assert_eq!(st.favorites.len(), 2);
}

#[test]
fn password_input_checked_locally() {
    let mut st = LibraryState::default();
    assert_eq!(st.begin_password("  ", "secret1"), Err("Enter your username.".into()));
    assert_eq!(st.begin_password("ab", "secret1"), Err("Usernames are at least 3 characters.".into()));
    assert_eq!(st.begin_password("me@x.com", "secret1"), Err("Use your username, not your email.".into()));
    assert_eq!(st.begin_password("neuro", "12345"), Err("Passwords are at least 6 characters.".into()));
    assert!(matches!(st.session, Session::SignedOut { .. }), "nothing sent, session unchanged");
    assert_eq!(st.begin_password(" neuro ", "123456"), Ok("neuro".into()));
    assert!(matches!(st.session, Session::SigningIn));
}

#[test]
fn login_results() {
    let mut st = LibraryState::default();
    st.begin_password("neuro", "123456").unwrap();
    st.on_login(Err(NkError::Http(401)), 1_000);
    assert_eq!(message(&st), Some("Invalid username or password."));
    st.begin_password("neuro", "123456").unwrap();
    st.on_login(Err(NkError::Http(429)), 1_000);
    assert_eq!(message(&st), Some("Too many attempts. Wait a minute and try again."));
    st.begin_password("neuro", "123456").unwrap();
    let before = st.session_gen();
    st.on_login(Ok(token(2_000_000_000)), 1_000);
    assert!(st.token().is_some());
    assert_ne!(st.session_gen(), before, "a password sign-in starts a new session");
}

#[test]
fn debug_hides_token() {
    let mut st = LibraryState::default();
    let t = token(2_000_000_000);
    st.restored(t.clone(), auth::decode(&t).unwrap());
    assert!(!format!("{st:?}").contains(&t));
}

fn query_value(url: &str, key: &str) -> String {
    let query = url.split_once('?').map_or("", |(_, q)| q);
    query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.to_owned())
        .unwrap_or_else(|| panic!("{key} not in {url}"))
}

#[test]
fn discord_round_trip() {
    let mut st = LibraryState::default();
    let url = st.begin_discord(1_000);
    assert!(matches!(st.session, Session::WaitingForBrowser));
    let state = query_value(&url, "state");
    let (code, verifier) = st.on_callback(&format!("neurokaraoke://auth?code=c1&state={state}"), 1_010).unwrap();
    assert_eq!(code, "c1");
    assert_eq!(nk_core::api::discord::challenge_for(&verifier), query_value(&url, "code_challenge"));
    assert!(matches!(st.session, Session::SigningIn));
    st.on_discord(Ok(token(2_000_000_000)), 1_020);
    assert!(st.token().is_some());
}

#[test]
fn callback_without_pending_attempt_is_rejected() {
    let mut st = LibraryState::default();
    assert!(st.on_callback("neurokaraoke://auth?code=c1&state=s1", 1_000).is_none());
    assert_eq!(message(&st), Some("That sign-in link has expired. Try again."));
}

#[test]
fn callback_with_wrong_state_is_rejected() {
    let mut st = LibraryState::default();
    st.begin_discord(1_000);
    assert!(st.on_callback("neurokaraoke://auth?code=c1&state=nope", 1_010).is_none());
    assert_eq!(message(&st), Some("That sign-in link has expired. Try again."));
    let url = st.begin_discord(1_020);
    let state = query_value(&url, "state");
    st.cancel_discord();
    assert!(st.on_callback(&format!("neurokaraoke://auth?code=c1&state={state}"), 1_030).is_none(), "cancelled");
}

#[test]
fn pending_attempt_expires_after_ten_minutes() {
    let mut st = LibraryState::default();
    let state = query_value(&st.begin_discord(1_000), "state");
    assert!(st.on_callback(&format!("neurokaraoke://auth?code=c1&state={state}"), 1_601).is_none());
}

#[test]
fn denied_callback_is_cancelled() {
    let mut st = LibraryState::default();
    let state = query_value(&st.begin_discord(1_000), "state");
    assert!(st.on_callback(&format!("neurokaraoke://auth?error=access_denied&state={state}"), 1_010).is_none());
    assert_eq!(message(&st), Some("Discord sign-in was cancelled."));
}

#[test]
fn discord_callback_while_signed_in_is_ignored() {
    let mut st = signed_in_with(vec![]);
    let gen = st.session_gen();
    assert!(st.on_callback("neurokaraoke://auth?code=c1&state=s1", 1_000).is_none());
    assert!(st.token().is_some());
    assert_eq!(st.session_gen(), gen);
}

#[test]
fn stray_link_while_signing_in_changes_nothing() {
    let mut st = LibraryState::default();
    st.begin_password("neuro", "123456").unwrap();
    assert!(st.on_callback("neurokaraoke://auth?code=c1&state=s1", 1_000).is_none());
    assert!(matches!(st.session, Session::SigningIn), "the request in flight still owns the card");
}

#[test]
fn only_the_current_attempt_is_accepted() {
    let mut st = LibraryState::default();
    st.begin_password("neuro", "123456").unwrap();
    let first = st.attempt();
    assert!(st.accept_attempt(first));
    st.on_login(Err(NkError::Http(401)), 1_000);
    st.begin_password("neuro", "123456").unwrap();
    let second = st.attempt();
    assert_ne!(first, second);
    assert!(!st.accept_attempt(first), "an older attempt's late result is dropped");
    st.on_login(Ok(token(2_000_000_000)), 1_000);
    assert!(!st.accept_attempt(second), "nothing lands once signed in");
}
