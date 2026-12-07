//! Pure formatting and filtering helpers for the Profile & Badge Collection screen.
use nk_core::api::profile::Badge;

/// Formats an integer with thousands commas (`15756` -> `"15,756"`).
pub fn format_number(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Formats bytes in MiB with one decimal place (`1_000_000_000` -> `"953.7 MB"`).
pub fn format_mb(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    format!("{mb:.1} MB")
}

/// `"27003 / 27231 XP"`, or `"27003 XP"` when `xp_to_next` is 0.
pub fn xp_label(total_xp: u32, xp_to_next: u32) -> String {
    if xp_to_next == 0 {
        format!("{total_xp} XP")
    } else {
        format!("{total_xp} / {} XP", total_xp.saturating_add(xp_to_next))
    }
}

pub fn ratio(used: u64, max: u64) -> f32 {
    if max == 0 {
        0.0
    } else {
        (used as f64 / max as f64).clamp(0.0, 1.0) as f32
    }
}

pub fn rarity_label(rarity: u8) -> &'static str {
    match rarity {
        1 => "Rare",
        2 => "Epic",
        3 => "Legendary",
        _ => "Common",
    }
}

pub fn rarity_stars(rarity: u8) -> &'static str {
    match rarity {
        1 => "★★",
        2 => "★★★",
        3 => "★★★★",
        _ => "★",
    }
}

/// Filter index: 0 = All, 1 = Common (0), 2 = Rare (1), 3 = Epic (2), 4 = Legendary (3).
pub fn filter_badges(badges: &[Badge], filter: i32) -> Vec<usize> {
    badges
        .iter()
        .enumerate()
        .filter(|(_, b)| match filter {
            1 => b.rarity == 0,
            2 => b.rarity == 1,
            3 => b.rarity == 2,
            4 => b.rarity == 3,
            _ => true,
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn badge_requirement_text(b: &Badge) -> String {
    if !b.requirement.trim().is_empty() {
        b.requirement.trim().to_owned()
    } else if !b.description.trim().is_empty() {
        b.description.trim().to_owned()
    } else {
        "Keep listening to unlock this badge.".to_owned()
    }
}
