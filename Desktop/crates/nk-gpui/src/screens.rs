use crate::app::{NeuroApp, Screen, SoundTab};
use crate::chrome::{SIDEBAR_COLLAPSED, SIDEBAR_WIDTH};
use crate::phase2_screens::{render_library, render_listen_along, render_profile};
use crate::phase2_state::ActiveInput;
use crate::song_features::render_song_info;
use crate::theme::{with_alpha, Colors};
use crate::widgets::{
    artist_line, cover_box, cover_rect, format_count, format_ms, gradient_bar, icon, icon_button, section_title,
    song_row, status_message, theme_chip, toggle_switch,
};
use gpui::prelude::FluentBuilder;
use gpui::*;
use nk_audio::queue::RepeatMode;
use nk_core::api::explore::Sort as ExploreSort;
use nk_core::api::media::{self, Range as StatsRange};
use nk_logic::state::{ListUi, LyricsStatus};
use nk_core::cache;
use nk_core::lyrics;
use nk_core::models::Song;
use nk_core::paths;
use nk_core::search::{self, MAX_RESULTS};
use nk_core::theme::{self, ThemeMode};
use std::ops::Range;

pub fn render_screen(app: &mut NeuroApp, c: Colors, window: &mut Window, cx: &mut Context<NeuroApp>) -> AnyElement {
    match app.screen {
        Screen::Home => render_home(app, c, cx).into_any_element(),
        Screen::Setlists => {
            if let Some(idx) = app.open_setlist {
                render_setlist_detail(app, idx, c, cx).into_any_element()
            } else {
                render_setlists_grid(app, c, window, cx).into_any_element()
            }
        }
        Screen::Search => render_search(app, c, window, cx).into_any_element(),
        Screen::Artists => {
            if let Some(idx) = app.open_artist {
                render_artist_detail(app, idx, c, cx).into_any_element()
            } else {
                render_artists_list(app, c, cx).into_any_element()
            }
        }
        Screen::Explore => {
            if let Some(idx) = app.open_explore {
                render_explore_detail(app, idx, c, cx).into_any_element()
            } else {
                render_explore_grid(app, c, window, cx).into_any_element()
            }
        }
        Screen::Radio => render_radio(app, c, cx).into_any_element(),
        Screen::NowPlaying => render_now_playing(app, c, window, cx).into_any_element(),
        Screen::Soundbites => render_soundbites(app, c, cx).into_any_element(),
        Screen::Quotes => render_quotes(app, c, cx).into_any_element(),
        Screen::Videos => render_videos(app, c, cx).into_any_element(),
        Screen::Stats => render_stats(app, c, cx).into_any_element(),
        Screen::Settings => render_settings(app, c, cx).into_any_element(),
        Screen::Library => render_library(app, c, cx).into_any_element(),
        Screen::Profile => render_profile(app, c, cx).into_any_element(),
        Screen::ListenAlong => render_listen_along(app, c, cx).into_any_element(),
        Screen::Quiz => crate::quiz::render_quiz(app, c, cx).into_any_element(),
        Screen::SongInfo => render_song_info(app, c, cx).into_any_element(),
    }
}

// =============================================================================
// HOME (1:1 port of screens/home.slint)
// =============================================================================

fn render_home(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let radio_state = app.radio_state.clone();
    let radio_px = app.cover_px(104);
    let radio_cover = radio_state
        .as_ref()
        .and_then(|r| r.current.as_ref())
        .and_then(|s| s.cover_url.as_deref())
        .and_then(|u| app.covers.get_or_request(u, radio_px, false));

    let radio_title = radio_state
        .as_ref()
        .and_then(|r| r.current.as_ref())
        .map(|s| s.title.clone())
        .unwrap_or_else(|| if app.radio_loading { "Tuning in…".into() } else { app.radio_idle_title().into() });
    let radio_artist = radio_state
        .as_ref()
        .and_then(|r| r.current.as_ref())
        .map(|s| {
            let orig = s.original_artists.join(", ");
            let cov = s.cover_artist_display();
            if orig.is_empty() { cov } else { format!("{orig} · {cov}") }
        })
        .unwrap_or_default();
    let radio_next = radio_state
        .as_ref()
        .and_then(|r| r.upcoming.first())
        .map(|s| format!("Up next: {}", s.title))
        .unwrap_or_default();
    let radio_listeners = radio_state
        .as_ref()
        .map(|r| format!("Radio · {} listening", r.listener_count))
        .unwrap_or_else(|| "Radio".into());

    let recent_idx = nk_logic::state::latest_setlist(&app.catalog.setlists);
    let recent_pl = recent_idx.and_then(|i| app.catalog.setlists.get(i)).cloned();
    let current_key = app.now_song().map(|s| s.key().to_owned());

    let thumb_px = app.cover_px(48);
    // Pre-fetch thumbnails for recent (first 5) & trending (first 8)
    let recent_rows: Vec<(usize, Song, Option<std::sync::Arc<RenderImage>>)> = recent_pl
        .as_ref()
        .map(|pl| {
            pl.songs
                .iter()
                .take(5)
                .enumerate()
                .map(|(i, s)| {
                    let thumb = s.cover_url.as_deref().and_then(|u| app.covers.get_or_request(u, thumb_px, false));
                    (i, s.clone(), thumb)
                })
                .collect()
        })
        .unwrap_or_default();

    let trending_list: Vec<Song> = app
        .home_data
        .as_ref()
        .and_then(|h| h.trending.as_ref().ok())
        .map(|v| v.iter().map(|t| t.song.clone()).collect())
        .unwrap_or_default();
    let trending_rows: Vec<(usize, Song, Option<std::sync::Arc<RenderImage>>)> = trending_list
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let thumb = s.cover_url.as_deref().and_then(|u| app.covers.get_or_request(u, thumb_px, false));
            (i, s.clone(), thumb)
        })
        .collect();

    let dist = app.home_data.as_ref().and_then(|h| h.distribution);
    let genres = app.home_data.as_ref().map(|h| h.genres.clone()).unwrap_or_default();
    let max_genre = genres.first().map(|g| g.1).unwrap_or(1).max(1);

    div()
        .id("home-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(24.0))
        // 1. Live Radio hero card
        .child(
            div()
                .id("home-radio-card")
                .h(px(140.0))
                .p(px(16.0))
                .rounded(px(14.0))
                .bg(c.radio_card_bg())
                .border_1()
                .border_color(c.border_accent)
                .flex()
                .items_center()
                .gap(px(18.0))
                .cursor_pointer()
                .hover(move |s| s.border_color(c.primary))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                    this.navigate(Screen::Radio, window);
                    cx.notify();
                }))
                .child(cover_box(radio_cover, 104.0, 12.0, c))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .px(px(8.0))
                                        .py(px(2.0))
                                        .rounded(px(9.0))
                                        .bg(c.accent)
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.bg_primary)
                                        .child("LIVE"),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(c.text_secondary)
                                        .child(radio_listeners),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(22.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(radio_title),
                        )
                        .when(!radio_artist.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(c.text_secondary)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(radio_artist),
                            )
                        })
                        .when(!radio_next.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(c.text_muted)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(radio_next),
                            )
                        }),
                )
                .child(
                    div()
                        .id("home-radio-listen")
                        .px(px(18.0))
                        .py(px(10.0))
                        .rounded(px(20.0))
                        .bg(c.play_btn_bg())
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.play_btn_hover_bg()))
                        .child(icon(if app.live_radio() && app.playing { "pause" } else { "play" }, 18.0, c.bg_primary))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.bg_primary)
                                .child(if app.live_radio() && app.playing { "Listening" } else { "Listen" }),
                        )
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            if this.live_radio() {
                                this.toggle_play_pause();
                            } else {
                                this.play_radio();
                            }
                            cx.notify();
                        })),
                ),
        )
        // 2. Latest Setlist
        .when_some(recent_pl, |el, pl| {
            let songs_all = pl.songs.clone();
            let noun = if pl.songs.len() == 1 { "song" } else { "songs" };
            let sub = if let Some(d) = &pl.set_list_date {
                let day = d.split('T').next().unwrap_or(d);
                format!("{day} · {} {noun}", pl.songs.len())
            } else {
                format!("{} {noun}", pl.songs.len())
            };
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(section_title(
                        "Recent setlist",
                        Some(("home-open-recent", "Show all")),
                        c,
                        Some(Box::new(cx.listener(move |this, _, window, cx| {
                            this.navigate(Screen::Setlists, window);
                            this.open_setlist = recent_idx;
                            cx.notify();
                        }))),
                    ))
                    .child(
                        div()
                            .rounded(px(14.0))
                            .bg(with_alpha(c.bg_secondary, 0.7))
                            .py(px(10.0))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .px(px(20.0))
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c.text_primary)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(pl.title.clone()),
                            )
                            .child(
                                div()
                                    .px(px(20.0))
                                    .pb(px(6.0))
                                    .text_size(px(12.0))
                                    .text_color(c.text_muted)
                                    .child(sub),
                            )
                            .children(recent_rows.into_iter().map(|(i, song, thumb)| {
                                let is_cur = current_key.as_deref() == Some(song.key());
                                let all_for_play = songs_all.clone();
                                let s_next = song.clone();
                                let s_add = song.clone();
                                let s_menu = song.clone();
                                song_row(
                                    ("home-rec", i),
                                    i + 1,
                                    &song,
                                    thumb,
                                    is_cur,
                                    c,
                                    cx.listener(move |this, _, _, cx| {
                                        this.play_list(all_for_play.clone(), i);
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
        // 3. Trending this week
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(section_title(
                    "Trending this week",
                    Some(("home-search-all", "Search all songs")),
                    c,
                    Some(Box::new(cx.listener(|this, _, window, cx| {
                        this.navigate(Screen::Search, window);
                        cx.notify();
                    }))),
                ))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(c.text_secondary)
                        .child("The most played songs of the past 7 days. Click one to play the list from there."),
                )
                .child(
                    div()
                        .rounded(px(14.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .py(px(10.0))
                        .flex()
                        .flex_col()
                        .child(if trending_rows.is_empty() {
                            let error = app.home_data.as_ref().and_then(|h| h.trending.as_ref().err()).map(|e| e.to_string());
                            let message = match (&error, app.home_loading) {
                                (_, true) => "Loading trending songs…".to_owned(),
                                (Some(e), false) => format!("Couldn't load trending songs ({e})."),
                                (None, false) => "Nothing has been played this week yet.".to_owned(),
                            };
                            div()
                                .p(px(18.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(div().text_size(px(14.0)).text_color(c.text_muted).child(message))
                                .when(error.is_some() && !app.home_loading, |el| {
                                    el.child(
                                        div()
                                            .id("home-trending-retry")
                                            .px(px(16.0))
                                            .py(px(6.0))
                                            .rounded(px(16.0))
                                            .bg(c.bg_elevated)
                                            .text_size(px(13.0))
                                            .text_color(c.text_primary)
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(c.bg_hover))
                                            .child("Retry")
                                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                this.start_home_load();
                                                cx.notify();
                                            })),
                                    )
                                })
                                .into_any_element()
                        } else {
                            let all_t = trending_list.clone();
                            div()
                                .flex()
                                .flex_col()
                                .children(trending_rows.into_iter().map(|(i, song, thumb)| {
                                    let is_cur = current_key.as_deref() == Some(song.key());
                                    let list_clone = all_t.clone();
                                    let s_next = song.clone();
                                    let s_add = song.clone();
                                    let s_menu = song.clone();
                                    song_row(
                                        ("home-tr", i),
                                        i + 1,
                                        &song,
                                        thumb,
                                        is_cur,
                                        c,
                                        cx.listener(move |this, _, _, cx| {
                                            this.play_list(list_clone.clone(), i);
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
                                }))
                                .into_any_element()
                        }),
                ),
        )
        // 4. Cover Distribution + Top Genres
        .when(dist.is_some() || !genres.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .gap(px(16.0))
                    .when_some(dist, |row, d| {
                        let fracs = d.fractions();
                        let parts = [
                            ("Neuro", d.neuro, fracs[0], rgb(theme::NEURO.primary)),
                            ("Evil", d.evil, fracs[1], rgb(theme::EVIL.primary)),
                            ("Duets", d.duet, fracs[2], rgb(theme::TWINS.primary)),
                            ("Other", d.other, fracs[3], rgb(0x6B7A98)),
                        ];
                        row.child(
                            div()
                                .flex_1()
                                .rounded(px(14.0))
                                .bg(with_alpha(c.bg_secondary, 0.7))
                                .p(px(18.0))
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .text_size(px(16.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.text_primary)
                                        .child(format!("Cover distribution · {} songs", d.total)),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(12.0))
                                        .rounded(px(6.0))
                                        .overflow_hidden()
                                        .flex()
                                        .children(parts.iter().filter(|p| p.2 > 0.0).map(|p| {
                                            div().h_full().w(relative(p.2)).bg(p.3)
                                        })),
                                )
                                .child(div().flex().flex_wrap().gap(px(14.0)).children(parts.into_iter().map(
                                    |(name, cnt, _, col)| {
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(div().w(px(10.0)).h(px(10.0)).rounded(px(5.0)).bg(col))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .text_color(c.text_secondary)
                                                    .child(format!("{name} ({cnt})")),
                                            )
                                    },
                                ))),
                        )
                    })
                    .when(!genres.is_empty(), |row| {
                        row.child(
                            div()
                                .flex_1()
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
                                        .child("Top genres"),
                                )
                                .children(genres.into_iter().map(|(name, cnt)| {
                                    let frac = (cnt as f32 / max_genre as f32).clamp(0.05, 1.0);
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .w(px(110.0))
                                                .text_size(px(13.0))
                                                .text_color(c.text_secondary)
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .h(px(8.0))
                                                .rounded(px(4.0))
                                                .bg(c.bg_elevated)
                                                .overflow_hidden()
                                                .child(div().h_full().w(relative(frac)).bg(c.bar_fill())),
                                        )
                                        .child(
                                            div()
                                                .w(px(36.0))
                                                .flex()
                                                .justify_end()
                                                .text_size(px(12.0))
                                                .text_color(c.text_muted)
                                                .child(cnt.to_string()),
                                        )
                                })),
                        )
                    }),
            )
        })
        .when(app.home_data.as_ref().is_some_and(|h| h.distribution.is_some() || !h.genres.is_empty()), |el| {
            el.child(
                div()
                    .text_size(px(12.0))
                    .text_color(c.text_muted)
                    .child("Stats come from the NeuroKaraoke database and may not cover the whole catalog."),
            )
        })
}

// =============================================================================
// SETLISTS GRID & DETAIL (1:1 port of components/card_grid.slint + setlists.slint)
// =============================================================================

fn render_setlists_grid(
    app: &mut NeuroApp,
    c: Colors,
    window: &mut Window,
    cx: &mut Context<NeuroApp>,
) -> impl IntoElement {
    let win_w: f32 = window.viewport_size().width.into();
    let sidebar_w = if app.sidebar_collapsed { SIDEBAR_COLLAPSED } else { SIDEBAR_WIDTH };
    let drawer_w = if app.queue_open {
        380.0
    } else if app.p2.chat_open {
        360.0
    } else {
        0.0
    };
    let avail = (win_w - sidebar_w - drawer_w - 60.0).max(360.0);
    let cols = ((avail / 208.0).floor() as usize).clamp(2, 7);
    let gap = 12.0;
    let card_w = ((avail - (cols.saturating_sub(1) as f32) * gap) / cols as f32).floor().max(156.0);
    let card_cover = (card_w - 16.0).max(140.0);
    let total = app.catalog.setlists.len();
    let row_count = total.div_ceil(cols);

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(22.0))
                .pb(px(12.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .child("Setlists"),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(c.text_muted)
                                .child(format!("{} official karaoke setlists", total)),
                        ),
                ),
        )
        .child(if total == 0 && (app.catalog_loading || app.catalog_error.is_none()) {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c.text_muted)
                .child(if app.catalog_loading {
                    "Loading setlists…"
                } else {
                    "No setlists available."
                })
                .into_any_element()
        } else if total == 0 && app.catalog_error.is_some() {
            status_message(
                "setlists-retry",
                "Couldn't load setlists",
                c,
                Some(Box::new(cx.listener(|this, _, _, cx| {
                    this.start_catalog_load(std::time::Instant::now());
                    cx.notify();
                }))),
            )
        } else {
            uniform_list(
                "setlists-grid",
                row_count,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    let mut rows = Vec::with_capacity(range.len());
                    for row_idx in range {
                        let start = row_idx * cols;
                        let end = (start + cols).min(this.catalog.setlists.len());
                        let mut cards = Vec::with_capacity(cols);
                        for idx in start..end {
                            let pl = &this.catalog.setlists[idx];
                            let title = pl.title.clone();
                            let cnt = pl.songs.len().max(pl.song_count as usize);
                            let noun = if cnt == 1 { "song" } else { "songs" };
                            let sub = match &pl.set_list_date {
                                Some(d) if !d.is_empty() => {
                                    let day = d.split('T').next().unwrap_or(d);
                                    format!("{day} · {cnt} {noun}")
                                }
                                _ => format!("{cnt} {noun}"),
                            };
                            let card_px = this.cover_px(card_cover.round() as u32);
                            let cover = pl
                                .display_cover()
                                .and_then(|u| this.covers.get_or_request(u, card_px, false));
                            let grp: SharedString = format!("sc-{idx}").into();

                            cards.push(
                                div()
                                    .id(("setlist-card", idx))
                                    .group(grp.clone())
                                    .w(px(card_w))
                                    .flex_shrink_0()
                                    .overflow_hidden()
                                    .p(px(8.0))
                                    .rounded(px(12.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(c.bg_secondary))
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                        this.open_setlist = Some(idx);
                                        this.setlist_songs_scroll.scroll_to_item(0, ScrollStrategy::Top);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .relative()
                                            .w(px(card_cover))
                                            .h(px(card_cover))
                                            .flex_shrink_0()
                                            .rounded(px(10.0))
                                            .overflow_hidden()
                                            .bg(c.bg_elevated)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(if let Some(im) = cover {
                                                img(im)
                                                    .w(px(card_cover))
                                                    .h(px(card_cover))
                                                    .rounded(px(10.0))
                                                    .object_fit(ObjectFit::Cover)
                                                    .into_any_element()
                                            } else {
                                                icon("music-note", 48.0, c.text_muted).into_any_element()
                                            })
                                            // Exact Slint hover play badge (38px primary circle)
                                            .child(
                                                div()
                                                    .absolute()
                                                    .right(px(8.0))
                                                    .bottom(px(8.0))
                                                    .w(px(38.0))
                                                    .h(px(38.0))
                                                    .rounded(px(19.0))
                                                    .bg(c.primary)
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .opacity(0.0)
                                                    .group_hover(grp, |s| s.opacity(1.0))
                                                    .child(icon("play", 22.0, c.bg_primary)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w(px(card_cover))
                                            .h(px(36.0))
                                            .line_height(px(18.0))
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c.text_primary)
                                            .overflow_hidden()
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .w(px(card_cover))
                                            .text_size(px(13.0))
                                            .text_color(c.text_muted)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(sub),
                                    )
                                    .into_any_element(),
                            );
                        }
                        while cards.len() < cols {
                            cards.push(div().w(px(card_w)).flex_shrink_0().into_any_element());
                        }
                        rows.push(
                            div()
                                .w_full()
                                .px(px(18.0))
                                .pb(px(12.0))
                                .flex()
                                .gap(px(gap))
                                .children(cards),
                        );
                    }
                    rows
                }),
            )
            .track_scroll(app.setlists_scroll.clone())
            .flex_1()
            .w_full()
            .into_any_element()
        })
}

