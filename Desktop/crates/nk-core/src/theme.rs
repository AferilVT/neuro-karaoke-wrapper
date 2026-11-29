//! The site's three palettes (spec token table) and how a mode picks one.
use crate::models::Singer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// Follow the current song's performer.
    #[default]
    Auto,
    Neuro,
    Evil,
    Twins,
}

impl ThemeMode {
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Neuro,
            Self::Neuro => Self::Evil,
            Self::Evil => Self::Twins,
            Self::Twins => Self::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Neuro => "Neuro",
            Self::Evil => "Evil",
            Self::Twins => "Twins",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Neuro => "neuro",
            Self::Evil => "evil",
            Self::Twins => "twins",
        }
    }

    /// Settings chip order: Auto, Neuro, Evil, Twins.
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Neuro,
            2 => Self::Evil,
            3 => Self::Twins,
            _ => Self::Auto,
        }
    }

    pub fn index(self) -> i32 {
        self as i32
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Auto, Self::Neuro, Self::Evil, Self::Twins].into_iter().find(|m| m.as_str() == s)
    }
}

/// Colours as 0xRRGGBB.
#[derive(Debug, PartialEq, Eq)]
pub struct Palette {
    pub primary: u32,
    pub primary_light: u32,
    pub primary_dark: u32,
    pub accent: u32,
    pub accent_light: u32,
    pub bg_primary: u32,
    pub bg_secondary: u32,
    pub bg_elevated: u32,
    pub bg_hover: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
}

pub static NEURO: Palette = Palette {
    primary: 0x00D9FF,
    primary_light: 0x5CE1FF,
    primary_dark: 0x00B8D4,
    accent: 0xFF6B9D,
    accent_light: 0xFFB3D1,
    bg_primary: 0x0A0E1A,
    bg_secondary: 0x141B2D,
    bg_elevated: 0x1E2A42,
    bg_hover: 0x2A3A58,
    text_primary: 0xFFFFFF,
    text_secondary: 0xA8B9D9,
    text_muted: 0x6B7A98,
};

pub static EVIL: Palette = Palette {
    primary: 0xFF0066,
    primary_light: 0xFF3385,
    primary_dark: 0xCC0052,
    accent: 0x9D00FF,
    accent_light: 0xB84DFF,
    bg_primary: 0x0D0208,
    bg_secondary: 0x1A0B14,
    bg_elevated: 0x2A1220,
    bg_hover: 0x3D1A2E,
    text_primary: 0xFFFFFF,
    text_secondary: 0xE0A3C7,
    text_muted: 0x8A5A73,
};

pub static TWINS: Palette = Palette {
    primary: 0x9D5CFF,
    primary_light: 0xB98AFF,
    primary_dark: 0x7A3FD9,
    accent: 0xFF6B9D,
    accent_light: 0x5CE1FF,
    bg_primary: 0x0A0814,
    bg_secondary: 0x150F23,
    bg_elevated: 0x221A35,
    bg_hover: 0x2F2345,
    text_primary: 0xFFFFFF,
    text_secondary: 0xC5B3E0,
    text_muted: 0x7A6B98,
};

pub fn resolve(mode: ThemeMode, singer: Singer) -> &'static Palette {
    match (mode, singer) {
        (ThemeMode::Neuro, _) | (ThemeMode::Auto, Singer::Neuro) => &NEURO,
        (ThemeMode::Evil, _) | (ThemeMode::Auto, Singer::Evil) => &EVIL,
        (ThemeMode::Twins, _) | (ThemeMode::Auto, Singer::Duet) => &TWINS,
    }
}
