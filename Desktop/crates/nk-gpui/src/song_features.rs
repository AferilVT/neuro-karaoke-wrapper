use crate::app::{NeuroApp, Screen};
use crate::phase2_state::{ActiveInput, LibraryTab, P2Msg};
use crate::theme::{with_alpha, Colors};
use crate::widgets::{artist_line, cover_box, format_count, format_ms, icon, song_row};
use crate::motion;
use gpui::prelude::FluentBuilder;
use gpui::*;
use nk_core::api::library;
use nk_core::api::song_info::{self, SongDetail};
use nk_core::models::Song;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct PlaylistRowCtx {
    pub playlist_id: String,
    pub index: usize,
    pub total: usize,
}

#[derive(Clone)]
pub struct SongMenuState {
    pub song: Song,
    pub pos: Point<Pixels>,
    pub page: u8, // 0 = main actions, 1 = pick playlist
    pub playlist_ctx: Option<PlaylistRowCtx>,
}

#[derive(Default)]
pub struct SongInfoState {
    pub song: Option<Song>,
    pub detail: Option<SongDetail>,
    pub loading: bool,
    pub error: Option<String>,
    pub back_to: Screen,
    pub gen: u64,
}

impl Default for Screen {
    fn default() -> Self {
        Screen::Home
    }
}

fn credit_line(cover: &str, original: &str) -> String {
    let parts: Vec<String> = [("Cover by", cover), ("Original by", original)]
        .iter()
        .filter(|(_, who)| !who.trim().is_empty())
        .map(|(label, who)| format!("{label} {}", who.trim()))
        .collect();
    parts.join(" · ")
}

impl NeuroApp {
    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now() + Duration::from_secs(3)));
    }

    pub fn tick_toast(&mut self) -> bool {
        if let Some((_, until)) = &self.toast {
            if Instant::now() >= *until {
                self.toast = None;
                return true;
            }
        }
        false
    }

    pub fn open_song_menu(&mut self, song: Song, pos: Point<Pixels>, playlist_ctx: Option<PlaylistRowCtx>) {
        self.song_menu = Some(SongMenuState {
            song,
            pos,
            page: 0,
            playlist_ctx,
        });
        self.sleep_open = false;
    }

    pub fn close_song_menu(&mut self) {
        self.song_menu = None;
    }

    pub fn resolve_song_for_info(&self, song: &Song) -> Option<Song> {
        if song.server_id.is_some() && !song.is_soundbite() {
            return Some(song.clone());
        }
        self.catalog
            .song_by_credits(&song.title, &song.artist, &song.cover_artists)
            .filter(|s| s.server_id.is_some() && !s.is_soundbite())
            .cloned()
    }

    pub fn open_current_song_info(&mut self) {
        let Some(cur) = self.now_song().cloned() else { return };
        if let Some(song) = self.resolve_song_for_info(&cur) {
            self.open_song_info(song);
        }
    }

    pub fn open_song_info(&mut self, song: Song) {
        let Some(id) = song.server_id.clone() else { return };
        if self.screen != Screen::SongInfo {
            self.song_info.back_to = self.screen;
        }
        self.song_info.gen += 1;
        let gen = self.song_info.gen;
        self.song_info.song = Some(song);
        self.song_info.detail = None;
        self.song_info.loading = true;
        self.song_info.error = None;
        self.screen = Screen::SongInfo;
        self.song_menu = None;
        self.sync_tap();

        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-songinfo".into()).spawn(move || {
            let res = song_info::fetch_song_detail(&client, &id).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::SongInfoLoaded { gen, res });
        });
    }

    pub fn song_info_back(&mut self) {
        let to = self.song_info.back_to;
        self.screen = if to == Screen::SongInfo { Screen::Home } else { to };
        self.sync_tap();
    }

    pub fn add_song_to_playlist(&mut self, playlist_id: String, playlist_name: String, song: Song) {
        let Some(token) = self.p2.token() else { return };
        let Some(song_id) = song.server_id.clone() else { return };
        self.show_toast(format!("Added to {playlist_name}"));
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-addpl".into()).spawn(move || {
            let res = library::add_song(&client, &token, &playlist_id, &song_id).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::PlaylistMutated(res));
        });
    }

    pub fn remove_song_from_playlist(&mut self, playlist_id: String, song_id: String) {
        let Some(token) = self.p2.token() else { return };
        if let Some(ref mut pl) = self.p2.open_lib_playlist_data {
            if pl.id == playlist_id {
                if let Some(pos) = pl.songs.iter().position(|s| s.server_id.as_deref() == Some(song_id.as_str())) {
                    pl.songs.remove(pos);
                }
            }
        }
        self.show_toast("Removed from playlist");
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-rmpl".into()).spawn(move || {
            let res = library::remove_song(&client, &token, &playlist_id, &song_id).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::PlaylistMutated(res));
        });
    }

    pub fn move_playlist_song(&mut self, playlist_id: String, from: usize, delta: isize) {
        let Some(token) = self.p2.token() else { return };
        let Some(ref mut pl) = self.p2.open_lib_playlist_data else { return };
        if pl.id != playlist_id {
            return;
        }
        let target = from as isize + delta;
        if target < 0 || target as usize >= pl.songs.len() {
            return;
        }
        let to = target as usize;
        let before: Vec<String> = pl.songs.iter().filter_map(|s| s.server_id.clone()).collect();
        pl.songs.swap(from, to);
        let after: Vec<String> = pl.songs.iter().filter_map(|s| s.server_id.clone()).collect();
        if before.len() != after.len() || before.is_empty() {
            return;
        }
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-ordpl".into()).spawn(move || {
            let res = library::save_order(&client, &token, &playlist_id, &before, &after).map_err(|e| e.to_string());
            let _ = tx.send(P2Msg::PlaylistMutated(res));
        });
    }
}