fn render_setlist_detail(app: &mut NeuroApp, idx: usize, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let Some(pl) = app.catalog.setlists.get(idx).cloned() else {
        return div().p(px(24.0)).text_color(c.text_muted).child("Setlist not found.");
    };
    let hero_px = app.cover_px(148);
    let cover = pl.display_cover().and_then(|u| app.covers.get_or_request(u, hero_px, false));
    let song_count = pl.songs.len();
    let current_key = app.now_song().map(|s| s.key().to_owned());

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(18.0))
                .pb(px(16.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .id("sl-back")
                        .w(px(110.0))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .bg(c.surface_subtle)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.bg_hover))
                        .child(icon("back", 16.0, c.text_secondary))
                        .child(div().text_size(px(13.0)).text_color(c.text_secondary).child("Setlists"))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.open_setlist = None;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(20.0))
                        .child(cover_box(cover, 148.0, 14.0, c))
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
                                        .child(pl.title),
                                )
                                .when(!pl.description.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .text_size(px(14.0))
                                            .text_color(c.text_secondary)
                                            .child(pl.description),
                                    )
                                })
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(c.text_muted)
                                        .child(format!("{song_count} songs")),
                                )
                                .child(
                                    div()
                                        .pt(px(6.0))
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .id("sl-play-all")
                                                .px(px(18.0))
                                                .py(px(9.0))
                                                .rounded(px(20.0))
                                                .bg(c.play_btn_bg())
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .cursor_pointer()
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
                                                    if let Some(p) = this.catalog.setlists.get(idx) {
                                                        this.state.queue.set_shuffle(false);
                                                        this.play_list(p.songs.clone(), 0);
                                                        cx.notify();
                                                    }
                                                })),
                                        )
                                        .child(
                                            div()
                                                .id("sl-shuffle")
                                                .px(px(16.0))
                                                .py(px(9.0))
                                                .rounded(px(20.0))
                                                .bg(c.bg_elevated)
                                                .border_1()
                                                .border_color(c.border_subtle)
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(c.bg_hover))
                                                .child(icon("shuffle", 17.0, c.text_primary))
                                                .child(
                                                    div()
                                                        .text_size(px(14.0))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(c.text_primary)
                                                        .child("Shuffle"),
                                                )
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                    if let Some(p) = this.catalog.setlists.get(idx) {
                                                        this.state.queue.set_shuffle(true);
                                                        this.play_list(p.songs.clone(), 0);
                                                        cx.notify();
                                                    }
                                                })),
                                        ),
                                ),
                        ),
                ),
        )
        .child(
            uniform_list(
                "setlist-songs-list",
                song_count,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    let Some(pl) = this.catalog.setlists.get(idx) else { return Vec::new() };
                    let mut rows = Vec::with_capacity(range.len());
                    for i in range {
                        let song = pl.songs[i].clone();
                        let is_cur = current_key.as_deref() == Some(song.key());
                        let t_px = this.cover_px(48);
                        let thumb = song.cover_url.as_deref().and_then(|u| this.covers.get_or_request(u, t_px, false));
                        let s_next = song.clone();
                        let s_add = song.clone();
                        let s_menu = song.clone();
                        rows.push(song_row(
                            ("sl-s", i),
                            i + 1,
                            &song,
                            thumb,
                            is_cur,
                            c,
                            cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this.catalog.setlists.get(idx) {
                                    this.play_list(p.songs.clone(), i);
                                    cx.notify();
                                }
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
                        ));
                    }
                    rows
                }),
            )
            .track_scroll(app.setlist_songs_scroll.clone())
            .flex_1()
            .w_full(),
        )
}

// =============================================================================
// SEARCH
// =============================================================================

fn render_search(app: &mut NeuroApp, c: Colors, _window: &mut Window, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let focused = app.p2.active_input == ActiveInput::Search;
    let count = app.search_results.len();
    let summary = search::summary(app.search_index.len(), &app.search_query, count, count >= MAX_RESULTS);
    let current_key = app.now_song().map(|s| s.key().to_owned());

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(22.0))
                .pb(px(14.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(28.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c.text_primary)
                        .child("Search"),
                )
                .child(
                    div()
                        .id("search-input")
                        .track_focus(&app.search_focus)
                        .h(px(44.0))
                        .px(px(14.0))
                        .rounded(px(12.0))
                        .bg(c.bg_secondary)
                        .border_1()
                        .border_color(if focused { c.primary } else { c.border_subtle })
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.p2.active_input = ActiveInput::Search;
                            this.search_focus.focus(window);
                            cx.notify();
                        }))
                        .child(icon("search", 20.0, if focused { c.primary } else { c.text_muted }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(15.0))
                                .text_color(if app.search_query.is_empty() { c.text_muted } else { c.text_primary })
                                .child(if app.search_query.is_empty() {
                                    "Songs, artists, covers…".to_owned()
                                } else if focused {
                                    format!("{}|", app.search_query)
                                } else {
                                    app.search_query.clone()
                                }),
                        )
                        .when(!app.search_query.is_empty(), |el| {
                            el.child(icon_button(
                                "search-clear",
                                "close",
                                18.0,
                                false,
                                true,
                                c,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.update_search(String::new());
                                    cx.notify();
                                }),
                            ))
                        }),
                )
                .child(div().text_size(px(13.0)).text_color(c.text_muted).child(summary)),
        )
        .child(
            uniform_list(
                "search-results",
                count,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    let mut rows = Vec::with_capacity(range.len());
                    for row in range {
                        let song = this.all_songs[this.search_results[row]].clone();
                        let is_cur = current_key.as_deref() == Some(song.key());
                        let t_px = this.cover_px(48);
                        let thumb = song.cover_url.as_deref().and_then(|u| this.covers.get_or_request(u, t_px, false));
                        let s_next = song.clone();
                        let s_add = song.clone();
                        let s_menu = song.clone();
                        rows.push(song_row(
                            ("sr-s", row),
                            row + 1,
                            &song,
                            thumb,
                            is_cur,
                            c,
                            cx.listener(move |this, _, _, cx| {
                                let songs: Vec<Song> =
                                    this.search_results.iter().map(|&i| this.all_songs[i].clone()).collect();
                                this.play_list(songs, row);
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
                        ));
                    }
                    rows
                }),
            )
            .track_scroll(app.search_scroll.clone())
            .flex_1()
            .w_full(),
        )
}

