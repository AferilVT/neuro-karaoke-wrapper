//! Profile screen (`Screen::Profile = 16`) and sidebar user chip state:
//! fetches `/api/badge/profile` (level, XP, coins, badges, custom avatar) and
//! `/api/user/upload-limits` (4 storage & limits cards). Badge artwork is decoded lazily
//! through the shared `ImageLoader` and released on `profile_leave()`.
use crate::app::{post, App};
use crate::images::{to_slint, PINNED};
use crate::screens::Screen;
use crate::ProfileBadgeCell;
use nk_app::profile_state::{
    badge_requirement_text, filter_badges, format_mb, format_number, rarity_label, rarity_stars, ratio, xp_label,
};
use nk_app::state::Session;
use nk_core::api::profile::{self, Badge, ProfileResponse, UploadLimits};
use nk_core::chat::initials;
use nk_core::images::{Rgba, ThumbSize};
use nk_core::NkError;
use slint::{Image, Model, ModelRc, SharedString, VecModel};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

#[derive(Default)]
pub struct ProfileState {
    gen: u64,
    img_gen: u64,
    data: Option<ProfileResponse>,
    limits: Option<UploadLimits>,
    rarity_filter: i32,
    filtered: Vec<usize>,
    selected: Option<usize>,
    badge_model: Option<Rc<VecModel<ProfileBadgeCell>>>,
    badge_icons: HashMap<String, Image>,
    badge_requested: HashSet<String>,
    custom_avatar_url: Option<String>,
    loading: bool,
    error: Option<String>,
}

impl ProfileState {
    /// The signed-in user's profile, once loaded.
    pub(crate) fn user(&self) -> Option<&profile::UserProfile> {
        self.data.as_ref().map(|d| &d.profile)
    }
}

impl App {
    pub fn open_profile(&mut self) {
        if let Some(w) = self.ui() {
            w.set_user_menu_open(false);
        }
        if self.library.st.token().is_none() {
            self.navigate(Screen::Library);
            return;
        }
        self.navigate(Screen::Profile);
    }

    pub fn profile_open_sign_in(&mut self) {
        if let Some(w) = self.ui() {
            w.set_user_menu_open(false);
        }
        self.navigate(Screen::Library);
    }

    /// Called right after sign-in / session restore: populate sidebar chip & prefetch profile
    /// so the sidebar level pill and custom avatar appear immediately.
    pub(crate) fn profile_on_signed_in(&mut self) {
        let Some((name, token)) = (match &self.library.st.session {
            Session::SignedIn { token, claims } => Some((claims.username.clone(), token.clone())),
            _ => None,
        }) else {
            return;
        };
        if let Some(w) = self.ui() {
            w.set_sidebar_signed_in(true);
            w.set_sidebar_user_name(name.as_str().into());
            w.set_sidebar_user_initials(initials(&name).into());
            w.set_sidebar_user_level(self.profile.data.as_ref().map_or(0, |d| d.profile.level as i32));
        }
        self.profile_fetch(token, false);
    }

    /// Called on sign-out / 401 expiry: drop all cached profile data and icons.
    pub(crate) fn profile_on_signed_out(&mut self) {
        let gen = self.profile.gen + 1;
        let img_gen = self.profile.img_gen + 1;
        self.profile = ProfileState { gen, img_gen, ..Default::default() };
        if let Some(w) = self.ui() {
            w.set_user_menu_open(false);
            w.set_sidebar_signed_in(false);
            w.set_sidebar_user_name(SharedString::new());
            w.set_sidebar_user_initials(SharedString::new());
            w.set_sidebar_user_level(0);
            w.set_pf_badges(ModelRc::default());
            w.set_pf_sel_icon(Image::default());
            w.set_pf_has_selected(false);
            w.set_pf_load_state(0);
        }
    }

