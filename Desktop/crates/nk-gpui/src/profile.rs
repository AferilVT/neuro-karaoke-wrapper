//! Profile & Badge Collection on the shared `nk_logic::profile_state` helpers: loading, the
//! "Couldn't load your profile" state with Retry, an expired sign-in, and which badge the
//! inspector shows.
use crate::app::NeuroApp;
use crate::phase2_state::P2Msg;
use nk_core::api::profile::{self, Badge, ProfileResponse, UploadLimits};
use nk_core::NkError;
use nk_logic::profile_state::filter_badges;

/// A finished profile load (`gen` drops replies for an older request or account).
pub struct ProfileLoad {
    pub gen: u64,
    pub res: Result<ProfileResponse, NkError>,
    pub limits: Result<UploadLimits, NkError>,
}

/// The badge the inspector shows: the chosen one while it's in view, else the first unlocked
/// one in view, else the first in view.
pub fn shown_badge(badges: &[Badge], filtered: &[usize], chosen: Option<usize>) -> Option<usize> {
    chosen
        .filter(|i| filtered.contains(i))
        .or_else(|| filtered.iter().copied().find(|&i| badges.get(i).is_some_and(|b| b.unlocked)))
        .or_else(|| filtered.first().copied())
}

/// "Progress: 1,200 / 5,000" for a locked badge with a target; "" otherwise.
pub fn progress_text(b: &Badge) -> String {
    use nk_logic::profile_state::format_number;
    if !b.unlocked && b.condition_value > 0 {
        format!("Progress: {} / {}", format_number(b.current_progress), format_number(b.condition_value))
    } else {
        String::new()
    }
}

impl NeuroApp {
    pub fn refresh_profile(&mut self) {
        let Some(token) = self.p2.token() else { return };
        self.p2.profile_gen += 1;
        let gen = self.p2.profile_gen;
        self.p2.profile_loading = true;
        self.p2.profile_error = None;
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-prof".into()).spawn(move || {
            let res = profile::fetch_profile(&client, &token);
            let limits = profile::fetch_upload_limits(&client, &token);
            let _ = tx.send(P2Msg::ProfileLoaded(ProfileLoad { gen, res, limits }));
        });
    }

    pub fn on_profile_loaded(&mut self, load: ProfileLoad) {
        if load.gen != self.p2.profile_gen || !self.p2.signed_in() {
            return;
        }
        self.p2.profile_loading = false;
        if matches!(load.res, Err(NkError::Http(401))) || matches!(load.limits, Err(NkError::Http(401))) {
            self.p2.lib.sign_out_expired();
            self.after_sign_out();
            return;
        }
        match load.res {
            Ok(r) => {
                self.p2.profile = Some(r.profile);
                self.p2.badges = r.badges;
                self.p2.profile_error = None;
            }
            Err(e) => self.p2.profile_error = Some(e.to_string()),
        }
        if let Ok(lim) = load.limits {
            self.p2.upload_limits = Some(lim);
        }
    }

    pub fn profile_retry(&mut self) {
        if !self.p2.profile_loading {
            self.refresh_profile();
        }
    }

    /// Badge indices in the current rarity filter.
    pub fn profile_filtered(&self) -> Vec<usize> {
        filter_badges(&self.p2.badges, self.p2.badge_rarity_filter)
    }

    pub fn profile_shown_badge(&self) -> Option<usize> {
        shown_badge(&self.p2.badges, &self.profile_filtered(), self.p2.selected_badge)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn badge(unlocked: bool, cur: u32, target: u32) -> Badge {
        Badge { unlocked, current_progress: cur, condition_value: target, ..Badge::default() }
    }

    #[test]
    fn inspector_prefers_the_choice_then_the_first_unlocked() {
        let b = vec![badge(false, 0, 0), badge(true, 0, 0), badge(true, 0, 0)];
        assert_eq!(shown_badge(&b, &[0, 1, 2], None), Some(1));
        assert_eq!(shown_badge(&b, &[0, 1, 2], Some(2)), Some(2));
        // A choice the filter hides falls back.
        assert_eq!(shown_badge(&b, &[0, 1], Some(2)), Some(1));
        assert_eq!(shown_badge(&b, &[0], None), Some(0));
        assert_eq!(shown_badge(&b, &[], Some(1)), None);
    }

    #[test]
    fn progress_shows_only_for_locked_badges_with_a_target() {
        assert_eq!(progress_text(&badge(false, 1200, 5000)), "Progress: 1,200 / 5,000");
        assert_eq!(progress_text(&badge(true, 5000, 5000)), "");
        assert_eq!(progress_text(&badge(false, 0, 0)), "");
    }
}