// =============================================================================
// ARTISTS & DETAIL
// =============================================================================

fn render_artists_list(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let count = app.artists.len();
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(22.0))
                .pb(px(12.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(28.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c.text_primary)
                        .child("Artists"),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(c.text_muted)
                        .child(if count == 0 && app.catalog_loading {
                            "Loading artists…".to_owned()
                        } else {
                            let with_bio = app.artists.iter().filter(|a| !a.summary.is_empty()).count();
                            format!("{count} artists · {with_bio} with biographies")
                        }),
                ),
        )
        .child(
            uniform_list(
                "artists-list",
                count,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    let mut rows = Vec::with_capacity(range.len());
                    for idx in range {
                        let a = this.artists[idx].clone();
                        let av_px = this.cover_px(44);
                        let avatar = a.image_url.as_deref().and_then(|u| this.covers.get_or_request(u, av_px, false));
                        let summary_line: String = a.summary.split_whitespace().collect::<Vec<_>>().join(" ");
                        let cnt = if a.songs.len() == 1 {
                            "1 song".to_owned()
                        } else {
                            format!("{} songs", a.songs.len())
                        };
                        rows.push(
                            div()
                                .w_full()
                                .px(px(16.0))
                                .child(
                                    div()
                                        .id(("art-row", idx))
                                        .w_full()
                                        .h(px(62.0))
                                        .px(px(12.0))
                                        .rounded(px(10.0))
                                        .overflow_hidden()
                                        .flex()
                                        .items_center()
                                        .gap(px(14.0))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(c.surface_subtle))
                                        .child(cover_box(avatar, 44.0, 22.0, c))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_size(px(14.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(c.text_primary)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(a.name),
                                                )
                                                .when(!summary_line.is_empty(), |el| {
                                                    el.child(
                                                        div()
                                                            .text_size(px(13.0))
                                                            .text_color(c.text_muted)
                                                            .overflow_hidden()
                                                            .whitespace_nowrap()
                                                            .text_ellipsis()
                                                            .child(summary_line),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .px(px(10.0))
                                                .py(px(3.0))
                                                .rounded(px(12.0))
                                                .bg(c.bg_elevated)
                                                .text_size(px(12.0))
                                                .text_color(c.text_secondary)
                                                .child(cnt),
                                        )
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                            this.open_artist = Some(idx);
                                            this.artist_songs_scroll.scroll_to_item(0, ScrollStrategy::Top);
                                            cx.notify();
                                        })),
                                ),
                        );
                    }
                    rows
                }),
            )
            .track_scroll(app.artists_scroll.clone())
            .flex_1()
            .w_full(),
        )
}

fn render_artist_detail(app: &mut NeuroApp, idx: usize, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let Some(artist) = app.artists.get(idx).cloned() else {
        return div().p(px(24.0)).text_color(c.text_muted).child("Artist not found.");
    };
    let av_px = app.cover_px(110);
    let avatar = artist.image_url.as_deref().and_then(|u| app.covers.get_or_request(u, av_px, false));
    let count = artist.songs.len();
    let current_key = app.now_song().map(|s| s.key().to_owned());

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(18.0))
                .pb(px(16.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .id("art-back")
                        .w(px(104.0))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .bg(c.surface_subtle)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.bg_hover))
                        .child(icon("back", 16.0, c.text_secondary))
                        .child(div().text_size(px(13.0)).text_color(c.text_secondary).child("Artists"))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.open_artist = None;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(18.0))
                        .child(cover_box(avatar, 110.0, 55.0, c))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(26.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.text_primary)
                                        .child(artist.name),
                                )
                                .when(!artist.summary.is_empty(), |el| {
                                    let bio = artist.summary.split_whitespace().collect::<Vec<_>>().join(" ");
                                    el.child(
                                        div()
                                            .max_h(px(58.0))
                                            .line_height(px(19.0))
                                            .overflow_hidden()
                                            .text_size(px(13.0))
                                            .text_color(c.text_secondary)
                                            .child(bio),
                                    )
                                })
                                .child(
                                    div()
                                        .pt(px(4.0))
                                        .child(
                                            div()
                                                .id("art-play-all")
                                                .w(px(110.0))
                                                .px(px(16.0))
                                                .py(px(8.0))
                                                .rounded(px(20.0))
                                                .bg(c.play_btn_bg())
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .gap(px(6.0))
                                                .cursor_pointer()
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
                                                    if let Some(a) = this.artists.get(idx) {
                                                        let songs: Vec<Song> = a
                                                            .songs
                                                            .iter()
                                                            .map(|&si| this.all_songs[si].clone())
                                                            .collect();
                                                        this.play_list(songs, 0);
                                                        cx.notify();
                                                    }
                                                })),
                                        ),
                                ),
                        ),
                ),
        )
        .child(
            uniform_list(
                "artist-songs",
                count,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    let Some(a) = this.artists.get(idx) else { return Vec::new() };
                    let mut rows = Vec::with_capacity(range.len());
                    for row in range {
                        let song = this.all_songs[a.songs[row]].clone();
                        let is_cur = current_key.as_deref() == Some(song.key());
                        let t_px = this.cover_px(48);
                        let thumb = song.cover_url.as_deref().and_then(|u| this.covers.get_or_request(u, t_px, false));
                        let s_next = song.clone();
                        let s_add = song.clone();
                        let s_menu = song.clone();
                        rows.push(song_row(
                            ("art-s", row),
                            row + 1,
                            &song,
                            thumb,
                            is_cur,
                            c,
                            cx.listener(move |this, _, _, cx| {
                                if let Some(a) = this.artists.get(idx) {
                                    let songs: Vec<Song> =
                                        a.songs.iter().map(|&si| this.all_songs[si].clone()).collect();
                                    this.play_list(songs, row);
                                    cx.notify();
                                }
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
                        ));
                    }
                    rows
                }),
            )
            .track_scroll(app.artist_songs_scroll.clone())
            .flex_1()
            .w_full(),
        )
}

// =============================================================================
// EXPLORE (Community Playlists)
// =============================================================================

fn render_explore_grid(
    app: &mut NeuroApp,
    c: Colors,
    window: &mut Window,
    cx: &mut Context<NeuroApp>,
) -> impl IntoElement {
    let win_w: f32 = window.viewport_size().width.into();
    let sidebar_w = if app.sidebar_collapsed { SIDEBAR_COLLAPSED } else { SIDEBAR_WIDTH };
    let drawer_w = if app.queue_open {
        380.0
    } else if app.p2.chat_open {
        360.0
    } else {
        0.0
    };
    let avail = (win_w - sidebar_w - drawer_w - 60.0).max(360.0);
    let cols = ((avail / 208.0).floor() as usize).clamp(2, 7);
    let gap = 12.0;
    let card_w = ((avail - (cols.saturating_sub(1) as f32) * gap) / cols as f32).floor().max(156.0);
    let card_cover = (card_w - 16.0).max(140.0);
    let total = app.explore_items.len();
    let row_count = total.div_ceil(cols);

    let sorts = [
        ("ex-updated", "Recently updated", ExploreSort::Updated),
        ("ex-plays", "Most played", ExploreSort::Plays),
        ("ex-name", "Name", ExploreSort::Name),
    ];
    let ex_focused = app.p2.active_input == ActiveInput::ExploreSearch;
    let ex_query = app.explore_query.clone();

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(22.0))
                .pb(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .child("Explore"),
                        )
                        .child(div().flex().gap(px(8.0)).children(sorts.into_iter().map(|(id, label, s)| {
                            let active = app.explore_sort == s;
                            div()
                                .id(id)
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(16.0))
                                .bg(if active { c.primary_soft } else { c.bg_elevated })
                                .border_1()
                                .border_color(if active { c.border_accent } else { c.border_subtle })
                                .text_size(px(13.0))
                                .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                .text_color(if active { c.primary } else { c.text_secondary })
                                .cursor_pointer()
                                .hover(move |st| st.bg(c.bg_hover))
                                .child(label)
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                    if this.explore_sort != s {
                                        this.explore_sort = s;
                                        this.load_explore_page(true);
                                        cx.notify();
                                    }
                                }))
                        }))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("ex-search-in")
                                .h(px(38.0))
                                .w(px(360.0))
                                .px(px(12.0))
                                .rounded(px(10.0))
                                .bg(c.bg_secondary)
                                .border_1()
                                .border_color(if ex_focused { c.primary } else { c.border_subtle })
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.active_input = ActiveInput::ExploreSearch;
                                    cx.notify();
                                }))
                                .child(icon("search", 16.0, if ex_focused { c.primary } else { c.text_muted }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(13.0))
                                        .text_color(if ex_query.is_empty() { c.text_muted } else { c.text_primary })
                                        .child(if ex_query.is_empty() && !ex_focused {
                                            "Search community playlists…".to_owned()
                                        } else if ex_focused {
                                            format!("{ex_query}|")
                                        } else {
                                            ex_query.clone()
                                        }),
                                )
                                .when(!ex_query.is_empty(), |el| {
                                    el.child(icon_button(
                                        "ex-search-clr",
                                        "close",
                                        15.0,
                                        false,
                                        true,
                                        c,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.explore_query.clear();
                                            this.load_explore_page(true);
                                            cx.notify();
                                        }),
                                    ))
                                }),
                        )
                        .child(
                            div()
                                .id("ex-search-go")
                                .h(px(38.0))
                                .px(px(14.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .border_1()
                                .border_color(c.border_subtle)
                                .flex()
                                .items_center()
                                .text_size(px(13.0))
                                .text_color(c.text_primary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.bg_hover))
                                .child("Search")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.load_explore_page(true);
                                    cx.notify();
                                })),
                        ),
                ),
        )
        .child(if total == 0 {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c.text_muted)
                .child(if app.explore_loading {
                    "Loading community playlists…".to_owned()
                } else if let Some(ref e) = app.explore_error {
                    e.clone()
                } else {
                    "No playlists found.".to_owned()
                })
                .into_any_element()
        } else {
            uniform_list(
                "explore-grid",
                row_count,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    let mut rows = Vec::with_capacity(range.len());
                    for row_idx in range {
                        let start = row_idx * cols;
                        let end = (start + cols).min(this.explore_items.len());
                        let mut cards = Vec::with_capacity(cols);
                        for idx in start..end {
                            let pl = &this.explore_items[idx];
                            let title = pl.title.clone();
                            let sub = format!("{} songs · {} plays", pl.song_count, format_count(pl.play_count as u64));
                            let card_px = this.cover_px(card_cover.round() as u32);
                            let cover = pl.display_cover().and_then(|u| this.covers.get_or_request(u, card_px, false));
                            let grp: SharedString = format!("ex-{idx}").into();
                            cards.push(
                                div()
                                    .id(("ex-card", idx))
                                    .group(grp.clone())
                                    .w(px(card_w))
                                    .flex_shrink_0()
                                    .overflow_hidden()
                                    .p(px(8.0))
                                    .rounded(px(12.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(c.bg_secondary))
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                        this.open_explore_playlist(idx);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .relative()
                                            .w(px(card_cover))
                                            .h(px(card_cover))
                                            .flex_shrink_0()
                                            .rounded(px(10.0))
                                            .overflow_hidden()
                                            .bg(c.bg_elevated)
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(if let Some(im) = cover {
                                                img(im)
                                                    .w(px(card_cover))
                                                    .h(px(card_cover))
                                                    .rounded(px(10.0))
                                                    .object_fit(ObjectFit::Cover)
                                                    .into_any_element()
                                            } else {
                                                icon("music-note", 48.0, c.text_muted).into_any_element()
                                            })
                                            .child(
                                                div()
                                                    .absolute()
                                                    .right(px(8.0))
                                                    .bottom(px(8.0))
                                                    .w(px(38.0))
                                                    .h(px(38.0))
                                                    .rounded(px(19.0))
                                                    .bg(c.primary)
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .opacity(0.0)
                                                    .group_hover(grp, |s| s.opacity(1.0))
                                                    .child(icon("play", 22.0, c.bg_primary)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w(px(card_cover))
                                            .h(px(36.0))
                                            .line_height(px(18.0))
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c.text_primary)
                                            .overflow_hidden()
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .w(px(card_cover))
                                            .text_size(px(13.0))
                                            .text_color(c.text_muted)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(sub),
                                    )
                                    .into_any_element(),
                            );
                        }
                        while cards.len() < cols {
                            cards.push(div().w(px(card_w)).flex_shrink_0().into_any_element());
                        }
                        rows.push(div().w_full().px(px(18.0)).pb(px(12.0)).flex().gap(px(gap)).children(cards));
                    }
                    rows
                }),
            )
            .track_scroll(app.explore_scroll.clone())
            .flex_1()
            .w_full()
            .into_any_element()
        })
        .when(app.explore_more && !app.explore_items.is_empty(), |el| {
            el.child(
                div()
                    .py(px(10.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id("ex-load-more")
                            .px(px(18.0))
                            .py(px(7.0))
                            .rounded(px(18.0))
                            .bg(c.bg_elevated)
                            .text_size(px(13.0))
                            .text_color(c.text_primary)
                            .cursor_pointer()
                            .hover(move |s| s.bg(c.bg_hover))
                            .child(if app.explore_loading { "Loading…" } else { "Load more" })
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.load_explore_page(false);
                                cx.notify();
                            })),
                    ),
            )
        })
}

