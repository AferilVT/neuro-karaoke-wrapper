//! Keyboard shortcuts: which key (as Slint's `KeyEvent.text`) does what. The window-wide
//! FocusScope in app.slint asks here for keys nothing else took.

/// Modifier keys held with a key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    PlayPause,
    /// Seconds to seek by.
    Seek(i32),
    Previous,
    Next,
    /// Volume change in percent.
    Volume(i32),
    Mute,
    Shuffle,
    Repeat,
    Queue,
    Search,
    Settings,
    Fullscreen,
    Escape,
}

const UP: &str = "\u{F700}";
const DOWN: &str = "\u{F701}";
const LEFT: &str = "\u{F702}";
const RIGHT: &str = "\u{F703}";
const F11: &str = "\u{F70E}";
const ESC: &str = "\u{1b}";

pub fn shortcut(key: &str, m: Mods) -> Option<Shortcut> {
    if m.alt || m.meta || m.shift {
        return None;
    }
    // Ctrl+letter can arrive as its control character (Ctrl+S = U+0013).
    let key = match key.chars().collect::<Vec<_>>()[..] {
        [c @ '\u{1}'..='\u{1a}'] if m.ctrl => char::from(b'a' + (c as u8 - 1)).to_string(),
        _ => key.to_lowercase(),
    };
    Some(if m.ctrl {
        match key.as_str() {
            LEFT => Shortcut::Previous,
            RIGHT => Shortcut::Next,
            UP => Shortcut::Volume(5),
            DOWN => Shortcut::Volume(-5),
            "s" => Shortcut::Shuffle,
            "r" => Shortcut::Repeat,
            "f" => Shortcut::Search,
            "," => Shortcut::Settings,
            _ => return None,
        }
    } else {
        match key.as_str() {
            " " => Shortcut::PlayPause,
            LEFT => Shortcut::Seek(-5),
            RIGHT => Shortcut::Seek(5),
            "m" => Shortcut::Mute,
            "q" => Shortcut::Queue,
            F11 => Shortcut::Fullscreen,
            ESC => Shortcut::Escape,
            _ => return None,
        }
    })
}
