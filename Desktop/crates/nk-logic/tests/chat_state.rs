use nk_logic::chat_state::*;
use nk_core::chat::{ChatEvent, ChatMessage, Emote, Run};

fn msg(i: usize) -> ChatMessage {
    ChatMessage { id: format!("m{i}"), content: format!("text {i}"), ..Default::default() }
}

fn emote() -> Emote {
    Emote { id: "01AAA".into(), name: "wave".into(), url: "https://example.test/1x.webp".into() }
}

#[test]
fn history_replaces_and_keeps_the_last_200() {
    let mut log = ChatLog::default();
    log.apply(&ChatEvent::Message(msg(999)));
    let c = log.apply(&ChatEvent::History((0..250).map(msg).collect()));
    assert_eq!(c, Change::Reset);
    assert_eq!(log.messages().len(), MAX_MESSAGES);
    assert_eq!(log.messages()[0].id, "m50");
    assert_eq!(log.messages()[199].id, "m249");
}

#[test]
fn new_messages_drop_the_oldest_past_200() {
    let mut log = ChatLog::default();
    log.apply(&ChatEvent::History((0..199).map(msg).collect()));
    assert_eq!(log.apply(&ChatEvent::Message(msg(500))), Change::Appended { dropped_front: 0, added: 1 });
    assert_eq!(log.apply(&ChatEvent::Message(msg(501))), Change::Appended { dropped_front: 1, added: 1 });
    assert_eq!(log.messages().len(), 200);
    assert_eq!(log.messages()[0].id, "m1");
}

#[test]
fn delete_marks_in_place() {
    let mut log = ChatLog::default();
    log.apply(&ChatEvent::History((0..5).map(msg).collect()));
    assert_eq!(log.apply(&ChatEvent::Deleted("m3".into())), Change::Updated(3));
    assert!(log.messages()[3].is_deleted);
    assert_eq!(log.apply(&ChatEvent::Deleted("nope".into())), Change::None);
}

#[test]
fn purge_clears() {
    let mut log = ChatLog::default();
    log.apply(&ChatEvent::History((0..5).map(msg).collect()));
    assert_eq!(log.apply(&ChatEvent::Purged), Change::Reset);
    assert!(log.messages().is_empty());
    assert_eq!(log.apply(&ChatEvent::UserCount(3)), Change::None);
}

#[test]
fn pending_confirmed_by_echo_and_fails_after_5s() {
    let mut p = Some(Pending { content: ":wave:".into(), sent_at: 100, user_id: Some("u1".into()) });
    assert!(!confirm_pending(&mut p, &ChatMessage { content: "other".into(), user_id: "u1".into(), ..Default::default() }));
    assert!(p.is_some());
    assert!(!pending_failed(&p, 104));
    assert!(pending_failed(&p, 105));
    assert!(confirm_pending(&mut p, &ChatMessage { content: ":wave:".into(), user_id: "u1".into(), ..Default::default() }));
    assert!(p.is_none());
    assert!(!pending_failed(&None, 1000));
}

#[test]
fn times_are_local() {
    assert_eq!(chat_time("2026-11-25T12:04:59.123Z", 7200), "14:04");
    assert_eq!(chat_time("2026-11-25T23:30:00Z", 3600), "00:30");
    assert_eq!(chat_time("2026-11-25T00:10:00Z", -3600), "23:10");
    assert_eq!(chat_time("bad", 0), "");
}

#[test]
fn layout_wraps_words_and_emotes() {
    let e = emote();
    let lines = layout_runs(&[Run::Text("aaaa bbbb cccc".into()), Run::Emote(e.clone())], 60, 6, 24);
    assert_eq!(lines, vec![vec![Run::Text("aaaa bbbb ".into())], vec![Run::Text("cccc".into()), Run::Emote(e)]]);
}

#[test]
fn layout_places_every_run_once() {
    let long = "x".repeat(500);
    let mut runs: Vec<Run> = (0..40).map(|_| Run::Emote(emote())).collect();
    runs.push(Run::Text(format!(" {long} ")));
    runs.push(Run::Sticker);
    let lines = layout_runs(&runs, 300, 7, 24);
    let emotes = lines.iter().flatten().filter(|r| matches!(r, Run::Emote(_))).count();
    assert_eq!(emotes, 40);
    let with_long: Vec<_> = lines.iter().filter(|l| l.iter().any(|r| matches!(r, Run::Text(t) if t.contains(&long)))).collect();
    assert_eq!(with_long.len(), 1);
    assert_eq!(with_long[0].len(), 1);
    assert!(lines.iter().flatten().any(|r| *r == Run::Sticker));
    assert!(lines.iter().all(|l| !l.is_empty()));
    assert!(layout_runs(&[], 300, 7, 24).is_empty());
}