fn render_explore_detail(app: &mut NeuroApp, idx: usize, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let Some(pl) = app.explore_items.get(idx).cloned() else {
        return div().p(px(24.0)).text_color(c.text_muted).child("Playlist not found.");
    };
    let hero_px = app.cover_px(148);
    let cover = pl.display_cover().and_then(|u| app.covers.get_or_request(u, hero_px, false));
    let search_q = app.p2.explore_pl_search.clone();
    let search_focused = app.p2.active_input == ActiveInput::ExplorePlaylistSearch;
    let q_low = search_q.trim().to_lowercase();
    let filtered_indices: Vec<usize> = app
        .explore_detail_songs
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            q_low.is_empty()
                || s.title.to_lowercase().contains(&q_low)
                || s.artist.to_lowercase().contains(&q_low)
                || s.cover_artists.to_lowercase().contains(&q_low)
        })
        .map(|(i, _)| i)
        .collect();
    let count = filtered_indices.len();
    let idx_list = std::sync::Arc::new(filtered_indices);
    let current_key = app.now_song().map(|s| s.key().to_owned());

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(18.0))
                .pb(px(14.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .id("ex-back")
                        .w(px(104.0))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .bg(c.surface_subtle)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.bg_hover))
                        .child(icon("back", 16.0, c.text_secondary))
                        .child(div().text_size(px(13.0)).text_color(c.text_secondary).child("Explore"))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.open_explore = None;
                            this.p2.explore_pl_search.clear();
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(20.0))
                        .child(cover_box(cover, 140.0, 14.0, c))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(26.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.text_primary)
                                        .child(pl.title),
                                )
                                .when(!pl.description.is_empty(), |el| {
                                    el.child(div().text_size(px(14.0)).text_color(c.text_secondary).child(pl.description))
                                })
                                .child(
                                    div()
                                        .pt(px(4.0))
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .id("ex-play-all")
                                                .px(px(18.0))
                                                .py(px(8.0))
                                                .rounded(px(20.0))
                                                .bg(c.play_btn_bg())
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(c.play_btn_hover_bg()))
                                                .child(icon("play", 18.0, c.bg_primary))
                                                .child(
                                                    div()
                                                        .text_size(px(14.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(c.bg_primary)
                                                        .child("Play"),
                                                )
                                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                    if !this.explore_detail_songs.is_empty() {
                                                        this.state.queue.set_shuffle(false);
                                                        this.play_list(this.explore_detail_songs.clone(), 0);
                                                        cx.notify();
                                                    }
                                                })),
                                        )
                                        .child(
                                            div()
                                                .id("ex-play-last")
                                                .px(px(14.0))
                                                .py(px(8.0))
                                                .rounded(px(20.0))
                                                .bg(c.bg_elevated)
                                                .border_1()
                                                .border_color(c.border_subtle)
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(c.bg_hover))
                                                .child(icon("swap-vert", 17.0, c.text_primary))
                                                .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(c.text_primary).child("Play from last"))
                                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                    let songs = this.explore_detail_songs.clone();
                                                    this.play_list_from_last(songs);
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            div()
                                                .id("ex-shuffle")
                                                .px(px(14.0))
                                                .py(px(8.0))
                                                .rounded(px(20.0))
                                                .bg(c.bg_elevated)
                                                .border_1()
                                                .border_color(c.border_subtle)
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(c.bg_hover))
                                                .child(icon("shuffle", 17.0, c.text_primary))
                                                .child(div().text_size(px(13.0)).font_weight(FontWeight::MEDIUM).text_color(c.text_primary).child("Shuffle"))
                                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                    if !this.explore_detail_songs.is_empty() {
                                                        this.state.queue.set_shuffle(true);
                                                        this.play_list(this.explore_detail_songs.clone(), 0);
                                                        cx.notify();
                                                    }
                                                })),
                                        ),
                                ),
                        ),
                )
                // Search inside playlist bar
                .child(
                    div()
                        .id("ex-pl-search")
                        .h(px(38.0))
                        .max_w(px(380.0))
                        .px(px(12.0))
                        .rounded(px(10.0))
                        .bg(c.bg_secondary)
                        .border_1()
                        .border_color(if search_focused { c.primary } else { c.border_subtle })
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.p2.active_input = ActiveInput::ExplorePlaylistSearch;
                            cx.notify();
                        }))
                        .child(icon("search", 16.0, if search_focused { c.primary } else { c.text_muted }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(13.0))
                                .text_color(if search_q.is_empty() { c.text_muted } else { c.text_primary })
                                .child(if search_q.is_empty() && !search_focused {
                                    "Filter songs in this playlist…".to_owned()
                                } else if search_focused {
                                    format!("{search_q}|")
                                } else {
                                    search_q.clone()
                                }),
                        )
                        .when(!search_q.is_empty(), |el| {
                            el.child(icon_button(
                                "ex-pl-s-clr",
                                "close",
                                15.0,
                                false,
                                true,
                                c,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.explore_pl_search.clear();
                                    cx.notify();
                                }),
                            ))
                        }),
                ),
        )
        .child(if app.explore_detail_loading || count == 0 {
            let message = if app.explore_detail_loading {
                "Loading tracks…".to_owned()
            } else if let Some(e) = &app.explore_detail_error {
                format!("Couldn't load this playlist: {e}")
            } else if app.explore_detail_songs.is_empty() {
                "This playlist has no playable songs.".to_owned()
            } else {
                format!("No songs match “{}”.", search_q.trim())
            };
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c.text_muted)
                .child(message)
                .into_any_element()
        } else {
            uniform_list(
                "explore-songs",
                count,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    let mut rows = Vec::with_capacity(range.len());
                    for row in range {
                        let Some(&orig_idx) = idx_list.get(row) else { continue };
                        let Some(song) = this.explore_detail_songs.get(orig_idx).cloned() else { continue };
                        let is_cur = current_key.as_deref() == Some(song.key());
                        let t_px = this.cover_px(48);
                        let thumb = song.cover_url.as_deref().and_then(|u| this.covers.get_or_request(u, t_px, false));
                        let s_next = song.clone();
                        let s_add = song.clone();
                        let s_menu = song.clone();
                        rows.push(song_row(
                            ("ex-s", orig_idx),
                            orig_idx + 1,
                            &song,
                            thumb,
                            is_cur,
                            c,
                            cx.listener(move |this, _, _, cx| {
                                this.play_list(this.explore_detail_songs.clone(), orig_idx);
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
                        ));
                    }
                    rows
                }),
            )
            .track_scroll(app.explore_songs_scroll.clone())
            .flex_1()
            .w_full()
            .into_any_element()
        })
}

// =============================================================================
// RADIO
// =============================================================================

fn render_radio(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let state = app.radio_state.clone();
    let rad_px = app.cover_px(170);
    let cover = state
        .as_ref()
        .and_then(|r| r.current.as_ref())
        .and_then(|s| s.cover_url.as_deref())
        .and_then(|u| app.covers.get_or_request(u, rad_px, false));

    div()
        .id("radio-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(24.0))
        .child(
            div()
                .rounded(px(16.0))
                .bg(c.radio_card_bg())
                .border_1()
                .border_color(c.border_accent)
                .p(px(24.0))
                .flex()
                .items_center()
                .gap(px(24.0))
                .child(cover_box(cover, 170.0, 14.0, c))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .px(px(10.0))
                                        .py(px(3.0))
                                        .rounded(px(10.0))
                                        .bg(c.accent)
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.bg_primary)
                                        .child("● 24/7 LIVE RADIO"),
                                )
                                .when_some(state.as_ref(), |el, st| {
                                    el.child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(c.text_secondary)
                                            .child(if st.playlist_name.trim().is_empty() {
                                                format!("{} listening", st.listener_count)
                                            } else {
                                                format!("{} listening · {}", st.listener_count, st.playlist_name)
                                            }),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .child(
                                    state
                                        .as_ref()
                                        .and_then(|s| s.current.as_ref())
                                        .map(|c| c.title.clone())
                                        .unwrap_or_else(|| app.radio_idle_title().into()),
                                ),
                        )
                        .when_some(state.as_ref().and_then(|s| s.current.as_ref()), |el, cur| {
                            el.child(
                                div()
                                    .text_size(px(15.0))
                                    .text_color(c.text_secondary)
                                    .child(format!("{} · {}", cur.original_artists.join(", "), cur.cover_artist_display())),
                            )
                        })
                        .child(
                            div()
                                .pt(px(8.0))
                                .flex()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .id("radio-play-btn")
                                        .px(px(20.0))
                                        .py(px(10.0))
                                        .rounded(px(22.0))
                                        .bg(c.play_btn_bg())
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(c.play_btn_hover_bg()))
                                        .child(icon(if app.live_radio() && app.playing { "pause" } else { "play" }, 20.0, c.bg_primary))
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c.bg_primary)
                                                .child(if app.live_radio() && app.playing { "Pause Radio" } else { "Listen Now" }),
                                        )
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            if this.live_radio() {
                                                this.toggle_play_pause();
                                            } else {
                                                this.play_radio();
                                            }
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id("radio-chat-btn")
                                        .px(px(16.0))
                                        .py(px(10.0))
                                        .rounded(px(22.0))
                                        .bg(if app.p2.chat_open { c.primary_soft } else { c.bg_elevated })
                                        .border_1()
                                        .border_color(if app.p2.chat_open { c.border_accent } else { c.border_subtle })
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(c.bg_hover))
                                        .child(icon("chat", 18.0, if app.p2.chat_open { c.primary } else { c.text_primary }))
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(if app.p2.chat_open { c.primary } else { c.text_primary })
                                                .child(if app.p2.chat_open { "Hide Chat" } else { "Live Chat" }),
                                        )
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.chat_toggle();
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
        )
        .when_some(state, |el, st| {
            el.child(
                div()
                    .flex()
                    .gap(px(18.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .rounded(px(14.0))
                            .bg(with_alpha(c.bg_secondary, 0.7))
                            .p(px(18.0))
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c.text_primary)
                                    .child("Coming up next"),
                            )
                            .children(st.upcoming.into_iter().map(|s| {
                                div()
                                    .py(px(6.0))
                                    .border_b_1()
                                    .border_color(c.border_subtle)
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c.text_primary)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(s.title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(c.text_secondary)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(s.original_artists.join(", ")),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .rounded(px(14.0))
                            .bg(with_alpha(c.bg_secondary, 0.7))
                            .p(px(18.0))
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c.text_primary)
                                    .child("Recently played"),
                            )
                            .children(st.history.into_iter().take(10).map(|s| {
                                div()
                                    .py(px(6.0))
                                    .border_b_1()
                                    .border_color(c.border_subtle)
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(c.text_primary)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(s.title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(c.text_muted)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(s.original_artists.join(", ")),
                                    )
                            })),
                    ),
            )
        })
}

// =============================================================================
// NOW PLAYING (1:1 port of screens/now_playing.slint)
// =============================================================================

