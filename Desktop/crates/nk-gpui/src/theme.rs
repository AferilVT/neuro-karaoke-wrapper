use gpui::{linear_color_stop, linear_gradient, rgba, Background, Hsla};
use nk_core::models::Singer;
use nk_core::theme::{self, Palette, ThemeMode};

/// Design tokens transcribed 1:1 from `nk-app/ui/theme.slint`.
#[derive(Clone, Copy)]
pub struct Colors {
    pub primary: Hsla,
    pub primary_light: Hsla,
    pub primary_dark: Hsla,
    pub accent: Hsla,
    pub bg_base: Hsla,
    pub bg_primary: Hsla,
    pub bg_secondary: Hsla,
    pub bg_elevated: Hsla,
    pub bg_hover: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub border_subtle: Hsla,
    pub border_default: Hsla,
    pub border_accent: Hsla,
    pub surface_subtle: Hsla,
    pub primary_soft: Hsla,
    pub primary_softer: Hsla,
    pub accent_soft: Hsla,
}

impl Colors {
    pub fn from_mode(mode: ThemeMode, singer: Singer) -> Self {
        Self::from_palette(theme::resolve(mode, singer))
    }

    pub fn from_palette(p: &Palette) -> Self {
        let primary: Hsla = gpui::rgb(p.primary).into();
        let accent: Hsla = gpui::rgb(p.accent).into();
        let bg_primary: Hsla = gpui::rgb(p.bg_primary).into();
        let bg_elevated: Hsla = gpui::rgb(p.bg_elevated).into();
        let text_muted: Hsla = gpui::rgb(p.text_muted).into();

        Self {
            primary,
            primary_light: gpui::rgb(p.primary_light).into(),
            primary_dark: gpui::rgb(p.primary_dark).into(),
            accent,
            // Matches Slint `bg-primary.darker(0.45)` -> ~1 / 1.45 ≈ 0.69 factor
            bg_base: darken(p.bg_primary, 0.58).into(),
            bg_primary,
            bg_secondary: gpui::rgb(p.bg_secondary).into(),
            bg_elevated,
            bg_hover: gpui::rgb(p.bg_hover).into(),
            text_primary: gpui::rgb(p.text_primary).into(),
            text_secondary: gpui::rgb(p.text_secondary).into(),
            text_muted,
            border_subtle: with_alpha(text_muted, 0.18),
            border_default: with_alpha(text_muted, 0.30),
            border_accent: with_alpha(primary, 0.45),
            surface_subtle: with_alpha(bg_elevated, 0.55),
            primary_soft: with_alpha(primary, 0.14),
            primary_softer: with_alpha(primary, 0.08),
            accent_soft: with_alpha(accent, 0.16),
        }
    }

    pub fn page_glow(&self) -> Background {
        linear_gradient(
            180.0,
            linear_color_stop(with_alpha(self.primary, 0.12), 0.0),
            linear_color_stop(with_alpha(self.primary, 0.0), 1.0),
        )
    }

    pub fn radio_card_bg(&self) -> Background {
        linear_gradient(
            115.0,
            linear_color_stop(with_alpha(self.primary, 0.18), 0.0),
            linear_color_stop(with_alpha(self.accent, 0.18), 1.0),
        )
    }

    pub fn bar_fill(&self) -> Background {
        linear_gradient(
            90.0,
            linear_color_stop(self.primary, 0.0),
            linear_color_stop(self.accent, 1.0),
        )
    }

    pub fn play_btn_bg(&self) -> Background {
        linear_gradient(
            135.0,
            linear_color_stop(self.primary, 0.0),
            linear_color_stop(self.primary_dark, 1.0),
        )
    }

    pub fn play_btn_hover_bg(&self) -> Background {
        linear_gradient(
            135.0,
            linear_color_stop(self.primary_light, 0.0),
            linear_color_stop(self.primary, 1.0),
        )
    }
}

pub fn with_alpha(c: impl Into<Hsla>, alpha: f32) -> Hsla {
    let mut h: Hsla = c.into();
    h.a = alpha;
    h
}

fn darken(hex: u32, factor: f32) -> gpui::Rgba {
    let r = (((hex >> 16) & 0xFF) as f32 * factor).round() as u32;
    let g = (((hex >> 8) & 0xFF) as f32 * factor).round() as u32;
    let b = ((hex & 0xFF) as f32 * factor).round() as u32;
    rgba((r << 24) | (g << 16) | (b << 8) | 0xFF)
}

pub fn transparent() -> Hsla {
    Hsla { h: 0.0, s: 0.0, l: 0.0, a: 0.0 }
}
