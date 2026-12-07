use nk_logic::shortcuts::{shortcut, Mods, Shortcut};

const LEFT: &str = "\u{F702}";
const RIGHT: &str = "\u{F703}";
const UP: &str = "\u{F700}";
const DOWN: &str = "\u{F701}";
const F11: &str = "\u{F70E}";
const ESC: &str = "\u{1b}";

fn plain(k: &str) -> Option<Shortcut> {
    shortcut(k, Mods::default())
}

fn ctrl(k: &str) -> Option<Shortcut> {
    shortcut(k, Mods { ctrl: true, ..Mods::default() })
}

#[test]
fn transport_keys() {
    assert_eq!(plain(" "), Some(Shortcut::PlayPause));
    assert_eq!(plain(LEFT), Some(Shortcut::Seek(-5)));
    assert_eq!(plain(RIGHT), Some(Shortcut::Seek(5)));
    assert_eq!(ctrl(LEFT), Some(Shortcut::Previous));
    assert_eq!(ctrl(RIGHT), Some(Shortcut::Next));
    assert_eq!(ctrl(UP), Some(Shortcut::Volume(5)));
    assert_eq!(ctrl(DOWN), Some(Shortcut::Volume(-5)));
    assert_eq!(plain("m"), Some(Shortcut::Mute));
    assert_eq!(plain("M"), Some(Shortcut::Mute), "with caps lock");
    assert_eq!(ctrl("s"), Some(Shortcut::Shuffle));
    assert_eq!(ctrl("r"), Some(Shortcut::Repeat));
}

#[test]
fn navigation_keys() {
    assert_eq!(plain("q"), Some(Shortcut::Queue));
    assert_eq!(ctrl("f"), Some(Shortcut::Search));
    assert_eq!(ctrl(","), Some(Shortcut::Settings));
    assert_eq!(plain(F11), Some(Shortcut::Fullscreen));
    assert_eq!(plain(ESC), Some(Shortcut::Escape));
}

#[test]
fn other_combinations_are_left_alone() {
    // Plain arrows up/down scroll lists; letters without their modifier do nothing; Alt and
    // Ctrl+Shift combinations belong to the OS or other apps.
    assert_eq!(plain(UP), None);
    assert_eq!(plain("s"), None);
    assert_eq!(plain("f"), None);
    assert_eq!(ctrl("m"), None);
    assert_eq!(ctrl(" "), None);
    assert_eq!(shortcut(" ", Mods { alt: true, ..Mods::default() }), None);
    assert_eq!(shortcut("s", Mods { ctrl: true, shift: true, ..Mods::default() }), None);
    assert_eq!(shortcut(LEFT, Mods { shift: true, ..Mods::default() }), None);
    assert_eq!(shortcut("f", Mods { ctrl: true, meta: true, ..Mods::default() }), None);
}

#[test]
fn ctrl_letters_sent_as_control_characters() {
    assert_eq!(ctrl("\u{13}"), Some(Shortcut::Shuffle));
    assert_eq!(ctrl("\u{6}"), Some(Shortcut::Search));
    assert_eq!(ctrl("\u{12}"), Some(Shortcut::Repeat));
}