fn render_now_playing(
    app: &mut NeuroApp,
    c: Colors,
    window: &mut Window,
    cx: &mut Context<NeuroApp>,
) -> impl IntoElement {
    let Some(song) = app.now_song().cloned() else {
        return div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .child(icon("music-note", 48.0, c.text_muted))
            .child(div().text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD).text_color(c.text_primary).child("Nothing playing"))
            .child(div().text_size(px(14.0)).text_color(c.text_muted).child("Play any song to open Now Playing."));
    };

    let hero_px = app.cover_px(300);
    let hero = song.cover_url.as_deref().and_then(|u| app.covers.get_or_request(u, hero_px, false));
    let backdrop = song.cover_url.as_deref().and_then(|u| app.covers.get_or_request(u, 256, true));
    let active_lyric = app.lyrics.lyrics.as_ref().and_then(|l| {
        if l.synced {
            lyrics::active_line(&l.lines, app.position_ms)
        } else {
            None
        }
    });
    let progress = if app.duration_ms > 0 {
        (app.position_ms as f32 / app.duration_ms as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let win_w: f32 = window.bounds().size.width.into();
    let win_h: f32 = window.bounds().size.height.into();
    let side = ((win_w * 0.34) - 64.0).min(win_h - 340.0).clamp(150.0, 300.0);
    let bars = app.viz_bars;
    let viz_on = app.viz_on;
    let shuffle = app.state.queue.shuffle();
    let repeat = app.state.queue.repeat();
    let locked = app.live_radio();
    let entity = cx.entity().downgrade();

    let lyrics_from_lrclib =
        app.lyrics.lyrics.as_ref().is_some_and(|l| l.source == lyrics::LyricsSource::Lrclib);
    let lyrics_col: AnyElement = if app.lyrics.status == LyricsStatus::Loading {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_color(c.text_secondary)
            .child("Loading lyrics…")
            .into_any_element()
    } else if let Some(ref lyr) = app.lyrics.lyrics {
        let synced = lyr.synced;
        let lines = lyr.lines.clone();
        div()
            .id("np-lyrics-scroll")
            .track_scroll(&app.lyrics_vscroll)
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .children(lines.into_iter().enumerate().map(|(i, line)| {
                let is_act = active_lyric == Some(i);
                let ms = line.ms;
                let text = if line.text.is_empty() { "♪".to_owned() } else { line.text };
                div()
                    .id(("np-lyr", i))
                    .px(px(16.0))
                    .py(px(9.0))
                    .rounded(px(10.0))
                    .text_size(if is_act { px(22.0) } else { px(17.0) })
                    .line_height(if is_act { px(30.0) } else { px(25.0) })
                    .font_weight(if is_act { FontWeight::BOLD } else { FontWeight::MEDIUM })
                    .text_color(if is_act { c.text_primary } else { with_alpha(c.text_secondary, 0.55) })
                    .cursor_pointer()
                    .hover(move |s| s.bg(with_alpha(c.bg_elevated, 0.45)).text_color(c.text_primary))
                    .child(text)
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        if synced {
                            this.seek_to(ms);
                            cx.notify();
                        }
                    }))
            }))
            // LRCLIB's terms ask for credit when its lyrics are shown.
            .when(lyrics_from_lrclib, |el| {
                el.child(
                    div().pt(px(16.0)).text_size(px(12.0)).text_color(c.text_muted).child("Lyrics from LRCLIB"),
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
            .child(if app.lyrics.status == LyricsStatus::Failed {
                "Couldn't load lyrics."
            } else {
                "No lyrics for this song."
            })
            .into_any_element()
    };

    div()
        .relative()
        .size_full()
        .overflow_hidden()
        // 1. Blurred cover backdrop
        .when_some(backdrop, |el, bg| {
            el.child(img(bg).absolute().inset_0().size_full().object_fit(ObjectFit::Cover))
        })
        // 2. Vertical darkening scrim (55% -> 86%)
        .child(
            div().absolute().inset_0().bg(linear_gradient(
                180.0,
                linear_color_stop(with_alpha(c.bg_primary, 0.55), 0.0),
                linear_color_stop(with_alpha(c.bg_primary, 0.88), 1.0),
            )),
        )
        // 3. Full-width 32% bottom 64-bar gradient visualizer (exact now_playing.slint)
        .when(viz_on, |el| {
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(relative(0.32))
                    .px(px(24.0))
                    .flex()
                    .items_end()
                    .gap(px(3.0))
                    .children(bars.into_iter().map(|b| {
                        div()
                            .flex_1()
                            .h(relative(b.clamp(0.015, 1.0)))
                            .rounded_t(px(2.0))
                            .bg(linear_gradient(
                                0.0,
                                linear_color_stop(with_alpha(c.primary, 0.55), 0.0),
                                linear_color_stop(with_alpha(c.primary, 0.14), 1.0),
                            ))
                    })),
            )
        })
        // 4. Foreground 42% / 58% split
        .child(
            div()
                .relative()
                .size_full()
                .p(px(24.0))
                .flex()
                .gap(px(24.0))
                // LEFT 42%
                .child(
                    div()
                        .w(relative(0.42))
                        .h_full()
                        .overflow_hidden()
                        .px(px(16.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .rounded(px(18.0))
                                .border_1()
                                .border_color(c.border_default)
                                .overflow_hidden()
                                .flex_shrink_0()
                                .child(cover_box(hero, side, 18.0, c)),
                        )
                        .child(div().h(px(8.0)))
                        .child(
                            div()
                                .w_full()
                                .text_size(px(24.0))
                                .line_height(px(30.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .text_center()
                                .child(song.title.clone()),
                        )
                        .child(
                            div()
                                .w_full()
                                .text_size(px(16.0))
                                .text_color(c.text_secondary)
                                .text_center()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(artist_line(&song)),
                        )
                        .when_some(song.art_credit.filter(|s| !s.is_empty()), |el, cred| {
                            el.child(div().text_size(px(13.0)).text_color(c.text_muted).child(format!("Art: {cred}")))
                        })
                        .child(div().h(px(6.0)))
                        // Seek bar (or LIVE badge on radio)
                        .child(if locked {
                            div()
                                .px(px(10.0))
                                .py(px(3.0))
                                .rounded(px(10.0))
                                .bg(c.accent)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.bg_primary)
                                .child("● LIVE RADIO")
                                .into_any_element()
                        } else {
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(gradient_bar("np-seek", progress, app.np_seek_bounds.clone(), c, move |frac, _, cx| {
                                    let _ = entity.update(cx, |this, cx| {
                                        if this.duration_ms > 0 {
                                            this.seek_to((frac * this.duration_ms as f32).round() as u64);
                                            cx.notify();
                                        }
                                    });
                                }))
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .justify_between()
                                        .text_size(px(12.0))
                                        .text_color(c.text_secondary)
                                        .child(format_ms(app.position_ms))
                                        .child(format_ms(app.duration_ms)),
                                )
                                .into_any_element()
                        })
                        // Transport + visualizer + sound + fullscreen
                        .child(
                            div()
                                .pt(px(6.0))
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(icon_button(
                                    "np-shuf",
                                    "shuffle",
                                    19.0,
                                    shuffle && !locked,
                                    !locked,
                                    c,
                                    cx.listener(|this, _, _, cx| {
                                        this.toggle_shuffle();
                                        cx.notify();
                                    }),
                                ))
                                .child(icon_button(
                                    "np-prev",
                                    "previous",
                                    22.0,
                                    false,
                                    !locked,
                                    c,
                                    cx.listener(|this, _, _, cx| {
                                        this.play_previous();
                                        cx.notify();
                                    }),
                                ))
                                .child(
                                    div()
                                        .id("np-play")
                                        .w(px(48.0))
                                        .h(px(48.0))
                                        .rounded(px(24.0))
                                        .bg(c.play_btn_bg())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(c.play_btn_hover_bg()))
                                        .child(icon(if app.playing { "pause" } else { "play" }, 28.0, c.bg_primary))
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.toggle_play_pause();
                                            cx.notify();
                                        })),
                                )
                                .child(icon_button(
                                    "np-next",
                                    "next",
                                    22.0,
                                    false,
                                    !locked,
                                    c,
                                    cx.listener(|this, _, _, cx| {
                                        this.play_next();
                                        cx.notify();
                                    }),
                                ))
                                .child(icon_button(
                                    "np-rep",
                                    if repeat == RepeatMode::One { "repeat-one" } else { "repeat" },
                                    19.0,
                                    repeat != RepeatMode::Off && !locked,
                                    !locked,
                                    c,
                                    cx.listener(|this, _, _, cx| {
                                        this.cycle_repeat();
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .pt(px(4.0))
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(icon_button(
                                    "np-viz-btn",
                                    "equalizer",
                                    19.0,
                                    viz_on,
                                    true,
                                    c,
                                    cx.listener(|this, _, _, cx| {
                                        this.viz_on = !this.viz_on;
                                        this.sync_tap();
                                        cx.notify();
                                    }),
                                ))
                                .child(icon_button(
                                    "np-fx-btn",
                                    "tune",
                                    19.0,
                                    !app.effects.is_neutral(),
                                    true,
                                    c,
                                    cx.listener(|this, _, _, cx| {
                                        this.sound_tab = SoundTab::Effects;
                                        this.sound_open = true;
                                        cx.notify();
                                    }),
                                ))
                                .child(icon_button(
                                    "np-fs-btn",
                                    if app.np_fullscreen { "fullscreen-exit" } else { "fullscreen" },
                                    19.0,
                                    app.np_fullscreen,
                                    true,
                                    c,
                                    cx.listener(|this, _, _, cx| {
                                        this.np_fullscreen = !this.np_fullscreen;
                                        cx.notify();
                                    }),
                                )),
                        ),
                )
                // RIGHT 58%: Lyrics
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .min_w_0()
                        .py(px(12.0))
                        .flex()
                        .flex_col()
                        .child(lyrics_col),
                ),
        )
        // Fullscreen floating exit button
        .when(app.np_fullscreen, |el| {
            el.child(
                div()
                    .id("np-fs-exit")
                    .absolute()
                    .top(px(18.0))
                    .left(px(18.0))
                    .px(px(12.0))
                    .py(px(7.0))
                    .rounded(px(18.0))
                    .bg(with_alpha(c.bg_elevated, 0.72))
                    .border_1()
                    .border_color(c.border_default)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.bg_hover))
                    .child(icon("fullscreen-exit", 17.0, c.text_primary))
                    .child(div().text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(c.text_primary).child("Exit fullscreen"))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.np_fullscreen = false;
                        cx.notify();
                    })),
            )
        })
}

// =============================================================================
// SOUNDBITES / QUOTES / VIDEOS / STATS
// =============================================================================

