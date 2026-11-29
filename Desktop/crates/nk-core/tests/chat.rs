use nk_core::chat::*;
use serde_json::{json, Value};

fn fx(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/chat/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn set() -> EmoteSet {
    EmoteSet::parse(&serde_json::from_str::<Value>(&fx("emotes.json")).unwrap())
}

#[test]
fn ws_url_for_a_guest() {
    assert_eq!(
        ws_url(CHAT_WS, Lang::Ja, &Identity::Guest("g-1".into())),
        "wss://radio-chat.neurokaraoke.com/ws?lang=ja&level=0&guestId=g-1&avatarUrl=%2Fimg%2Fgymbag.webp"
    );
}

#[test]
fn ws_url_signed_in_uses_the_token() {
    let url = ws_url(CHAT_WS, Lang::En, &Identity::Token("a.b.c".into()));
    assert_eq!(url, "wss://radio-chat.neurokaraoke.com/ws?lang=en&level=0&token=a.b.c&avatarUrl=%2Fimg%2Fgymbag.webp");
    assert!(!url.contains("guestId"));
    assert!(ws_url(CHAT_WS, Lang::Zh, &Identity::Guest("a b".into())).contains("guestId=a%20b"));
    assert!(ws_url(CHAT_WS, Lang::Zh, &Identity::Token("a b".into())).contains("token=a%20b"));
}

#[test]
fn langs_round_trip() {
    assert_eq!(Lang::from_code("zh"), Lang::Zh);
    assert_eq!(Lang::from_code("xx"), Lang::En);
    assert_eq!(Lang::Ja.label(), "JP");
    assert_eq!(Lang::Zh.label(), "CN");
    assert_eq!(Lang::Ja.code(), "ja");
}

#[test]
fn parses_history_oldest_first() {
    let Some(ChatEvent::History(v)) = parse_event(&fx("history.json")) else { panic!("not history") };
    assert_eq!(v.len(), 3);
    assert_eq!(v[0].display_name, "Ari");
    assert_eq!(v[0].user_level, 12);
    assert!(v[1].is_guest);
    assert!(v[2].is_bot && v[2].bot_name.as_deref() == Some("EvilCop"));
}

#[test]
fn parses_a_reply() {
    let Some(ChatEvent::Message(m)) = parse_event(&fx("reply.json")) else { panic!("not a message") };
    assert_eq!(m.reply_to, Some(ReplyTo { id: "m1".into(), display_name: "Ari".into(), content: "hello".into() }));
    let Some(ChatEvent::Message(m)) = parse_event(&fx("message.json")) else { panic!() };
    assert_eq!(m.reply_to, None);
    assert!(m.is_admin);
}

#[test]
fn parses_deleted_bare_and_wrapped() {
    for t in [
        r#"{"type":"MessageDeleted","payload":"m9"}"#,
        r#"{"type":"MessageDeleted","payload":{"id":"m9"}}"#,
        r#"{"type":"MessageDeleted","payload":{"messageId":"m9"}}"#,
    ] {
        assert_eq!(parse_event(t), Some(ChatEvent::Deleted("m9".into())), "{t}");
    }
}

#[test]
fn parses_purge_count_now_playing_timeout() {
    assert_eq!(parse_event(r#"{"type":"MessagesPurged","payload":null}"#), Some(ChatEvent::Purged));
    assert_eq!(parse_event(r#"{"type":"MessagesPurged"}"#), Some(ChatEvent::Purged));
    assert_eq!(parse_event(r#"{"type":"UserCount","payload":7}"#), Some(ChatEvent::UserCount(7)));
    assert_eq!(parse_event(r#"{"type":"UserCountUpdated","payload":7}"#), Some(ChatEvent::UserCount(7)));
    assert_eq!(
        parse_event(&fx("now_playing.json")),
        Some(ChatEvent::NowPlaying(NowPlaying {
            title: "Test Song".into(),
            artist: "Test Artist".into(),
            art: Some("https://example.test/art.jpg".into()),
            next_title: Some("Next Song".into()),
            next_artist: Some("Next Artist".into()),
        }))
    );
    assert_eq!(
        parse_event(r#"{"type":"UserTimedOut","payload":{"userId":"u1","remainingSeconds":300}}"#),
        Some(ChatEvent::TimedOut { user_id: "u1".into(), remaining_secs: Some(300) })
    );
}

#[test]
fn ignores_unknown_and_malformed() {
    for t in [
        r#"{"type":"Pong"}"#,
        r#"{"type":"UserJoined","payload":{}}"#,
        r#"{"type":"MoreMessageHistory","payload":{"messages":[]}}"#,
        "not json",
        r#"{"type":"ReceiveMessage"}"#,
    ] {
        assert_eq!(parse_event(t), None, "{t}");
    }
}

#[test]
fn missing_fields_default() {
    let Some(ChatEvent::Message(m)) = parse_event(r#"{"type":"ReceiveMessage","payload":{"id":"x","content":"hi"}}"#) else { panic!() };
    assert_eq!(m.user_level, 0);
    assert_eq!(m.reply_to, None);
    assert_eq!(m.content, "hi");
}

#[test]
fn send_frame_shape() {
    let v: Value = serde_json::from_str(&send_frame("hi :wave:", None)).unwrap();
    assert_eq!(v, json!({"type":"SendMessage","payload":{"content":"hi :wave:","replyToId":null}}));
    let v: Value = serde_json::from_str(&send_frame("x", Some("m1"))).unwrap();
    assert_eq!(v["payload"]["replyToId"], "m1");
    assert_eq!(PING_FRAME, r#"{"type":"Ping"}"#);
}

#[test]
fn splits_emotes() {
    let s = set();
    let wave = s.get("wave").unwrap().clone();
    let ok = s.get("ok_hand").unwrap().clone();
    assert_eq!(
        split_emotes("hi :wave::ok_hand: :nope: (:wave:)", &s),
        vec![
            Run::Text("hi ".into()),
            Run::Emote(wave.clone()),
            Run::Emote(ok),
            Run::Text(" :nope: (".into()),
            Run::Emote(wave),
            Run::Text(")".into()),
        ]
    );
    assert_eq!(split_emotes(":sticker:abc-1:", &s), vec![Run::Sticker]);
    assert_eq!(split_emotes("a:b", &s), vec![Run::Text("a:b".into())]);
    assert_eq!(split_emotes("", &s), vec![]);
}

#[test]
fn guest_lines() {
    let s = set();
    assert!(is_guest_line(":wave: :ok_hand:", &s));
    assert!(is_guest_line(":wave:", &s));
    assert!(is_guest_line(" :wave:  ", &s));
    assert!(!is_guest_line("", &s));
    assert!(!is_guest_line("hi :wave:", &s));
    assert!(!is_guest_line(":nope:", &s));
}

#[test]
fn limit_counts_chars() {
    assert!(within_limit(&"é".repeat(300)));
    assert!(!within_limit(&"é".repeat(301)));
    assert_eq!(MAX_CHARS, 300);
}

#[test]
fn emote_set_parses_and_searches() {
    let s = set();
    assert_eq!(s.all().len(), 4);
    assert_eq!(s.get("nourl").unwrap().url, "https://images.neurokaraoke.com/emote/01DDD/1x.webp");
    let hits = s.search("WA", 10);
    assert_eq!(hits[0].name, "wave");
    assert_eq!(hits.len(), 2);
    assert_eq!(s.search("", 2).len(), 2);
}

#[test]
fn initials_of_names() {
    assert_eq!(initials("Ari Bell"), "AB");
    assert_eq!(initials("neuro"), "N");
    assert_eq!(initials(""), "?");
    assert_eq!(initials("  日本 語"), "日語");
}
