use crate::models::Singer;
use regex_lite::Regex;
use std::sync::OnceLock;

/// Classify cover performers for theme/filter purposes only; display text stays verbatim.
pub fn classify(cover_artists: &str) -> Singer {
    static MULTI: OnceLock<Regex> = OnceLock::new();
    let multi = MULTI.get_or_init(|| {
        Regex::new(r"\s(?:&|and|x|with|feat\.?|featuring)\s").expect("static regex")
    });
    let normalized = cover_artists.trim().to_lowercase();
    if normalized.is_empty() {
        return Singer::Neuro;
    }
    let is_multi = normalized.contains("duet")
        || multi.is_match(&normalized)
        || normalized.contains(',')
        || normalized.contains(';');
    if is_multi {
        Singer::Duet
    } else if normalized.contains("evil") {
        Singer::Evil
    } else {
        Singer::Neuro
    }
}