fn render_soundbites(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let tags = [
        ("sb-all", "All", None),
        ("sb-neuro", "Neuro", Some(0u8)),
        ("sb-evil", "Evil", Some(1)),
        ("sb-vedal", "Vedal", Some(2)),
        ("sb-other", "Other", Some(3)),
    ];
    let count = app.soundbites.items.len();
    let soundbites_view = app.soundbites.view("soundbites");
    let current_key = app.now_song().map(|s| s.key().to_owned());
    let sb_focused = app.p2.active_input == ActiveInput::SoundbitesSearch;
    let sb_query = app.soundbites_query.clone();

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(22.0))
                .pb(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(28.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Soundbites"))
                        .child(div().flex().gap(px(6.0)).children(tags.into_iter().map(|(id, lbl, t)| {
                            let active = app.soundbites_tag == t;
                            div()
                                .id(id)
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(14.0))
                                .bg(if active { c.primary_soft } else { c.bg_elevated })
                                .border_1()
                                .border_color(if active { c.border_accent } else { c.border_subtle })
                                .text_size(px(13.0))
                                .text_color(if active { c.primary } else { c.text_secondary })
                                .cursor_pointer()
                                .child(lbl)
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                    this.soundbites_tag = t;
                                    this.load_soundbites_page(true);
                                    cx.notify();
                                }))
                        }))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("sb-search-in")
                                .h(px(38.0))
                                .w(px(360.0))
                                .px(px(12.0))
                                .rounded(px(10.0))
                                .bg(c.bg_secondary)
                                .border_1()
                                .border_color(if sb_focused { c.primary } else { c.border_subtle })
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.active_input = ActiveInput::SoundbitesSearch;
                                    cx.notify();
                                }))
                                .child(icon("search", 16.0, if sb_focused { c.primary } else { c.text_muted }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(13.0))
                                        .text_color(if sb_query.is_empty() { c.text_muted } else { c.text_primary })
                                        .child(if sb_query.is_empty() && !sb_focused {
                                            "Search soundbites…".to_owned()
                                        } else if sb_focused {
                                            format!("{sb_query}|")
                                        } else {
                                            sb_query.clone()
                                        }),
                                )
                                .when(!sb_query.is_empty(), |el| {
                                    el.child(icon_button(
                                        "sb-search-clr",
                                        "close",
                                        15.0,
                                        false,
                                        true,
                                        c,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.soundbites_query.clear();
                                            this.load_soundbites_page(true);
                                            cx.notify();
                                        }),
                                    ))
                                }),
                        )
                        .child(
                            div()
                                .id("sb-search-go")
                                .h(px(38.0))
                                .px(px(14.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .border_1()
                                .border_color(c.border_subtle)
                                .flex()
                                .items_center()
                                .text_size(px(13.0))
                                .text_color(c.text_primary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.bg_hover))
                                .child("Search")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.load_soundbites_page(true);
                                    cx.notify();
                                })),
                        ),
                ),
        )
        .child(if soundbites_view.ui == ListUi::Loading {
            div().flex_1().flex().items_center().justify_center().text_color(c.text_muted).child("Loading soundbites…").into_any_element()
        } else if count == 0 {
            let retry: Option<Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>> = (soundbites_view.ui == ListUi::Failed).then(|| {
                Box::new(cx.listener(|this, _, _, cx| {
                    this.load_soundbites_page(true);
                    cx.notify();
                })) as Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>
            });
            status_message("soundbites-retry", soundbites_view.message.clone(), c, retry)
        } else {
            uniform_list(
                "sb-list",
                count,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    let mut rows = Vec::with_capacity(range.len());
                    for i in range {
                        let song = this.soundbites.items[i].to_song();
                        let is_cur = current_key.as_deref() == Some(song.key());
                        let t_px = this.cover_px(48);
                        let thumb = song.cover_url.as_deref().and_then(|u| this.covers.get_or_request(u, t_px, false));
                        let s_next = song.clone();
                        let s_add = song.clone();
                        let s_menu = song.clone();
                        rows.push(song_row(
                            ("sb-r", i),
                            i + 1,
                            &song,
                            thumb,
                            is_cur,
                            c,
                            cx.listener(move |this, _, _, cx| {
                                let all: Vec<Song> = this.soundbites.items.iter().map(|b| b.to_song()).collect();
                                this.play_list(all, i);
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
                        ));
                    }
                    rows
                }),
            )
            .track_scroll(app.soundbites_scroll.clone())
            .flex_1()
            .w_full()
            .into_any_element()
        })
        .when(soundbites_view.can_load_more, |el| {
            el.child(
                div()
                    .py(px(10.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id("sb-load-more")
                            .px(px(18.0))
                            .py(px(7.0))
                            .rounded(px(18.0))
                            .bg(c.bg_elevated)
                            .text_size(px(13.0))
                            .text_color(c.text_primary)
                            .cursor_pointer()
                            .hover(move |s| s.bg(c.bg_hover))
                            .child(if app.soundbites.loading { "Loading…".to_owned() } else if let Some(e) = soundbites_view.more_failed.as_ref() { format!("Couldn't load more: {e} · Retry") } else { "Load more".to_owned() })
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.load_soundbites_page(false);
                                cx.notify();
                            })),
                    ),
            )
        })
}

fn render_quotes(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let chars = [
        ("qt-all", "All", None),
        ("qt-neuro", "Neuro", Some(0u8)),
        ("qt-evil", "Evil", Some(1)),
        ("qt-hiyori", "Neuro (Hiyori)", Some(3)),
    ];
    let count = app.quotes.items.len();
    let quotes_view = app.quotes.view("quotes");
    let qt_focused = app.p2.active_input == ActiveInput::QuotesSearch;
    let qt_query = app.quotes_query.clone();

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(22.0))
                .pb(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(28.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Quotes"))
                        .child(div().flex().gap(px(6.0)).children(chars.into_iter().map(|(id, lbl, ch)| {
                            let active = app.quotes_character == ch;
                            div()
                                .id(id)
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(14.0))
                                .bg(if active { c.primary_soft } else { c.bg_elevated })
                                .border_1()
                                .border_color(if active { c.border_accent } else { c.border_subtle })
                                .text_size(px(13.0))
                                .text_color(if active { c.primary } else { c.text_secondary })
                                .cursor_pointer()
                                .child(lbl)
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                    this.quotes_character = ch;
                                    this.load_quotes_page(true);
                                    cx.notify();
                                }))
                        }))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("qt-search-in")
                                .h(px(38.0))
                                .w(px(360.0))
                                .px(px(12.0))
                                .rounded(px(10.0))
                                .bg(c.bg_secondary)
                                .border_1()
                                .border_color(if qt_focused { c.primary } else { c.border_subtle })
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.active_input = ActiveInput::QuotesSearch;
                                    cx.notify();
                                }))
                                .child(icon("search", 16.0, if qt_focused { c.primary } else { c.text_muted }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(13.0))
                                        .text_color(if qt_query.is_empty() { c.text_muted } else { c.text_primary })
                                        .child(if qt_query.is_empty() && !qt_focused {
                                            "Search quotes…".to_owned()
                                        } else if qt_focused {
                                            format!("{qt_query}|")
                                        } else {
                                            qt_query.clone()
                                        }),
                                )
                                .when(!qt_query.is_empty(), |el| {
                                    el.child(icon_button(
                                        "qt-search-clr",
                                        "close",
                                        15.0,
                                        false,
                                        true,
                                        c,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.quotes_query.clear();
                                            this.load_quotes_page(true);
                                            cx.notify();
                                        }),
                                    ))
                                }),
                        )
                        .child(
                            div()
                                .id("qt-search-go")
                                .h(px(38.0))
                                .px(px(14.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .border_1()
                                .border_color(c.border_subtle)
                                .flex()
                                .items_center()
                                .text_size(px(13.0))
                                .text_color(c.text_primary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.bg_hover))
                                .child("Search")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.load_quotes_page(true);
                                    cx.notify();
                                })),
                        ),
                ),
        )
        .child(if quotes_view.ui == ListUi::Loading {
            div().flex_1().flex().items_center().justify_center().text_color(c.text_muted).child("Loading quotes…").into_any_element()
        } else if count == 0 {
            let retry: Option<Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>> = (quotes_view.ui == ListUi::Failed).then(|| {
                Box::new(cx.listener(|this, _, _, cx| {
                    this.load_quotes_page(true);
                    cx.notify();
                })) as Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>
            });
            status_message("quotes-retry", quotes_view.message.clone(), c, retry)
        } else {
            let quotes = app.quotes.items.clone();
            div()
                .id("quotes-vscroll")
                .track_scroll(&app.quotes_vscroll)
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .px(px(24.0))
                .pb(px(20.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(quotes.into_iter().enumerate().map(|(i, q)| {
                    let who = media::quote_character_label(q.character);
                    let meta = format!(
                        "{} · {} upvotes{}",
                        who,
                        q.upvotes,
                        q.date.as_deref().map(|d| format!(" · {d}")).unwrap_or_default()
                    );
                    let meta = if q.submitter.trim().is_empty() {
                        meta
                    } else {
                        format!("{meta} · Submitted by {}", q.submitter.trim())
                    };
                    let clip_url = q.clip_url;
                    let src_url = q.source_url;
                    div()
                        .id(("qt-row", i))
                        .p(px(16.0))
                        .rounded(px(12.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(div().text_size(px(15.0)).line_height(px(22.0)).text_color(c.text_primary).child(format!("“{}”", q.text)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(12.0)).text_color(c.text_muted).child(meta))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(12.0))
                                        .when_some(clip_url, |el, u| {
                                            el.child(
                                                div()
                                                    .id(("qt-clip", i))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .text_size(px(12.0))
                                                    .text_color(c.primary)
                                                    .cursor_pointer()
                                                    .child("Watch clip")
                                                    .child(icon("open-in-new", 14.0, c.primary))
                                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                        if let Err(e) = webbrowser::open(&u) {
                                                            this.show_toast(format!("Couldn't open the link: {e}"));
                                                            cx.notify();
                                                        }
                                                    })),
                                            )
                                        })
                                        .when_some(src_url, |el, u| {
                                            el.child(
                                                div()
                                                    .id(("qt-src", i))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .text_size(px(12.0))
                                                    .text_color(c.text_secondary)
                                                    .cursor_pointer()
                                                    .hover(move |s| s.text_color(c.text_primary))
                                                    .child("Source")
                                                    .child(icon("open-in-new", 14.0, c.text_secondary))
                                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                        if let Err(e) = webbrowser::open(&u) {
                                                            this.show_toast(format!("Couldn't open the link: {e}"));
                                                            cx.notify();
                                                        }
                                                    })),
                                            )
                                        }),
                                ),
                        )
                }))
                .when(quotes_view.can_load_more, |el| {
                    el.child(
                        div()
                            .py(px(8.0))
                            .flex()
                            .justify_center()
                            .child(
                                div()
                                    .id("qt-load-more")
                                    .px(px(18.0))
                                    .py(px(7.0))
                                    .rounded(px(18.0))
                                    .bg(c.bg_elevated)
                                    .text_size(px(13.0))
                                    .text_color(c.text_primary)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(c.bg_hover))
                                    .child(if app.quotes.loading { "Loading…".to_owned() } else if let Some(e) = quotes_view.more_failed.as_ref() { format!("Couldn't load more: {e} · Retry") } else { "Load more".to_owned() })
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                        this.load_quotes_page(false);
                                        cx.notify();
                                    })),
                            ),
                    )
                })
                .into_any_element()
        })
}

fn render_videos(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let count = app.videos.items.len();
    let videos_view = app.videos.view("videos");
    let v_focused = app.p2.active_input == ActiveInput::VideosSearch;
    let v_query = app.videos_query.clone();

    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(22.0))
                .pb(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(div().text_size(px(28.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Videos"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("vid-search-in")
                                .h(px(38.0))
                                .w(px(360.0))
                                .px(px(12.0))
                                .rounded(px(10.0))
                                .bg(c.bg_secondary)
                                .border_1()
                                .border_color(if v_focused { c.primary } else { c.border_subtle })
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.active_input = ActiveInput::VideosSearch;
                                    cx.notify();
                                }))
                                .child(icon("search", 16.0, if v_focused { c.primary } else { c.text_muted }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(13.0))
                                        .text_color(if v_query.is_empty() { c.text_muted } else { c.text_primary })
                                        .child(if v_query.is_empty() && !v_focused {
                                            "Search videos…".to_owned()
                                        } else if v_focused {
                                            format!("{v_query}|")
                                        } else {
                                            v_query.clone()
                                        }),
                                )
                                .when(!v_query.is_empty(), |el| {
                                    el.child(icon_button(
                                        "vid-search-clr",
                                        "close",
                                        15.0,
                                        false,
                                        true,
                                        c,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.videos_query.clear();
                                            this.load_videos_page(true);
                                            cx.notify();
                                        }),
                                    ))
                                }),
                        )
                        .child(
                            div()
                                .id("vid-search-go")
                                .h(px(38.0))
                                .px(px(14.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .border_1()
                                .border_color(c.border_subtle)
                                .flex()
                                .items_center()
                                .text_size(px(13.0))
                                .text_color(c.text_primary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.bg_hover))
                                .child("Search")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.load_videos_page(true);
                                    cx.notify();
                                })),
                        ),
                ),
        )
        .child(if videos_view.ui == ListUi::Loading {
            div().flex_1().flex().items_center().justify_center().text_color(c.text_muted).child("Loading videos…").into_any_element()
        } else if count == 0 {
            let retry: Option<Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>> = (videos_view.ui == ListUi::Failed).then(|| {
                Box::new(cx.listener(|this, _, _, cx| {
                    this.load_videos_page(true);
                    cx.notify();
                })) as Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>
            });
            status_message("videos-retry", videos_view.message.clone(), c, retry)
        } else {
            uniform_list(
                "videos-list",
                count,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    let mut rows = Vec::with_capacity(range.len());
                    let today = nk_core::api::media::today();
                    for i in range {
                        let v = this.videos.items[i].clone();
                        let v_px = this.cover_px(128);
                        let thumb = v.thumbnail_url.as_deref().and_then(|u| this.covers.get_or_request(u, v_px, false));
                        let url = v.url.clone();
                        // Some videos carry impossible future dates; Slint hides those, and shows
                        // the length next to the date.
                        let date_str = [
                            nk_core::api::media::not_after(v.date.as_deref(), &today),
                            Some(nk_core::api::media::duration_label(v.duration_s)),
                        ]
                        .into_iter()
                        .flatten()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                        rows.push(
                            div()
                                .w_full()
                                .px(px(24.0))
                                .pb(px(10.0))
                                .child(
                                    div()
                                        .id(("vid-row", i))
                                        .w_full()
                                        .p(px(12.0))
                                        .rounded(px(12.0))
                                        .bg(with_alpha(c.bg_secondary, 0.7))
                                        .flex()
                                        .items_center()
                                        .gap(px(14.0))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(c.bg_hover))
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                            if let Err(e) = webbrowser::open(&url) {
                                                this.show_toast(format!("Couldn't open the video: {e}"));
                                                cx.notify();
                                            }
                                        }))
                                        .child(cover_rect(thumb, 128.0, 72.0, 10.0, c))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .child(
                                                    div()
                                                        .text_size(px(15.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(c.text_primary)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(v.name),
                                                )
                                                .when(v.watchalong, |el| {
                                                    el.child(
                                                        div()
                                                            .flex()
                                                            .child(
                                                                div()
                                                                    .px(px(6.0))
                                                                    .py(px(1.0))
                                                                    .rounded(px(4.0))
                                                                    .bg(with_alpha(c.accent, 0.2))
                                                                    .text_size(px(10.0))
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(c.accent)
                                                                    .child("WATCHALONG"),
                                                            ),
                                                    )
                                                })
                                                .when(!v.description.is_empty(), |el| {
                                                    el.child(
                                                        div()
                                                            .text_size(px(13.0))
                                                            .text_color(c.text_secondary)
                                                            .overflow_hidden()
                                                            .whitespace_nowrap()
                                                            .text_ellipsis()
                                                            .child(v.description),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .text_color(c.text_muted)
                                                        .child(date_str),
                                                ),
                                        )
                                        .child(icon("open-in-new", 18.0, c.text_muted)),
                                ),
                        );
                    }
                    rows
                }),
            )
            .track_scroll(app.videos_scroll.clone())
            .flex_1()
            .w_full()
            .into_any_element()
        })
        .when(videos_view.can_load_more, |el| {
            el.child(
                div()
                    .py(px(10.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id("vid-load-more")
                            .px(px(18.0))
                            .py(px(7.0))
                            .rounded(px(18.0))
                            .bg(c.bg_elevated)
                            .text_size(px(13.0))
                            .text_color(c.text_primary)
                            .cursor_pointer()
                            .hover(move |s| s.bg(c.bg_hover))
                            .child(if app.videos.loading { "Loading…".to_owned() } else if let Some(e) = videos_view.more_failed.as_ref() { format!("Couldn't load more: {e} · Retry") } else { "Load more".to_owned() })
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.load_videos_page(false);
                                cx.notify();
                            })),
                    ),
            )
        })
}