    pub(crate) fn profile_enter(&mut self) {
        if let Some(w) = self.ui() {
            w.set_user_menu_open(false);
        }
        let Some(token) = self.library.st.token().map(str::to_owned) else {
            return;
        };
        if self.profile.data.is_some() {
            self.profile_render();
        }
        self.profile_fetch(token, true);
    }

    pub(crate) fn profile_leave(&mut self) {
        self.profile.img_gen += 1;
        self.profile.badge_icons.clear();
        self.profile.badge_requested.clear();
        self.profile.badge_model = None;
        if let Some(w) = self.ui() {
            w.set_pf_badges(ModelRc::default());
            w.set_pf_sel_icon(Image::default());
        }
    }

    pub fn profile_retry(&mut self) {
        let Some(token) = self.library.st.token().map(str::to_owned) else { return };
        self.profile_fetch(token, true);
    }

    fn profile_fetch(&mut self, token: String, include_limits: bool) {
        self.profile.gen += 1;
        let gen = self.profile.gen;
        self.profile.loading = true;
        self.profile.error = None;
        if self.screen == Screen::Profile && self.profile.data.is_none() {
            if let Some(w) = self.ui() {
                w.set_pf_load_state(0);
            }
        }
        let client = self.client.clone();
        std::thread::spawn(move || {
            let prof = profile::fetch_profile(&client, &token);
            let limits = if include_limits { Some(profile::fetch_upload_limits(&client, &token)) } else { None };
            post(move |app| app.on_profile_loaded(gen, prof, limits));
        });
    }

    fn on_profile_loaded(
        &mut self,
        gen: u64,
        prof: Result<ProfileResponse, NkError>,
        limits: Option<Result<UploadLimits, NkError>>,
    ) {
        if gen != self.profile.gen || self.library.st.token().is_none() {
            return;
        }
        self.profile.loading = false;
        let unauthorized = matches!(prof, Err(NkError::Http(401)))
            || matches!(limits, Some(Err(NkError::Http(401))));
        if unauthorized {
            self.library_unauthorized();
            return;
        }
        match prof {
            Ok(data) => {
                let display_name = if data.profile.display_name.is_empty() {
                    match &self.library.st.session {
                        Session::SignedIn { claims, .. } => claims.username.clone(),
                        _ => String::new(),
                    }
                } else {
                    data.profile.display_name.clone()
                };
                if let Some(w) = self.ui() {
                    w.set_sidebar_user_name(display_name.as_str().into());
                    w.set_sidebar_user_initials(initials(&display_name).into());
                    w.set_sidebar_user_level(data.profile.level as i32);
                }
                if let Some(url) = data.profile.avatar_url.clone() {
                    if self.profile.custom_avatar_url.as_deref() != Some(url.as_str()) {
                        self.profile.custom_avatar_url = Some(url.clone());
                        let width = ThumbSize::Card.decode_width(self.scale);
                        let pgen = self.profile.gen;
                        self.loader.request(url, width, PINNED, move |rgba| {
                            post(move |app| app.on_profile_avatar(pgen, rgba))
                        });
                    }
                }
                self.profile.data = Some(data);
                self.profile.error = None;
            }
            Err(e) => {
                self.profile.error = Some(e.to_string());
            }
        }
        if let Some(Ok(lim)) = limits {
            self.profile.limits = Some(lim);
        }
        if self.screen == Screen::Profile {
            self.profile_render();
        }
    }

    fn on_profile_avatar(&mut self, gen: u64, rgba: Rgba) {
        if gen == self.profile.gen && self.library.st.token().is_some() {
            if let Some(w) = self.ui() {
                w.set_lib_avatar(to_slint(&rgba));
            }
        }
    }

    pub fn profile_set_rarity_filter(&mut self, filter: i32) {
        let clamped = filter.clamp(0, 4);
        if self.profile.rarity_filter == clamped {
            return;
        }
        self.profile.rarity_filter = clamped;
        self.profile_rebuild_badges();
    }