/// Exact 1:1 port of `components/song_menu.slint`.
pub fn render_song_menu(
    app: &NeuroApp,
    c: Colors,
    window: &Window,
    cx: &mut Context<NeuroApp>,
) -> Option<AnyElement> {
    let menu = app.song_menu.clone()?;
    let song = menu.song.clone();
    let resolved = app.resolve_song_for_info(&song);
    let server_id = resolved.as_ref().and_then(|s| s.server_id.clone());
    let signed_in = app.p2.signed_in();
    let has_id = server_id.is_some();
    let fav_on = resolved.as_ref().is_some_and(|s| app.p2.is_favorite(s));
    let can_fav = signed_in && has_id;
    let can_add_pl = signed_in && has_id;
    let can_info = has_id;
    let can_link = has_id;
    let pl_ctx = menu.playlist_ctx.clone();
    let can_remove = pl_ctx.is_some() && song.server_id.is_some();
    let can_up = pl_ctx.as_ref().is_some_and(|ctx| ctx.index > 0);
    let can_down = pl_ctx.as_ref().is_some_and(|ctx| ctx.index + 1 < ctx.total);

    let vp = window.viewport_size();
    let vp_w: f32 = vp.width.into();
    let vp_h: f32 = vp.height.into();
    // Account for 36px TitleBar offset since menu lives inside `#nk-gpui-body`
    let title_off = if app.screen == Screen::NowPlaying && app.np_fullscreen { 0.0 } else { 36.0 };
    let body_h = (vp_h - title_off).max(200.0);
    let menu_w = 272.0;
    let approx_h = if menu.page == 0 {
        let items = 2
            + usize::from(can_fav)
            + usize::from(can_add_pl)
            + usize::from(can_info)
            + usize::from(can_link) * 2
            + usize::from(can_up)
            + usize::from(can_down)
            + usize::from(can_remove);
        (68.0 + items as f32 * 36.0 + if can_remove { 10.0 } else { 0.0 }).min(body_h - 16.0)
    } else {
        (68.0 + (2 + app.p2.lib_playlists.len().min(7)) as f32 * 36.0).min(body_h - 16.0)
    };
    let raw_x: f32 = menu.pos.x.into();
    let raw_y: f32 = menu.pos.y.into();
    let left = (raw_x - menu_w).clamp(8.0, (vp_w - menu_w - 8.0).max(8.0));
    let top = (raw_y - title_off).clamp(8.0, (body_h - approx_h - 8.0).max(8.0));

    let menu_item = |id: SharedString,
                     ic: &'static str,
                     label: String,
                     submenu: bool,
                     danger: bool,
                     on_click: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>| {
        let ic_col = if danger { c.accent } else { c.text_secondary };
        let txt_col = if danger { c.accent } else { c.text_primary };
        div()
            .id(id)
            .w_full()
            .h(px(36.0))
            .pl(px(10.0))
            .pr(px(8.0))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .gap(px(12.0))
            .cursor_pointer()
            .active(motion::pressed)
            .hover(move |s| s.bg(c.bg_hover))
            .child(icon(ic, 19.0, ic_col))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.5))
                    .text_color(txt_col)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(label),
            )
            .when(submenu, |el| el.child(icon("chevron-right", 18.0, c.text_muted)))
            .on_mouse_down(MouseButton::Left, move |ev, w, cx| {
                cx.stop_propagation();
                on_click(ev, w, cx);
            })
    };

    let sep = || div().w_full().py(px(4.0)).child(div().w_full().h(px(1.0)).bg(with_alpha(c.text_muted, 0.25)));

    let artist_sub = artist_line(&song);
    let mut body = div().flex().flex_col();

    if menu.page == 0 {
        let s_next = song.clone();
        body = body.child(menu_item(
            "sm-play-next".into(),
            "play-next",
            "Play next".into(),
            false,
            false,
            Box::new(cx.listener(move |this, _, _, cx| {
                this.enqueue_song(s_next.clone(), true);
                this.close_song_menu();
                this.show_toast("Playing next");
                cx.notify();
            })),
        ));
        let s_add = song.clone();
        body = body.child(menu_item(
            "sm-add-q".into(),
            "queue-add",
            "Add to queue".into(),
            false,
            false,
            Box::new(cx.listener(move |this, _, _, cx| {
                this.enqueue_song(s_add.clone(), false);
                this.close_song_menu();
                this.show_toast("Added to queue");
                cx.notify();
            })),
        ));
        if can_fav {
            if let Some(fav_song) = resolved.clone() {
                body = body.child(menu_item(
                    "sm-fav".into(),
                    if fav_on { "heart" } else { "heart-outline" },
                    if fav_on {
                        "Remove from favourites".into()
                    } else {
                        "Add to favourites".into()
                    },
                    false,
                    false,
                    Box::new(cx.listener(move |this, _, _, cx| {
                        this.toggle_favorite_song(fav_song.clone());
                        this.close_song_menu();
                        cx.notify();
                    })),
                ));
            }
        }
        if can_add_pl {
            body = body.child(menu_item(
                "sm-add-pl".into(),
                "playlist-add",
                "Add to playlist".into(),
                true,
                false,
                Box::new(cx.listener(|this, _, _, cx| {
                    if let Some(ref mut m) = this.song_menu {
                        m.page = 1;
                    }
                    cx.notify();
                })),
            ));
        }
        if can_info {
            if let Some(info_song) = resolved.clone() {
                body = body.child(menu_item(
                    "sm-info".into(),
                    "info",
                    "Song info".into(),
                    false,
                    false,
                    Box::new(cx.listener(move |this, _, _, cx| {
                        this.open_song_info(info_song.clone());
                        cx.notify();
                    })),
                ));
            }
        }
        if can_link {
            if let Some(ref sid) = server_id {
                let link_copy = song_info::song_link(sid);
                let link_open = link_copy.clone();
                body = body.child(menu_item(
                    "sm-copy-link".into(),
                    "link",
                    "Copy link".into(),
                    false,
                    false,
                    Box::new(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(link_copy.clone()));
                        this.close_song_menu();
                        this.show_toast("Copied song link");
                        cx.notify();
                    })),
                ));
                body = body.child(menu_item(
                    "sm-open-web".into(),
                    "open-in-new",
                    "Open on website".into(),
                    false,
                    false,
                    Box::new(cx.listener(move |this, _, _, cx| {
                        let _ = webbrowser::open(&link_open);
                        this.close_song_menu();
                        cx.notify();
                    })),
                ));
            }
        }
        if can_remove {
            body = body.child(sep());
        }
        if let Some(ctx) = pl_ctx {
            if can_up {
                let pid = ctx.playlist_id.clone();
                let idx = ctx.index;
                body = body.child(menu_item(
                    "sm-mv-up".into(),
                    "arrow-up",
                    "Move up".into(),
                    false,
                    false,
                    Box::new(cx.listener(move |this, _, _, cx| {
                        this.move_playlist_song(pid.clone(), idx, -1);
                        this.close_song_menu();
                        cx.notify();
                    })),
                ));
            }
            if can_down {
                let pid = ctx.playlist_id.clone();
                let idx = ctx.index;
                body = body.child(menu_item(
                    "sm-mv-dn".into(),
                    "arrow-down",
                    "Move down".into(),
                    false,
                    false,
                    Box::new(cx.listener(move |this, _, _, cx| {
                        this.move_playlist_song(pid.clone(), idx, 1);
                        this.close_song_menu();
                        cx.notify();
                    })),
                ));
            }
            if let Some(sid) = song.server_id.clone() {
                let pid = ctx.playlist_id;
                body = body.child(menu_item(
                    "sm-rm-pl".into(),
                    "delete",
                    "Remove from this playlist".into(),
                    false,
                    true,
                    Box::new(cx.listener(move |this, _, _, cx| {
                        this.remove_song_from_playlist(pid.clone(), sid.clone());
                        this.close_song_menu();
                        cx.notify();
                    })),
                ));
            }
        }
    } else {
        // Page 1: Add to playlist picker
        body = body.child(menu_item(
            "sm-pl-back".into(),
            "back",
            "Back".into(),
            false,
            false,
            Box::new(cx.listener(|this, _, _, cx| {
                if let Some(ref mut m) = this.song_menu {
                    m.page = 0;
                }
                cx.notify();
            })),
        ));
        body = body.child(menu_item(
            "sm-pl-new".into(),
            "add",
            "New playlist…".into(),
            false,
            false,
            Box::new(cx.listener(|this, _, window, cx| {
                this.close_song_menu();
                this.p2.lib_tab = LibraryTab::Playlists;
                this.p2.open_lib_playlist = None;
                this.p2.new_playlist_open = true;
                this.navigate(Screen::Library, window);
                this.p2.active_input = ActiveInput::NewPlaylistName;
                cx.notify();
            })),
        ));
        if !app.p2.lib_playlists.is_empty() {
            let mut pl_list = div()
                .id("sm-pl-scroll")
                .max_h(px(252.0))
                .overflow_y_scroll()
                .flex()
                .flex_col();
            for (i, pl) in app.p2.lib_playlists.iter().enumerate() {
                let pid = pl.id.clone();
                let pname = pl.title.clone();
                let target_song = resolved.clone().unwrap_or_else(|| song.clone());
                pl_list = pl_list.child(menu_item(
                    SharedString::from(format!("sm-pl-pick-{i}")),
                    "library",
                    pl.title.clone(),
                    false,
                    false,
                    Box::new(cx.listener(move |this, _, _, cx| {
                        this.add_song_to_playlist(pid.clone(), pname.clone(), target_song.clone());
                        this.close_song_menu();
                        cx.notify();
                    })),
                ));
            }
            body = body.child(pl_list);
        }
    }

    Some(
        div()
            .id("song-menu-overlay")
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.close_song_menu();
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.close_song_menu();
                cx.notify();
            }))
            .child(
                div()
                    .id("song-menu-card")
                    .absolute()
                    .left(px(left))
                    .top(px(top))
                    .w(px(menu_w))
                    .rounded(px(12.0))
                    .bg(c.bg_elevated)
                    .border_1()
                    .border_color(c.border_default)
                    .p(px(6.0))
                    .flex()
                    .flex_col()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    // Header
                    .child(
                        div()
                            .px(px(8.0))
                            .pt(px(8.0))
                            .pb(px(6.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c.text_primary)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(song.title),
                            )
                            .when(!artist_sub.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(c.text_muted)
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(artist_sub),
                                )
                            }),
                    )
                    .child(sep())
                    .child(body),
            )
            .into_any_element(),
    )
}