fn render_stats(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let ranges = [
        ("st-today", "Today", StatsRange::Today),
        ("st-week", "7 days", StatsRange::Week),
        ("st-month", "30 days", StatsRange::Month),
        ("st-all", "All time", StatsRange::All),
    ];

    let render_bar_list = |rows: Vec<(String, u64)>, ranked: bool| -> AnyElement {
        let max_v = rows.iter().map(|(_, v)| *v).max().unwrap_or(1).max(1);
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .children(rows.into_iter().take(10).enumerate().map(move |(i, (name, val))| {
                let frac = (val as f32 / max_v as f32).clamp(0.03, 1.0);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .when(ranked, |el| {
                                        el.child(
                                            div()
                                                .w(px(22.0))
                                                .flex_shrink_0()
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c.text_muted)
                                                .child(format!("{}.", i + 1)),
                                        )
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(13.0))
                                            .text_color(c.text_primary)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(name),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(12.0))
                                    .text_color(c.text_muted)
                                    .child(format!("{} plays", format_count(val))),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(6.0))
                            .rounded(px(3.0))
                            .bg(c.bg_elevated)
                            .overflow_hidden()
                            .child(div().h_full().w(relative(frac)).bg(c.bar_fill())),
                    )
            }))
            .into_any_element()
    };

    div()
        .id("stats-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(px(24.0))
        .pb(px(84.0))
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().text_size(px(28.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Stats"))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(c.text_muted)
                                .child("What everyone is listening to on NeuroKaraoke"),
                        ),
                )
                .child(div().flex().gap(px(6.0)).children(ranges.into_iter().map(|(id, lbl, r)| {
                    let active = app.stats_range == r;
                    div()
                        .id(id)
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(16.0))
                        .bg(if active { c.primary_soft } else { c.bg_elevated })
                        .border_1()
                        .border_color(if active { c.border_accent } else { c.border_subtle })
                        .text_size(px(13.0))
                        .text_color(if active { c.primary } else { c.text_secondary })
                        .cursor_pointer()
                        .child(lbl)
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                            this.stats_range = r;
                            this.load_stats();
                            cx.notify();
                        }))
                }))),
        )
        .child(if let Some(d) = app.stats_data.clone() {
            let is_all = app.stats_range == StatsRange::All;
            let plays_trend = d.plays_trend.filter(|_| !is_all);
            let listeners_trend = d.listeners_trend.filter(|_| !is_all);
            let trend_meta = |t: Option<f64>| -> (String, Hsla) {
                let lbl = nk_core::api::media::trend_label(t);
                let col = match t {
                    Some(v) if v >= 0.05 => rgb(0x4ADE80).into(),
                    Some(v) if v <= -0.05 => rgb(0xF87171).into(),
                    _ => c.text_muted,
                };
                (lbl, col)
            };
            let (pt_lbl, pt_col) = trend_meta(plays_trend);
            let (lt_lbl, lt_col) = trend_meta(listeners_trend);
            let tiles: Vec<(&str, String, String, Hsla)> = vec![
                ("Plays", format_count(d.plays), pt_lbl, pt_col),
                ("Listeners", format_count(d.listeners), lt_lbl, lt_col),
                (
                    "Avg. session",
                    if d.avg_session.is_empty() { "–".into() } else { d.avg_session.clone() },
                    String::new(),
                    c.text_muted,
                ),
                (
                    "Top genre",
                    if d.top_genre.is_empty() { "–".into() } else { d.top_genre.clone() },
                    String::new(),
                    c.text_muted,
                ),
                ("Songs played", format_count(d.unique_songs), String::new(), c.text_muted),
            ];

            let over_title = match app.stats_range {
                StatsRange::Today => "Plays by hour",
                StatsRange::Week | StatsRange::Month => "Plays by day",
                StatsRange::All => "Plays over time",
            };
            let over_max = d.over_time.iter().map(|(_, v)| *v).max().unwrap_or(1).max(1);
            let over_len = d.over_time.len();
            let label_step = if over_len > 8 { over_len.div_ceil(8) } else { 1 };
            let max_song = d.top_songs.iter().map(|s| s.plays).max().unwrap_or(1).max(1);
            let top_songs_catalog: Vec<nk_core::models::Song> = d
                .top_songs
                .iter()
                .take(10)
                .filter_map(|ts| app.catalog.song_by_server_id(&ts.server_id).cloned())
                .collect();

            div()
                .flex()
                .flex_col()
                .gap(px(16.0))
                // 5 KPI tiles
                .child(div().flex().gap(px(12.0)).children(tiles.into_iter().map(|(k, v, note, ncol)| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .rounded(px(14.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(div().text_size(px(12.0)).text_color(c.text_muted).child(k))
                        .child(
                            div()
                                .text_size(px(21.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(v),
                        )
                        .when(!note.is_empty(), |el| {
                            el.child(div().text_size(px(11.5)).text_color(ncol).child(note))
                        })
                })))
                // Plays over time vertical bar chart
                .when(!d.over_time.is_empty(), |el| {
                    el.child(
                        div()
                            .rounded(px(14.0))
                            .bg(with_alpha(c.bg_secondary, 0.7))
                            .p(px(18.0))
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c.text_primary)
                                    .child(over_title),
                            )
                            .child(
                                div()
                                    .h(px(150.0))
                                    .w_full()
                                    .flex()
                                    .items_end()
                                    .gap(px(6.0))
                                    .children(d.over_time.iter().enumerate().map(|(i, (lbl, val))| {
                                        let frac = (*val as f32 / over_max as f32).clamp(0.015, 1.0);
                                        let bar_h = (150.0 * frac).max(3.0);
                                        let grp: SharedString = format!("st-bar-{i}").into();
                                        let tip = format!("{lbl}: {}", format_count(*val));
                                        div()
                                            .id(("st-ot-bar", i))
                                            .group(grp.clone())
                                            .relative()
                                            .flex_1()
                                            .min_w_0()
                                            .h_full()
                                            .flex()
                                            .items_end()
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(px(bar_h))
                                                    .rounded_t(px(6.0))
                                                    .bg(linear_gradient(
                                                        180.0,
                                                        linear_color_stop(c.primary, 0.0),
                                                        linear_color_stop(with_alpha(c.primary, 0.35), 1.0),
                                                    ))
                                                    .group_hover(grp.clone(), move |s| s.bg(c.accent)),
                                            )
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(px(2.0))
                                                    .left_0()
                                                    .px(px(6.0))
                                                    .py(px(2.0))
                                                    .rounded(px(6.0))
                                                    .bg(c.bg_hover)
                                                    .text_size(px(10.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(c.text_primary)
                                                    .whitespace_nowrap()
                                                    .opacity(0.0)
                                                    .group_hover(grp, |s| s.opacity(1.0))
                                                    .child(tip),
                                            )
                                    })),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(16.0))
                                    .flex()
                                    .gap(px(4.0))
                                    .children(d.over_time.iter().enumerate().map(|(i, (lbl, _))| {
                                        let show = i % label_step == 0 || i + 1 == over_len;
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(11.0))
                                            .text_color(c.text_muted)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(if show { lbl.clone() } else { String::new() })
                                    })),
                            ),
                    )
                })
                // Most listened songs & Most listened artists
                .child(
                    div()
                        .flex()
                        .gap(px(16.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .rounded(px(14.0))
                                .bg(with_alpha(c.bg_secondary, 0.7))
                                .p(px(18.0))
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Most listened songs"))
                                .children(d.top_songs.into_iter().take(10).enumerate().map(|(i, ts)| {
                                    let sid = ts.server_id.clone();
                                    let playable = app.catalog.song_by_server_id(&sid).is_some();
                                    let frac = (ts.plays as f32 / max_song as f32).clamp(0.03, 1.0);
                                    let queue_all = top_songs_catalog.clone();
                                    div()
                                        .id(("st-song", i))
                                        .px(px(8.0))
                                        .py(px(5.0))
                                        .rounded(px(8.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .when(playable, |el| el.cursor_pointer().hover(move |s| s.bg(c.surface_subtle)))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_size(px(13.0))
                                                        .text_color(if playable { c.text_primary } else { c.text_secondary })
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(format!("{}. {}", i + 1, ts.title)),
                                                )
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_size(px(12.0))
                                                        .text_color(c.text_muted)
                                                        .child(format!("{} plays", format_count(ts.plays))),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .h(px(6.0))
                                                .rounded(px(3.0))
                                                .bg(c.bg_elevated)
                                                .overflow_hidden()
                                                .child(div().h_full().w(relative(frac)).bg(c.bar_fill())),
                                        )
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                            if let Some(pos) = queue_all.iter().position(|s| s.server_id.as_deref() == Some(sid.as_str())) {
                                                this.play_list(queue_all.clone(), pos);
                                                cx.notify();
                                            }
                                        }))
                                })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .rounded(px(14.0))
                                .bg(with_alpha(c.bg_secondary, 0.7))
                                .p(px(18.0))
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Most listened artists"))
                                .child(render_bar_list(d.top_artists, true)),
                        ),
                )
                // Songs by cover artist & Plays by genre
                .child(
                    div()
                        .flex()
                        .gap(px(16.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .rounded(px(14.0))
                                .bg(with_alpha(c.bg_secondary, 0.7))
                                .p(px(18.0))
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Songs by cover artist"))
                                .child(render_bar_list(d.cover_artists, false)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .rounded(px(14.0))
                                .bg(with_alpha(c.bg_secondary, 0.7))
                                .p(px(18.0))
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Plays by genre"))
                                .child(render_bar_list(d.genres, false)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(c.text_muted)
                        .child("Click a song to play it. Stats come from NeuroKaraoke and refresh every 10 minutes."),
                )
                .into_any_element()
        } else {
            match app.stats_error.clone() {
                Some(e) if !app.stats_loading => status_message(
                    "stats-retry",
                    format!("Couldn't load stats: {e}"),
                    c,
                    Some(Box::new(cx.listener(|this, _, _, cx| {
                        this.load_stats();
                        cx.notify();
                    }))),
                ),
                _ => div()
                    .text_color(c.text_muted)
                    .child(if app.stats_loading { "Loading stats…" } else { "Nothing yet." })
                    .into_any_element(),
            }
        })
}

// =============================================================================
// SETTINGS (1:1 port of screens/settings.slint)
// =============================================================================

fn render_settings(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let cache_files: Vec<_> = [
        paths::catalog_cache_file(),
        paths::credits_cache_file(),
        paths::chat_emotes_cache_file(),
    ]
    .into_iter()
    .flatten()
    .collect();
    let cache_size = cache::size_label(cache::total_size(&cache_files));
    let sound_sum = app.sound_summary();
    let sleep_left = app.sleep_left_label();
    let sleep_mins = if sleep_left.is_empty() { 0 } else { app.sleep_minutes };
    let sleep_detail = if sleep_left.is_empty() {
        "Pauses playback after a while.".to_owned()
    } else {
        format!("Pauses playback in {sleep_left}.")
    };
    let sleep_presets: &[(&str, &str, u32)] = &[
        ("st-slp-5", "5 min", 5),
        ("st-slp-10", "10 min", 10),
        ("st-slp-15", "15 min", 15),
        ("st-slp-30", "30 min", 30),
        ("st-slp-45", "45 min", 45),
        ("st-slp-60", "1 h", 60),
        ("st-slp-120", "2 h", 120),
        ("st-slp-0", "Off", 0),
    ];
    let sleep_custom_active =
        sleep_mins > 0 && !matches!(sleep_mins, 5 | 10 | 15 | 30 | 45 | 60 | 120);
    let tray_available = app.tray.is_some();
    let version = env!("CARGO_PKG_VERSION");

    let section = |title: &'static str, content: AnyElement| {
        div()
            .rounded(px(14.0))
            .bg(with_alpha(c.bg_secondary, 0.7))
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(title))
            .child(content)
    };

    let setting_row = |label: String, detail: String, right: AnyElement| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().text_size(px(14.0)).text_color(c.text_primary).child(label))
                    .when(!detail.is_empty(), |el| {
                        el.child(div().text_size(px(12.5)).text_color(c.text_muted).child(detail))
                    }),
            )
            .child(right)
    };

    div()
        .id("settings-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(div().text_size(px(28.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Settings"))
        // Appearance
        .child(section(
            "Appearance",
            setting_row(
                "Theme".to_owned(),
                "Auto follows whoever sings the current song.".to_owned(),
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.0))
                    .child(theme_chip(
                        "st-th-auto",
                        "Auto",
                        linear_gradient(
                            135.0,
                            linear_color_stop(rgb(theme::NEURO.primary), 0.0),
                            linear_color_stop(rgb(theme::EVIL.primary), 1.0),
                        ),
                        app.theme_mode == ThemeMode::Auto,
                        c,
                        cx.listener(|this, _, _, cx| {
                            this.theme_mode = ThemeMode::Auto;
                            this.save_settings();
                            cx.notify();
                        }),
                    ))
                    .child(theme_chip(
                        "st-th-neuro",
                        "Neuro",
                        rgb(theme::NEURO.primary).into(),
                        app.theme_mode == ThemeMode::Neuro,
                        c,
                        cx.listener(|this, _, _, cx| {
                            this.theme_mode = ThemeMode::Neuro;
                            this.save_settings();
                            cx.notify();
                        }),
                    ))
                    .child(theme_chip(
                        "st-th-evil",
                        "Evil",
                        rgb(theme::EVIL.primary).into(),
                        app.theme_mode == ThemeMode::Evil,
                        c,
                        cx.listener(|this, _, _, cx| {
                            this.theme_mode = ThemeMode::Evil;
                            this.save_settings();
                            cx.notify();
                        }),
                    ))
                    .child(theme_chip(
                        "st-th-twins",
                        "Twins",
                        rgb(theme::TWINS.primary).into(),
                        app.theme_mode == ThemeMode::Twins,
                        c,
                        cx.listener(|this, _, _, cx| {
                            this.theme_mode = ThemeMode::Twins;
                            this.save_settings();
                            cx.notify();
                        }),
                    ))
                    .into_any_element(),
            )
            .into_any_element(),
        ))
        // Playback (Sound & Sleep timer)
        .child(section(
            "Playback",
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(setting_row(
                    "Crossfade and equalizer".to_owned(),
                    sound_sum,
                    div()
                        .id("st-open-sound")
                        .px(px(16.0))
                        .py(px(7.0))
                        .rounded(px(18.0))
                        .bg(c.primary)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c.bg_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.primary_light))
                        .child("Sound…")
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.sound_open = true;
                            cx.notify();
                        }))
                        .into_any_element(),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(div().text_size(px(14.0)).text_color(c.text_primary).child("Sleep timer"))
                                .child(div().text_size(px(12.5)).text_color(c.text_muted).child(sleep_detail)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(8.0))
                                .children(sleep_presets.iter().map(|&(id, label, mins)| {
                                    let active = sleep_mins == mins;
                                    div()
                                        .id(id)
                                        .h(px(32.0))
                                        .px(px(13.0))
                                        .rounded(px(16.0))
                                        .bg(if active { c.primary } else { c.bg_elevated })
                                        .border_1()
                                        .border_color(if active { c.primary } else { c.border_subtle })
                                        .flex()
                                        .items_center()
                                        .text_size(px(13.0))
                                        .font_weight(if active { FontWeight::BOLD } else { FontWeight::MEDIUM })
                                        .text_color(if active { c.bg_primary } else { c.text_secondary })
                                        .cursor_pointer()
                                        .hover(move |s| {
                                            if active {
                                                s
                                            } else {
                                                s.bg(c.bg_hover).text_color(c.text_primary)
                                            }
                                        })
                                        .child(label)
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                            this.set_sleep_minutes(mins as u64);
                                            cx.notify();
                                        }))
                                }))
                                .child(
                                    div()
                                        .id("st-slp-custom")
                                        .h(px(32.0))
                                        .px(px(13.0))
                                        .rounded(px(16.0))
                                        .bg(if sleep_custom_active { c.primary } else { c.bg_elevated })
                                        .border_1()
                                        .border_color(if sleep_custom_active { c.primary } else { c.border_subtle })
                                        .flex()
                                        .items_center()
                                        .text_size(px(13.0))
                                        .font_weight(if sleep_custom_active {
                                            FontWeight::BOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(if sleep_custom_active { c.bg_primary } else { c.text_secondary })
                                        .cursor_pointer()
                                        .hover(move |s| {
                                            if sleep_custom_active {
                                                s
                                            } else {
                                                s.bg(c.bg_hover).text_color(c.text_primary)
                                            }
                                        })
                                        .child("Custom…")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.sleep_custom_input.clear();
                                            this.sleep_custom_error.clear();
                                            this.sleep_open = true;
                                            this.p2.active_input = ActiveInput::SleepCustom;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .into_any_element(),
        ))
        // Window (Close to tray & Always on top)
        .child(section(
            "Window",
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(setting_row(
                    "Close to tray".to_owned(),
                    if tray_available {
                        "Closing the window keeps music playing from the notification area.".to_owned()
                    } else {
                        "The notification area isn't available, so closing quits.".to_owned()
                    },
                    toggle_switch(
                        "st-close-tray",
                        app.settings.close_to_tray,
                        c,
                        cx.listener(|this, _, _, cx| {
                            this.set_close_to_tray(!this.settings.close_to_tray);
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                ))
                .child(setting_row(
                    "Always on top".to_owned(),
                    "Keeps the window above other windows.".to_owned(),
                    toggle_switch(
                        "st-always-top",
                        app.settings.always_on_top,
                        c,
                        cx.listener(|this, _, _, cx| {
                            this.set_always_on_top(!this.settings.always_on_top);
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                ))
                .into_any_element(),
        ))
        // Discord
        .child(section(
            "Discord",
            setting_row(
                "Show what I'm listening to".to_owned(),
                "Your Discord status shows the song while the Discord app is running.".to_owned(),
                toggle_switch(
                    "st-discord-rpc",
                    app.settings.discord_presence,
                    c,
                    cx.listener(|this, _, _, cx| {
                        this.set_discord_presence(!this.settings.discord_presence);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            )
            .into_any_element(),
        ))
        // Storage
        .child(section(
            "Storage",
            setting_row(
                "Saved song lists".to_owned(),
                format!("{cache_size}. Cleared lists are downloaded again on the next start."),
                div()
                    .id("st-clear-cache")
                    .px(px(16.0))
                    .py(px(7.0))
                    .rounded(px(18.0))
                    .bg(c.primary)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c.bg_primary)
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.primary_light))
                    .child("Clear")
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        let _ = cache::remove_all(&cache_files);
                        this.show_toast("Cleared saved song lists");
                        cx.notify();
                    }))
                    .into_any_element(),
            )
            .into_any_element(),
        ))
        // Updates
        .child(section(
            "Updates",
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(setting_row(
                    "Check for updates automatically".to_owned(),
                    "Shortly after starting and once a day. Nothing is installed without asking.".to_owned(),
                    toggle_switch(
                        "st-auto-upd",
                        app.settings.auto_update_check,
                        c,
                        cx.listener(|this, _, _, cx| {
                            this.set_auto_update_check(!this.settings.auto_update_check);
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                ))
                .child(setting_row(
                    format!("Version {version}"),
                    app.p2.update.status.clone(),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .when_some(app.p2.update.release.clone(), |el, rel| {
                            let self_upd = app.p2.update.self_update();
                            let busy = app.p2.update.busy;
                            let lbl = if busy {
                                format!("Downloading… {}%", app.p2.update.percent)
                            } else if self_upd {
                                format!("Update to v{}", rel.version)
                            } else {
                                format!("Download v{}", rel.version)
                            };
                            el.child(
                                div()
                                    .id("st-open-rel")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(18.0))
                                    .bg(c.bg_elevated)
                                    .border_1()
                                    .border_color(c.primary)
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c.primary)
                                    .when(!busy, |b| b.cursor_pointer().hover(move |s| s.bg(c.bg_hover)))
                                    .child(lbl)
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                        this.update_accept();
                                        cx.notify();
                                    })),
                            )
                        })
                        .child(
                            div()
                                .id("st-check-upd")
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(18.0))
                                .bg(c.primary)
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.bg_primary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.primary_light))
                                .child(if app.p2.update.checking { "Checking…" } else { "Check for updates" })
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.check_for_updates();
                                    cx.notify();
                                })),
                        )
                        .into_any_element(),
                ))
                .into_any_element(),
        ))
        // Install on this PC (Windows per-user installer matching settings.slint)
        .when(app.p2.install_state != nk_logic::install::InstallState::Unsupported, |el| {
            let st = app.p2.install_state;
            let installing = app.p2.installing;
            let title = match st {
                nk_logic::install::InstallState::Installed => "Installed on this PC",
                nk_logic::install::InstallState::OtherCopy => "Running a separate copy",
                _ => "Not installed",
            };
            let btn_lbl = if installing {
                "Installing…"
            } else if st == nk_logic::install::InstallState::OtherCopy {
                "Install this copy"
            } else {
                "Install"
            };
            let can_act = nk_logic::install::can_install(st) && !installing;
            el.child(section(
                "Install",
                setting_row(
                    title.to_owned(),
                    app.p2.install_message.clone(),
                    if st == nk_logic::install::InstallState::Installed {
                        div()
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(14.0))
                            .bg(c.primary_soft)
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.primary)
                            .child("Installed")
                            .into_any_element()
                    } else {
                        div()
                            .id("st-install-now")
                            .px(px(16.0))
                            .py(px(7.0))
                            .rounded(px(18.0))
                            .bg(if can_act { c.primary } else { c.bg_elevated })
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if can_act { c.bg_primary } else { c.text_muted })
                            .when(can_act, |b| b.cursor_pointer().hover(move |s| s.bg(c.primary_light)))
                            .child(btn_lbl)
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.install_now();
                                cx.notify();
                            }))
                            .into_any_element()
                    },
                )
                .into_any_element(),
            ))
        })
        // About
        .child(section(
            "About",
            setting_row(
                format!("Neuro Karaoke Player {version}"),
                "Free software under the GNU GPL v3. Songs, lyrics and art come from neurokaraoke.com.".to_owned(),
                div()
                    .id("st-open-site")
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(10.0))
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c.primary)
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.primary_soft))
                    .child("neurokaraoke.com")
                    .on_mouse_down(MouseButton::Left, |_, _, _| {
                        let _ = webbrowser::open("https://neurokaraoke.com");
                    })
                    .into_any_element(),
            )
            .into_any_element(),
        ))
}