#[test]
fn bot_names() {
    let bot = |n: &str| ChatMessage { is_bot: true, bot_name: Some(n.into()), ..Default::default() };
    assert_eq!(name_kind(&bot("NeuroCop")), 2);
    assert_eq!(name_kind(&bot("EvilCop")), 3);
    assert_eq!(name_kind(&ChatMessage { is_admin: true, ..Default::default() }), 1);
    assert_eq!(name_kind(&ChatMessage::default()), 0);
}

#[test]
fn stale_connection_events_are_ignored() {
    assert!(!is_current(3, 4));
    assert!(is_current(4, 4));
}

#[test]
fn local_offset_is_a_real_time_zone() {
    let o = nk_logic::platform::local_utc_offset_secs();
    assert!((-14 * 3600..=14 * 3600).contains(&o), "{o}");
    assert_eq!(o % 900, 0);
}

#[test]
fn a_refused_token_is_not_tried_again() {
    use nk_core::chat::Identity;
    assert_eq!(chat_identity(Some("t1"), "g", Some("t1")), Identity::Guest("g".into()));
    assert_eq!(chat_identity(Some("t2"), "g", Some("t1")), Identity::Token("t2".into()));
    assert_eq!(chat_identity(Some("t1"), "g", None), Identity::Token("t1".into()));
    assert_eq!(chat_identity(None, "g", Some("t1")), Identity::Guest("g".into()));
}

#[test]
fn holding_keeps_old_rows_until_released() {
    let mut log = ChatLog::default();
    log.apply(&ChatEvent::History((0..200).map(msg).collect()));
    assert_eq!(log.set_hold(true), 0);
    for i in 0..10 {
        assert_eq!(log.apply(&ChatEvent::Message(msg(300 + i))), Change::Appended { dropped_front: 0, added: 1 });
    }
    assert_eq!(log.messages().len(), 210);
    assert_eq!(log.set_hold(false), 10);
    assert_eq!(log.messages().len(), 200);
    assert_eq!(log.messages()[0].id, "m10");
}

#[test]
fn holding_still_has_a_hard_cap() {
    let mut log = ChatLog::default();
    log.set_hold(true);
    for i in 0..HELD_MAX + 5 {
        log.apply(&ChatEvent::Message(msg(i)));
    }
    assert_eq!(log.messages().len(), HELD_MAX);
}

#[test]
fn someone_else_sending_the_same_text_does_not_confirm_ours() {
    let mut p = Some(Pending { content: "hi".into(), sent_at: 100, user_id: Some("u1".into()) });
    assert!(!confirm_pending(&mut p, &ChatMessage { content: "hi".into(), user_id: "u2".into(), ..Default::default() }));
    assert!(p.is_some());
    assert!(confirm_pending(&mut p, &ChatMessage { content: "hi".into(), user_id: "u1".into(), ..Default::default() }));
}

#[test]
fn a_guest_line_is_confirmed_only_by_a_guest_echo() {
    let mut p = Some(Pending { content: ":wave:".into(), sent_at: 100, user_id: None });
    assert!(!confirm_pending(&mut p, &ChatMessage { content: ":wave:".into(), user_id: "u2".into(), ..Default::default() }));
    assert!(confirm_pending(&mut p, &ChatMessage { content: ":wave:".into(), is_guest: true, ..Default::default() }));
}

#[test]
fn wide_characters_take_two_widths() {
    // "aaaa " is 5 x 7 = 35 px; three CJK characters are 3 x 14 = 42 px; 77 > 60 wraps.
    let lines = layout_runs(&[Run::Text("aaaa \u{65E5}\u{672C}\u{8A9E}".into())], 60, 7, 24);
    assert_eq!(lines.len(), 2, "{lines:?}");
    // The same count of Latin letters still fits on one line.
    assert_eq!(layout_runs(&[Run::Text("aaaa bbb".into())], 60, 7, 24).len(), 1);
}

#[test]
fn reconnect_history_while_held_is_merged_not_replaced() {
    let mut log = ChatLog::default();
    log.apply(&ChatEvent::History((1..=3).map(msg).collect()));
    log.set_hold(true);
    let change = log.apply(&ChatEvent::History((2..=5).map(msg).collect()));
    assert_eq!(change, Change::Appended { dropped_front: 0, added: 2 });
    let ids: Vec<&str> = log.messages().iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["m1", "m2", "m3", "m4", "m5"]);
}

#[test]
fn reconnect_history_at_the_bottom_still_replaces() {
    let mut log = ChatLog::default();
    log.apply(&ChatEvent::History((1..=3).map(msg).collect()));
    assert_eq!(log.apply(&ChatEvent::History((7..=8).map(msg).collect())), Change::Reset);
    assert_eq!(log.messages().len(), 2);
}

#[test]
fn anim_budget_is_given_back() {
    let b = AnimBudget::new(1000);
    assert_eq!(b.left(), 1000);
    b.spend(600);
    assert_eq!(b.left(), 400);
    b.give_back(600);
    assert_eq!(b.left(), 1000);
    b.give_back(50); // never above the total
    assert_eq!(b.left(), 1000);
}