/// Exact 1:1 port of `screens/song_info.slint`.
pub fn render_song_info(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let loading = app.song_info.loading;
    let error = app.song_info.error.clone();
    let detail = app.song_info.detail.clone();
    let current_key = app.now_song().map(|s| s.key().to_owned());

    let content: AnyElement = if loading {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(14.0))
            .text_color(c.text_muted)
            .child("Loading song info…")
            .into_any_element()
    } else if let Some(err) = error {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .px(px(24.0))
            .text_size(px(14.0))
            .text_color(c.text_muted)
            .child(format!("Couldn't load this song: {err}"))
            .into_any_element()
    } else if let Some(d) = detail {
        let hero_px = app.cover_px(168);
        let cover = d.song.cover_url.as_deref().and_then(|u| app.covers.get_or_request(u, hero_px, false));
        let thumb_px = app.cover_px(48);
        let similar_rows: Vec<(usize, Song, Option<std::sync::Arc<RenderImage>>)> = d
            .similar
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let thumb = s.cover_url.as_deref().and_then(|u| app.covers.get_or_request(u, thumb_px, false));
                (i, s.clone(), thumb)
            })
            .collect();
        let similar_all = d.similar.clone();
        let credit = credit_line(&d.song.cover_artists, &d.song.artist);
        let mut meta_parts = Vec::new();
        if d.song.duration_ms > 0 {
            meta_parts.push(format_ms(d.song.duration_ms));
        }
        if d.play_count > 0 {
            meta_parts.push(if d.play_count == 1 {
                "1 play".to_owned()
            } else {
                format!("{} plays", format_count(d.play_count))
            });
        }
        let meta = meta_parts.join(" · ");
        let play_song = d.song.clone();
        let menu_song = d.song.clone();

        let tag_line = |label: &'static str, items: &[String]| {
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c.text_muted)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(c.text_secondary)
                        .child(items.join(" · ")),
                )
        };

        div()
            .id("song-info-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .px(px(24.0))
            .pb(px(24.0))
            .flex()
            .flex_col()
            .gap(px(18.0))
            // Hero header
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(20.0))
                    .child(cover_box(cover, 168.0, 14.0, c))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(28.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c.text_primary)
                                    .child(d.song.title.clone()),
                            )
                            .when(!credit.is_empty(), |el| {
                                el.child(div().text_size(px(14.0)).text_color(c.text_secondary).child(credit))
                            })
                            .when_some(d.setlist.clone(), |el, sl| {
                                el.child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(c.primary).child(sl))
                            })
                            .when(!meta.is_empty(), |el| {
                                el.child(div().text_size(px(12.5)).text_color(c.text_muted).child(meta))
                            })
                            .when_some(d.song.art_credit.clone().filter(|s| !s.is_empty()), |el, ac| {
                                el.child(div().text_size(px(12.0)).text_color(c.text_muted).child(ac))
                            })
                            .child(
                                div()
                                    .pt(px(6.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .id("si-play-btn")
                                            .px(px(18.0))
                                            .py(px(9.0))
                                            .rounded(px(20.0))
                                            .bg(c.play_btn_bg())
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .cursor_pointer()
                                            .active(motion::pressed)
                                            .hover(move |s| s.bg(c.play_btn_hover_bg()))
                                            .child(icon("play", 18.0, c.bg_primary))
                                            .child(
                                                div()
                                                    .text_size(px(14.0))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c.bg_primary)
                                                    .child("Play"),
                                            )
                                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                this.play_list(vec![play_song.clone()], 0);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id("si-more-btn")
                                            .w(px(36.0))
                                            .h(px(36.0))
                                            .rounded(px(18.0))
                                            .bg(c.bg_elevated)
                                            .border_1()
                                            .border_color(c.border_subtle)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .active(motion::pressed)
                                            .hover(move |s| s.bg(c.bg_hover))
                                            .child(icon("more", 20.0, c.text_secondary))
                                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                                cx.stop_propagation();
                                                let mut pos = ev.position;
                                                pos.x += px(240.0);
                                                this.open_song_menu(menu_song.clone(), pos, None);
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    ),
            )
            // About the song
            .when(!d.bio.is_empty(), |el| {
                el.child(
                    div()
                        .rounded(px(14.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .p(px(18.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(16.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .child("About the song"),
                        )
                        .child(
                            div()
                                .text_size(px(14.0))
                                .line_height(px(21.0))
                                .text_color(c.text_secondary)
                                .child(d.bio.clone()),
                        ),
                )
            })
            // Tags (Genres / Moods / Themes)
            .when(!d.genres.is_empty() || !d.moods.is_empty() || !d.themes.is_empty(), |el| {
                el.child(
                    div()
                        .rounded(px(14.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .p(px(18.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .when(!d.genres.is_empty(), |box_el| box_el.child(tag_line("GENRES", &d.genres)))
                        .when(!d.moods.is_empty(), |box_el| box_el.child(tag_line("MOODS", &d.moods)))
                        .when(!d.themes.is_empty(), |box_el| box_el.child(tag_line("THEMES", &d.themes))),
                )
            })
            // Similar songs
            .when(!similar_rows.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(18.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .child("Similar songs"),
                        )
                        .child(
                            div()
                                .rounded(px(14.0))
                                .bg(with_alpha(c.bg_secondary, 0.7))
                                .py(px(8.0))
                                .flex()
                                .flex_col()
                                .children(similar_rows.into_iter().map(|(i, song, thumb)| {
                                    let is_cur = current_key.as_deref() == Some(song.key());
                                    let all = similar_all.clone();
                                    let s_next = song.clone();
                                    let s_add = song.clone();
                                    let s_menu = song.clone();
                                    song_row(
                                        ("si-sim", i),
                                        i + 1,
                                        &song,
                                        thumb,
                                        is_cur,
                                        c,
                                        cx.listener(move |this, _, _, cx| {
                                            this.play_list(all.clone(), i);
                                            cx.notify();
                                        }),
                                        cx.listener(move |this, _, _, cx| {
                                            this.enqueue_song(s_next.clone(), true);
                                            cx.notify();
                                        }),
                                        cx.listener(move |this, _, _, cx| {
                                            this.enqueue_song(s_add.clone(), false);
                                            cx.notify();
                                        }),
                                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                            this.open_song_menu(s_menu.clone(), ev.position, None);
                                            cx.notify();
                                        }),
                                    )
                                })),
                        ),
                )
            })
            .into_any_element()
    } else {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_color(c.text_muted)
            .child("No song selected.")
            .into_any_element()
    };

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(18.0))
                .pb(px(10.0))
                .flex()
                .items_center()
                .child(
                    div()
                        .id("si-back-btn")
                        .w(px(36.0))
                        .h(px(36.0))
                        .rounded(px(18.0))
                        .bg(c.bg_elevated)
                        .border_1()
                        .border_color(c.border_subtle)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .active(motion::pressed)
                        .hover(move |s| s.bg(c.bg_hover).border_color(c.border_accent))
                        .child(icon("back", 20.0, c.text_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.song_info_back();
                            cx.notify();
                        })),
                ),
        )
        .child(content)
}

/// Subtle floating toast pill at the bottom-center of `#nk-gpui-body`.
pub fn render_toast(app: &NeuroApp, c: Colors) -> Option<AnyElement> {
    let (msg, _) = app.toast.as_ref()?;
    Some(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(100.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .px(px(16.0))
                    .py(px(8.0))
                    .rounded(px(18.0))
                    .bg(c.bg_elevated)
                    .border_1()
                    .border_color(c.border_accent)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c.text_primary)
                    .child(msg.clone()),
            )
            .into_any_element(),
    )
}