    pub fn profile_select_badge(&mut self, filtered_row: usize) {
        let Some(&idx) = self.profile.filtered.get(filtered_row) else { return };
        self.profile.selected = Some(idx);
        self.profile_render_selected();
    }

    fn profile_render(&mut self) {
        let Some(w) = self.ui() else { return };
        let Some(data) = self.profile.data.clone() else {
            if let Some(err) = &self.profile.error {
                w.set_pf_error(err.as_str().into());
                w.set_pf_load_state(2);
            } else {
                w.set_pf_load_state(0);
            }
            return;
        };
        let p = &data.profile;
        let name = if p.display_name.is_empty() {
            match &self.library.st.session {
                Session::SignedIn { claims, .. } => claims.username.clone(),
                _ => "User".to_owned(),
            }
        } else {
            p.display_name.clone()
        };
        w.set_pf_display_name(name.as_str().into());
        w.set_pf_initials(initials(&name).into());
        w.set_pf_level(p.level as i32);
        w.set_pf_unlocked_label(format!("{} Unlocked Badges", p.unlocked_badges).into());
        w.set_pf_neuro_coins(format_number(p.neuro_coin).into());
        w.set_pf_evil_coins(format_number(p.evil_coin).into());
        w.set_pf_twins_coins(format_number(p.twins_coin).into());
        w.set_pf_xp_progress(p.level_progress);
        w.set_pf_xp_label(xp_label(p.total_xp, p.xp_to_next_level).into());

        // Storage & Limits
        let lim = self.profile.limits.clone().unwrap_or_default();
        w.set_pf_songs_value(lim.current_song_count.to_string().into());
        w.set_pf_songs_max(if lim.max_songs > 0 { lim.max_songs.to_string().into() } else { SharedString::new() });
        w.set_pf_songs_progress(ratio(lim.current_song_count as u64, lim.max_songs as u64));
        w.set_pf_storage_value(format_mb(lim.used_storage_bytes).into());
        w.set_pf_storage_max(if lim.max_storage_bytes > 0 { format_mb(lim.max_storage_bytes).into() } else { SharedString::new() });
        w.set_pf_storage_progress(ratio(lim.used_storage_bytes, lim.max_storage_bytes));
        w.set_pf_playlists_value(lim.current_playlist_count.to_string().into());
        w.set_pf_playlists_max(if lim.playlist_limit > 0 { lim.playlist_limit.to_string().into() } else { SharedString::new() });
        w.set_pf_playlists_progress(ratio(lim.current_playlist_count as u64, lim.playlist_limit as u64));
        w.set_pf_per_playlist_value(lim.song_per_playlist_limit.to_string().into());

        // Collection progress
        w.set_pf_collection_label(format!("{} / {}", p.unlocked_badges, p.total_badges).into());
        w.set_pf_collection_progress(ratio(p.unlocked_badges as u64, p.total_badges as u64));
        w.set_pf_rarity_filter(self.profile.rarity_filter);
        w.set_pf_load_state(1);

        self.profile_rebuild_badges();
    }

    fn profile_rebuild_badges(&mut self) {
        let Some(badges) = self.profile.data.as_ref().map(|d| d.badges.clone()) else { return };
        let filtered = filter_badges(&badges, self.profile.rarity_filter);
        self.profile.filtered = filtered.clone();
        // Keep current selection if still in filtered view; else pick first unlocked, else first item.
        let keep = self.profile.selected.filter(|idx| filtered.contains(idx));
        self.profile.selected = keep
            .or_else(|| filtered.iter().copied().find(|&i| badges[i].unlocked))
            .or_else(|| filtered.first().copied());

        let cells: Vec<ProfileBadgeCell> = filtered
            .iter()
            .map(|&i| {
                let b = &badges[i];
                let icon = if b.unlocked { self.profile_badge_icon(b) } else { Image::default() };
                ProfileBadgeCell {
                    id: b.id.as_str().into(),
                    name: b.name.as_str().into(),
                    rarity: b.rarity as i32,
                    stars: rarity_stars(b.rarity).into(),
                    unlocked: b.unlocked,
                    icon,
                }
            })
            .collect();
        let model = Rc::new(VecModel::from(cells));
        self.profile.badge_model = Some(model.clone());
        if let Some(w) = self.ui() {
            w.set_pf_rarity_filter(self.profile.rarity_filter);
            w.set_pf_badges(ModelRc::from(model));
        }
        self.profile_render_selected();
    }

    fn profile_render_selected(&mut self) {
        let Some(w) = self.ui() else { return };
        let sel_filtered = self
            .profile
            .selected
            .and_then(|orig| self.profile.filtered.iter().position(|&i| i == orig))
            .map_or(-1, |pos| pos as i32);
        w.set_pf_selected_index(sel_filtered);
        let Some(badge) = self
            .profile
            .selected
            .and_then(|i| self.profile.data.as_ref()?.badges.get(i))
            .cloned()
        else {
            w.set_pf_has_selected(false);
            w.set_pf_sel_icon(Image::default());
            return;
        };
        let icon = if badge.unlocked { self.profile_badge_icon(&badge) } else { Image::default() };
        let progress_text = if !badge.unlocked && badge.condition_value > 0 {
            format!("Progress: {} / {}", format_number(badge.current_progress), format_number(badge.condition_value))
        } else {
            String::new()
        };
        w.set_pf_has_selected(true);
        w.set_pf_sel_name(badge.name.as_str().into());
        w.set_pf_sel_rarity(badge.rarity as i32);
        w.set_pf_sel_rarity_label(rarity_label(badge.rarity).into());
        w.set_pf_sel_stars(rarity_stars(badge.rarity).into());
        w.set_pf_sel_unlocked(badge.unlocked);
        w.set_pf_sel_icon(icon);
        w.set_pf_sel_requirement(badge_requirement_text(&badge).into());
        w.set_pf_sel_progress_text(progress_text.into());
    }

    fn profile_badge_icon(&mut self, b: &Badge) -> Image {
        let Some(url) = b.icon_url.as_ref() else { return Image::default() };
        if let Some(img) = self.profile.badge_icons.get(url) {
            return img.clone();
        }
        if self.profile.badge_requested.insert(url.clone()) {
            let img_gen = self.profile.img_gen;
            let px = ((128.0 * self.scale.max(1.0)).round() as u32).clamp(96, 192);
            let key = url.clone();
            self.loader.request(url.clone(), px, self.image_gen.get(), move |rgba| {
                post(move |app| app.on_profile_badge_icon(img_gen, key, rgba))
            });
        }
        Image::default()
    }

    fn on_profile_badge_icon(&mut self, img_gen: u64, url: String, rgba: Rgba) {
        if img_gen != self.profile.img_gen || self.screen != Screen::Profile {
            return;
        }
        let img = to_slint(&rgba);
        self.profile.badge_icons.insert(url.clone(), img.clone());
        let Some(data) = &self.profile.data else { return };
        if let Some(model) = &self.profile.badge_model {
            for (pos, &orig_idx) in self.profile.filtered.iter().enumerate() {
                if pos >= model.row_count() {
                    break;
                }
                if data.badges.get(orig_idx).and_then(|b| b.icon_url.as_deref()) == Some(url.as_str()) {
                    if let Some(mut cell) = model.row_data(pos) {
                        cell.icon = img.clone();
                        model.set_row_data(pos, cell);
                    }
                }
            }
        }
        if let Some(orig) = self.profile.selected {
            if data.badges.get(orig).and_then(|b| b.icon_url.as_deref()) == Some(url.as_str()) {
                if let Some(w) = self.ui() {
                    w.set_pf_sel_icon(img);
                }
            }
        }
    }
}
