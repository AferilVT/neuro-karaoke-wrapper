use crate::app::{NeuroApp, Screen};
use crate::covers::CoverLoader;
use crate::phase2_state::{ActiveInput, LibraryTab, ListenTab, QuizTab};
use crate::song_features::PlaylistRowCtx;
use crate::theme::{transparent, with_alpha, Colors};
use crate::widgets::{cover_box, icon, icon_button, song_row, toggle_switch};
use gpui::prelude::FluentBuilder;
use gpui::*;
use nk_core::api::bandle::{self, Board, Status};
use nk_core::chat::{self, ChatMessage, EmoteSet, Lang, Run};
use nk_core::listen::Target;
use std::ops::Range;

// =============================================================================
// LIBRARY & SIGN-IN (1:1 port of screens/library.slint)
// =============================================================================

pub fn render_library(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    if !app.p2.signed_in() {
        return render_sign_in(app, c, cx).into_any_element();
    }

    if let Some(pl_id) = app.p2.open_lib_playlist.clone() {
        return render_lib_playlist_detail(app, pl_id, c, cx).into_any_element();
    }

    let tab = app.p2.lib_tab;
    let fav_count = app.p2.lib.favorites.len();
    let pl_count = app.p2.lib_playlists.len();
    let current_key = app.now_song().map(|s| s.key().to_owned());

    let tab_btn = |id: &'static str, label: String, t: LibraryTab| {
        let active = tab == t;
        div()
            .id(id)
            .px(px(16.0))
            .py(px(7.0))
            .rounded(px(18.0))
            .bg(if active { c.primary_soft } else { c.bg_elevated })
            .border_1()
            .border_color(if active { c.border_accent } else { c.border_subtle })
            .text_size(px(13.0))
            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
            .text_color(if active { c.primary } else { c.text_secondary })
            .cursor_pointer()
            .hover(move |s| s.bg(c.bg_hover))
            .child(label)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.p2.lib_tab = t;
                cx.notify();
            }))
    };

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
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(28.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .child("Library"),
                        )
                        .child(tab_btn("lib-tab-fav", format!("Favourites ({fav_count})"), LibraryTab::Favorites))
                        .child(tab_btn("lib-tab-pl", format!("Playlists ({pl_count})"), LibraryTab::Playlists)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .when(tab == LibraryTab::Playlists, |el| {
                            el.child(
                                div()
                                    .id("lib-new-pl-btn")
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .rounded(px(18.0))
                                    .bg(c.play_btn_bg())
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .cursor_pointer()
                                    .child(icon("add", 17.0, c.bg_primary))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c.bg_primary)
                                            .child("New playlist"),
                                    )
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.p2.new_playlist_open = !this.p2.new_playlist_open;
                                        if this.p2.new_playlist_open {
                                            this.p2.active_input = ActiveInput::NewPlaylistName;
                                        }
                                        cx.notify();
                                    })),
                            )
                        })
                        .child(
                            div()
                                .id("lib-refresh")
                                .px(px(12.0))
                                .py(px(7.0))
                                .rounded(px(16.0))
                                .bg(c.bg_elevated)
                                .text_size(px(13.0))
                                .text_color(c.text_secondary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.bg_hover).text_color(c.text_primary))
                                .child("Refresh")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.refresh_library();
                                    cx.notify();
                                })),
                        ),
                ),
        )
        // Inline create playlist bar
        .when(app.p2.new_playlist_open && tab == LibraryTab::Playlists, |el| {
            let active = app.p2.active_input == ActiveInput::NewPlaylistName;
            let name_txt = app.p2.new_playlist_name.clone();
            el.child(
                div()
                    .mx(px(24.0))
                    .mb(px(12.0))
                    .p(px(12.0))
                    .rounded(px(12.0))
                    .bg(c.bg_secondary)
                    .border_1()
                    .border_color(c.border_default)
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .id("lib-new-pl-input")
                            .flex_1()
                            .min_w_0()
                            .h(px(38.0))
                            .px(px(12.0))
                            .rounded(px(10.0))
                            .bg(c.bg_elevated)
                            .border_1()
                            .border_color(if active { c.primary } else { c.border_subtle })
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(14.0))
                            .text_color(if name_txt.is_empty() { c.text_muted } else { c.text_primary })
                            .cursor_text()
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.p2.active_input = ActiveInput::NewPlaylistName;
                                cx.notify();
                            }))
                            .child(if name_txt.is_empty() {
                                "Playlist name…".to_owned()
                            } else if active {
                                format!("{name_txt}|")
                            } else {
                                name_txt
                            }),
                    )
                    .child(
                        div()
                            .id("lib-new-pl-save")
                            .px(px(16.0))
                            .py(px(8.0))
                            .rounded(px(10.0))
                            .bg(c.primary)
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c.bg_primary)
                            .cursor_pointer()
                            .child("Create")
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.create_lib_playlist();
                                cx.notify();
                            })),
                    ),
            )
        })
        // Body
        .child(if tab == LibraryTab::Favorites {
            if fav_count == 0 {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(c.text_muted)
                    .child(match (&app.p2.lib_fav_error, app.p2.lib_loading) {
                        (_, true) => "Loading favourites…".to_owned(),
                        (Some(e), false) => format!("Couldn't load favourites: {e}"),
                        (None, false) => "Nothing here yet — favourite a song on the web or in the app and it shows up here.".to_owned(),
                    })
                    .into_any_element()
            } else {
                uniform_list(
                    "lib-favs-list",
                    fav_count,
                    cx.processor(move |this, range: Range<usize>, _window, cx| {
                        let mut rows = Vec::with_capacity(range.len());
                        for i in range {
                            let song = this.p2.lib.favorites[i].clone();
                            let is_cur = current_key.as_deref() == Some(song.key());
                            let t_px = this.cover_px(48);
                            let thumb = song.cover_url.as_deref().and_then(|u| this.covers.get_or_request(u, t_px, false));
                            let s_next = song.clone();
                            let s_add = song.clone();
                            let s_menu = song.clone();
                            rows.push(song_row(
                                ("lib-f", i),
                                i + 1,
                                &song,
                                thumb,
                                is_cur,
                                c,
                                cx.listener(move |this, _, _, cx| {
                                    this.play_list(this.p2.lib.favorites.clone(), i);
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
                .flex_1()
                .w_full()
                .into_any_element()
            }
        } else if pl_count == 0 {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c.text_muted)
                .child(match (&app.p2.lib_pl_error, app.p2.lib_loading) {
                    (_, true) => "Loading playlists…".to_owned(),
                    (Some(e), false) => format!("Couldn't load playlists: {e}"),
                    (None, false) => "You haven't made any playlists yet.".to_owned(),
                })
                .into_any_element()
        } else {
            let card_px = app.cover_px(180);
            let pls: Vec<_> = app
                .p2
                .lib_playlists
                .iter()
                .map(|p| {
                    let cov = p.display_cover().and_then(|u| app.covers.get_or_request(u, card_px, false));
                    (p.clone(), cov)
                })
                .collect();
            div()
                .id("lib-pl-scroll")
                .flex_1()
                .overflow_y_scroll()
                .px(px(24.0))
                .pb(px(20.0))
                .flex()
                .flex_wrap()
                .gap(px(14.0))
                .children(pls.into_iter().enumerate().map(|(i, (pl, cov))| {
                    let id_str = pl.id.clone();
                    div()
                        .id(("lib-pl-card", i))
                        .w(px(196.0))
                        .p(px(10.0))
                        .rounded(px(12.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.bg_hover))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                            this.open_lib_playlist(id_str.clone());
                            cx.notify();
                        }))
                        .child(cover_box(cov, 176.0, 10.0, c))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c.text_primary)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(pl.title),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(c.text_muted)
                                .child(format!("{} songs · {}", pl.song_count, if pl.is_public { "Public" } else { "Private" })),
                        )
                }))
                .into_any_element()
        })
        .into_any_element()
}

fn render_lib_playlist_detail(
    app: &mut NeuroApp,
    pl_id: String,
    c: Colors,
    cx: &mut Context<NeuroApp>,
) -> impl IntoElement {
    let pl_opt = app.p2.open_lib_playlist_data.clone();
    let current_key = app.now_song().map(|s| s.key().to_owned());
    let search_q = app.p2.lib_pl_search.clone();
    let search_focused = app.p2.active_input == ActiveInput::LibPlaylistSearch;
    let edit_modal = if app.p2.edit_pl_open {
        Some(render_edit_playlist_modal(app, c, cx).into_any_element())
    } else {
        None
    };
    let delete_modal = app
        .p2
        .delete_pl_confirm
        .clone()
        .map(|(id, title)| render_delete_playlist_confirm(id, title, c, cx).into_any_element());
    let pl_title_for_del = pl_opt.as_ref().map(|p| p.title.clone()).unwrap_or_else(|| "this playlist".into());

    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(24.0))
                .pt(px(18.0))
                .pb(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id("lib-pl-back")
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(10.0))
                        .bg(c.surface_subtle)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.bg_hover))
                        .child(icon("back", 16.0, c.text_secondary))
                        .child(div().text_size(px(13.0)).text_color(c.text_secondary).child("Library"))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.p2.open_lib_playlist = None;
                            this.p2.open_lib_playlist_data = None;
                            this.p2.lib_pl_search.clear();
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .when(pl_opt.is_some(), |el| {
                            el.child(
                                div()
                                    .id("lib-pl-edit")
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(10.0))
                                    .bg(c.bg_elevated)
                                    .border_1()
                                    .border_color(c.border_subtle)
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(c.bg_hover))
                                    .child(icon("edit", 15.0, c.text_secondary))
                                    .child(div().text_size(px(13.0)).text_color(c.text_primary).child("Edit"))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_edit_lib_playlist();
                                        cx.notify();
                                    })),
                            )
                        })
                        .child(
                            div()
                                .id("lib-pl-delete")
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(10.0))
                                .bg(with_alpha(rgb(0xEF4444), 0.16))
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(with_alpha(rgb(0xEF4444), 0.28)))
                                .child(icon("delete", 16.0, rgb(0xEF4444).into()))
                                .child(div().text_size(px(13.0)).text_color(rgb(0xEF4444)).child("Delete playlist"))
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                    this.p2.delete_pl_confirm = Some((pl_id.clone(), pl_title_for_del.clone()));
                                    cx.notify();
                                })),
                        ),
                ),
        )
        .child(if let Some(pl) = pl_opt {
            let total_count = pl.songs.len();
            let q_low = search_q.trim().to_lowercase();
            let filtered_indices: Vec<usize> = pl
                .songs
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
            let shown_count = filtered_indices.len();
            let songs_play = pl.songs.clone();
            let songs_last = pl.songs.clone();
            let songs_shuf = pl.songs.clone();
            let sub_meta = format!(
                "{} songs · {}",
                if q_low.is_empty() {
                    total_count.to_string()
                } else {
                    format!("{shown_count} of {total_count}")
                },
                if pl.is_public { "Public" } else { "Private" }
            );
            let idx_list = std::sync::Arc::new(filtered_indices);
            let empty_msg = (shown_count == 0).then(|| {
                if total_count == 0 {
                    "This playlist has no songs yet. Add some from any song's ⋯ menu.".to_owned()
                } else {
                    format!("No songs match “{}”.", app.p2.lib_pl_search.trim())
                }
            });

            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(24.0))
                        .pb(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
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
                                        .gap(px(4.0))
                                        .child(div().text_size(px(26.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(pl.title))
                                        .when(!pl.description.is_empty(), |el| {
                                            el.child(div().text_size(px(13.5)).text_color(c.text_secondary).child(pl.description))
                                        })
                                        .child(div().text_size(px(13.0)).text_color(c.text_muted).child(sub_meta)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .id("lib-pl-play")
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
                                                .child(div().text_size(px(14.0)).font_weight(FontWeight::BOLD).text_color(c.bg_primary).child("Play"))
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                    this.state.queue.set_shuffle(false);
                                                    this.play_list(songs_play.clone(), 0);
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            div()
                                                .id("lib-pl-play-last")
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
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                    this.play_list_from_last(songs_last.clone());
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            div()
                                                .id("lib-pl-shuffle")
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
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                    this.state.queue.set_shuffle(true);
                                                    this.play_list(songs_shuf.clone(), 0);
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                        // Search inside playlist bar
                        .child(
                            div()
                                .id("lib-pl-search")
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
                                    this.p2.active_input = ActiveInput::LibPlaylistSearch;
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
                                        "lib-pl-s-clr",
                                        "close",
                                        15.0,
                                        false,
                                        true,
                                        c,
                                        cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.p2.lib_pl_search.clear();
                                            cx.notify();
                                        }),
                                    ))
                                }),
                        ),
                )
                .when_some(empty_msg, |el, msg| {
                    el.child(div().py(px(24.0)).flex().justify_center().text_color(c.text_muted).child(msg))
                })
                .child(
                    uniform_list(
                        "lib-pl-songs",
                        shown_count,
                        cx.processor(move |this, range: Range<usize>, _window, cx| {
                            let Some(ref p) = this.p2.open_lib_playlist_data else { return Vec::new() };
                            let mut rows = Vec::with_capacity(range.len());
                            for row in range {
                                let Some(&orig_idx) = idx_list.get(row) else { continue };
                                let Some(song) = p.songs.get(orig_idx).cloned() else { continue };
                                let is_cur = current_key.as_deref() == Some(song.key());
                                let t_px = this.cover_px(48);
                                let thumb = song.cover_url.as_deref().and_then(|u| this.covers.get_or_request(u, t_px, false));
                                let s_next = song.clone();
                                let s_add = song.clone();
                                let s_menu = song.clone();
                                let row_ctx = PlaylistRowCtx {
                                    playlist_id: p.id.clone(),
                                    index: orig_idx,
                                    total: p.songs.len(),
                                };
                                rows.push(song_row(
                                    ("lpl-s", orig_idx),
                                    orig_idx + 1,
                                    &song,
                                    thumb,
                                    is_cur,
                                    c,
                                    cx.listener(move |this, _, _, cx| {
                                        if let Some(ref p) = this.p2.open_lib_playlist_data {
                                            this.play_list(p.songs.clone(), orig_idx);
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
                                        this.open_song_menu(s_menu.clone(), ev.position, Some(row_ctx.clone()));
                                        cx.notify();
                                    }),
                                ));
                            }
                            rows
                        }),
                    )
                    .flex_1()
                    .w_full(),
                )
                .into_any_element()
        } else {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(c.text_muted)
                .child(match &app.p2.lib_detail_error {
                    Some(e) => format!("Couldn't load this playlist: {e}"),
                    None => "Loading playlist…".to_owned(),
                })
                .into_any_element()
        })
        .when_some(edit_modal, |el, m| el.child(m))
        .when_some(delete_modal, |el, m| el.child(m))
}

fn render_edit_playlist_modal(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let name_f = app.p2.active_input == ActiveInput::EditPlaylistName;
    let desc_f = app.p2.active_input == ActiveInput::EditPlaylistDesc;
    div()
        .id("edit-pl-bg")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.p2.edit_pl_open = false;
            cx.notify();
        }))
        .child(
            div()
                .id("edit-pl-card")
                .w(px(440.0))
                .rounded(px(16.0))
                .bg(c.bg_secondary)
                .border_1()
                .border_color(c.border_default)
                .p(px(22.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Edit playlist"))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(div().text_size(px(12.0)).text_color(c.text_secondary).child("Name"))
                        .child(
                            div()
                                .id("epl-name")
                                .h(px(40.0))
                                .px(px(12.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .border_1()
                                .border_color(if name_f { c.primary } else { c.border_subtle })
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(14.0))
                                .text_color(if app.p2.edit_pl_name.is_empty() { c.text_muted } else { c.text_primary })
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.active_input = ActiveInput::EditPlaylistName;
                                    cx.notify();
                                }))
                                .child(if app.p2.edit_pl_name.is_empty() && !name_f {
                                    "Playlist name…".to_owned()
                                } else if name_f {
                                    format!("{}|", app.p2.edit_pl_name)
                                } else {
                                    app.p2.edit_pl_name.clone()
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(div().text_size(px(12.0)).text_color(c.text_secondary).child("Description"))
                        .child(
                            div()
                                .id("epl-desc")
                                .h(px(40.0))
                                .px(px(12.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .border_1()
                                .border_color(if desc_f { c.primary } else { c.border_subtle })
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(14.0))
                                .text_color(if app.p2.edit_pl_desc.is_empty() { c.text_muted } else { c.text_primary })
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.active_input = ActiveInput::EditPlaylistDesc;
                                    cx.notify();
                                }))
                                .child(if app.p2.edit_pl_desc.is_empty() && !desc_f {
                                    "Optional description…".to_owned()
                                } else if desc_f {
                                    format!("{}|", app.p2.edit_pl_desc)
                                } else {
                                    app.p2.edit_pl_desc.clone()
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(13.5)).text_color(c.text_primary).child("Public playlist (visible in Explore)"))
                        .child(toggle_switch(
                            "epl-pub",
                            app.p2.edit_pl_public,
                            c,
                            cx.listener(|this, _, _, cx| {
                                this.p2.edit_pl_public = !this.p2.edit_pl_public;
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("epl-cancel")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .text_size(px(13.0))
                                .text_color(c.text_secondary)
                                .cursor_pointer()
                                .child("Cancel")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.p2.edit_pl_open = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("epl-save")
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(10.0))
                                .bg(c.primary)
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.bg_primary)
                                .cursor_pointer()
                                .child("Save")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.save_edit_lib_playlist();
                                    cx.notify();
                                })),
                        ),
                ),
        )
}

fn render_delete_playlist_confirm(
    id: String,
    title: String,
    c: Colors,
    cx: &mut Context<NeuroApp>,
) -> impl IntoElement {
    div()
        .id("del-pl-bg")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.p2.delete_pl_confirm = None;
            cx.notify();
        }))
        .child(
            div()
                .id("del-pl-card")
                .w(px(380.0))
                .rounded(px(16.0))
                .bg(c.bg_secondary)
                .border_1()
                .border_color(c.border_default)
                .p(px(22.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Delete playlist?"))
                .child(div().text_size(px(13.0)).text_color(c.text_secondary).child(format!("Are you sure you want to delete \"{title}\"? This cannot be undone.")))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("dpl-cancel")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .text_size(px(13.0))
                                .text_color(c.text_secondary)
                                .cursor_pointer()
                                .child("Cancel")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.p2.delete_pl_confirm = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("dpl-confirm")
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(10.0))
                                .bg(rgb(0xEF4444))
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .cursor_pointer()
                                .child("Delete")
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                    this.p2.delete_pl_confirm = None;
                                    this.delete_lib_playlist(id.clone());
                                    this.show_toast("Playlist deleted");
                                    cx.notify();
                                })),
                        ),
                ),
        )
}

fn render_sign_in(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let logo = app.logos.for_palette(app.theme_mode, app.current_singer());
    let waiting = app.p2.discord_waiting();
    let show_code = app.p2.show_code;
    let show_pass = app.p2.show_pass;
    let code_focused = app.p2.active_input == ActiveInput::PairingCode;
    let user_focused = app.p2.active_input == ActiveInput::LoginUser;
    let pass_focused = app.p2.active_input == ActiveInput::LoginPass;
    let pass_display = if show_pass {
        app.p2.login_pass.clone()
    } else {
        "•".repeat(app.p2.login_pass.chars().count())
    };

    div()
        .id("signin-scroll")
        .size_full()
        .overflow_y_scroll()
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .child(
            div()
                .w(px(440.0))
                .rounded(px(20.0))
                .bg(with_alpha(c.bg_secondary, 0.85))
                .border_1()
                .border_color(c.border_default)
                .p(px(30.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                // Logo + Heading (exact library.slint)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(10.0))
                        .child(img(logo).w(px(52.0)).h(px(52.0)).object_fit(ObjectFit::Contain))
                        .child(
                            div()
                                .text_size(px(24.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .text_center()
                                .child("Sign in to your account"),
                        ),
                )
                .child(if waiting {
                    // Waiting for Discord OAuth browser callback
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(16.0))
                        .py(px(8.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .text_color(c.text_secondary)
                                .text_center()
                                .child("Finish signing in with Discord in your browser."),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .id("auth-discord-again")
                                        .px(px(16.0))
                                        .py(px(8.0))
                                        .rounded(px(18.0))
                                        .bg(c.bg_elevated)
                                        .border_1()
                                        .border_color(c.border_subtle)
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c.text_secondary)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(c.bg_hover).text_color(c.text_primary))
                                        .child("Open the page again")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.open_discord_again();
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id("auth-discord-cancel")
                                        .px(px(16.0))
                                        .py(px(8.0))
                                        .rounded(px(18.0))
                                        .bg(c.bg_elevated)
                                        .border_1()
                                        .border_color(c.border_subtle)
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c.text_secondary)
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(c.bg_hover).text_color(c.text_primary))
                                        .child("Cancel")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.cancel_discord_sign_in();
                                            cx.notify();
                                        })),
                                ),
                        )
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        // Username input
                        .child(
                            div()
                                .id("auth-user-input")
                                .h(px(46.0))
                                .px(px(14.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .border_1()
                                .border_color(if user_focused { c.primary } else { c.border_subtle })
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.active_input = ActiveInput::LoginUser;
                                    cx.notify();
                                }))
                                .child(icon("person", 20.0, if user_focused { c.primary } else { c.text_muted }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(14.0))
                                        .text_color(if app.p2.login_user.is_empty() { c.text_muted } else { c.text_primary })
                                        .child(if app.p2.login_user.is_empty() {
                                            "Username".to_owned()
                                        } else if user_focused {
                                            format!("{}|", app.p2.login_user)
                                        } else {
                                            app.p2.login_user.clone()
                                        }),
                                ),
                        )
                        // Password input + reveal eye toggle
                        .child(
                            div()
                                .id("auth-pass-input")
                                .h(px(46.0))
                                .pl(px(14.0))
                                .pr(px(8.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .border_1()
                                .border_color(if pass_focused { c.primary } else { c.border_subtle })
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.active_input = ActiveInput::LoginPass;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(14.0))
                                        .text_color(if app.p2.login_pass.is_empty() { c.text_muted } else { c.text_primary })
                                        .child(if app.p2.login_pass.is_empty() {
                                            "Password".to_owned()
                                        } else if pass_focused {
                                            format!("{pass_display}|")
                                        } else {
                                            pass_display
                                        }),
                                )
                                .child(
                                    div()
                                        .id("auth-pass-eye")
                                        .w(px(34.0))
                                        .h(px(34.0))
                                        .rounded(px(17.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(c.bg_hover))
                                        .child(icon(
                                            if show_pass { "visibility-off" } else { "visibility" },
                                            19.0,
                                            c.text_muted,
                                        ))
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.p2.show_pass = !this.p2.show_pass;
                                            cx.notify();
                                        })),
                                ),
                        )
                        // Sign in primary button
                        .child(
                            div()
                                .id("auth-login-btn")
                                .h(px(44.0))
                                .rounded(px(10.0))
                                .bg(c.primary)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.bg_primary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.primary_light))
                                .child(if app.p2.auth_busy() { "Signing in…" } else { "Sign in" })
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.submit_password_login();
                                    cx.notify();
                                })),
                        )
                        // Create account link
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(5.0))
                                .text_size(px(13.0))
                                .child(div().text_color(c.text_secondary).child("No account yet?"))
                                .child(
                                    div()
                                        .id("auth-open-site")
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c.primary)
                                        .cursor_pointer()
                                        .hover(move |s| s.text_color(c.primary_light))
                                        .child("Create one on neurokaraoke.com")
                                        .on_mouse_down(MouseButton::Left, |_, _, _| {
                                            let _ = webbrowser::open("https://neurokaraoke.com");
                                        }),
                                ),
                        )
                        // "─── or ───" divider
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.0))
                                .child(div().flex_1().h(px(1.0)).bg(c.bg_elevated))
                                .child(div().text_size(px(13.0)).text_color(c.text_muted).child("or"))
                                .child(div().flex_1().h(px(1.0)).bg(c.bg_elevated)),
                        )
                        // Official Discord Blurple button (#5865F2 -> #4752C4 hover)
                        .child(
                            div()
                                .id("auth-discord-btn")
                                .h(px(44.0))
                                .rounded(px(10.0))
                                .bg(rgb(0x5865F2))
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap(px(10.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(0x4752C4)))
                                .child(icon("discord", 20.0, rgb(0xFFFFFF).into()))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xFFFFFF))
                                        .child("Continue with Discord"),
                                )
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.start_discord_sign_in();
                                    cx.notify();
                                })),
                        )
                        // Expandable Pairing Code section (exact library.slint)
                        .child(if !show_code {
                            div()
                                .flex()
                                .justify_center()
                                .pt(px(2.0))
                                .child(
                                    div()
                                        .id("auth-show-code")
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c.primary)
                                        .cursor_pointer()
                                        .hover(move |s| s.text_color(c.primary_light))
                                        .child("Have a pairing code?")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.p2.show_code = true;
                                            this.p2.active_input = ActiveInput::PairingCode;
                                            cx.notify();
                                        })),
                                )
                                .into_any_element()
                        } else {
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .pt(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(c.text_secondary)
                                        .child("On a device where you're signed in to neurokaraoke.com, create a pairing code and enter it here. Codes last five minutes and work once."),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .id("auth-code-input")
                                                .flex_1()
                                                .min_w_0()
                                                .h(px(44.0))
                                                .px(px(14.0))
                                                .rounded(px(10.0))
                                                .bg(c.bg_elevated)
                                                .border_1()
                                                .border_color(if code_focused { c.primary } else { c.border_subtle })
                                                .flex()
                                                .items_center()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_size(px(16.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if app.p2.pairing_input.is_empty() {
                                                    c.text_muted
                                                } else {
                                                    c.text_primary
                                                })
                                                .cursor_text()
                                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.p2.active_input = ActiveInput::PairingCode;
                                                    cx.notify();
                                                }))
                                                .child(if app.p2.pairing_input.is_empty() {
                                                    "Pairing code".to_owned()
                                                } else if code_focused {
                                                    format!("{}|", app.p2.pairing_input.to_uppercase())
                                                } else {
                                                    app.p2.pairing_input.to_uppercase()
                                                }),
                                        )
                                        .child(
                                            div()
                                                .id("auth-redeem-btn")
                                                .h(px(38.0))
                                                .px(px(16.0))
                                                .rounded(px(18.0))
                                                .bg(c.bg_elevated)
                                                .border_1()
                                                .border_color(c.border_subtle)
                                                .flex()
                                                .items_center()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c.text_secondary)
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(c.bg_hover).text_color(c.text_primary))
                                                .child("Use code")
                                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                    this.submit_pairing_code();
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .into_any_element()
                        })
                        .into_any_element()
                })
                .when_some(app.p2.auth_message(), |el, err| {
                    el.child(div().text_size(px(13.0)).text_color(rgb(0xEF4444)).text_center().child(err))
                }),
        )
}

// =============================================================================
// PROFILE & BADGES (1:1 port of screens/profile.slint)
// =============================================================================

pub fn render_profile(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    if !app.p2.signed_in() {
        return render_sign_in(app, c, cx).into_any_element();
    }
    let prof = app.p2.profile.clone();
    let claims = app.p2.claims().cloned();
    let avatar_url = prof
        .as_ref()
        .and_then(|p| p.avatar_url.clone())
        .or_else(|| claims.as_ref().map(|cl| cl.avatar_url()));
    let av_px = app.cover_px(84);
    let avatar_img = avatar_url.as_deref().and_then(|u| app.covers.get_or_request(u, av_px, false));
    let display_name = prof
        .as_ref()
        .map(|p| p.display_name.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| claims.as_ref().map(|cl| cl.username.clone()))
        .unwrap_or_else(|| "User".into());

    let coin_neuro = app.logos.coin_neuro.clone();
    let coin_evil = app.logos.coin_evil.clone();
    let coin_twins = app.logos.coin_twins.clone();

    let badge_px = app.cover_px(56);
    let sel_badge_px = app.cover_px(84);
    let badges: Vec<_> = app
        .p2
        .badges
        .iter()
        .map(|b| {
            let ic = b
                .icon_url
                .as_deref()
                .and_then(|u| app.covers.get_or_request_badge(u, badge_px, !b.unlocked));
            (b.clone(), ic)
        })
        .collect();
    let sel_badge_hires = app.p2.selected_badge.and_then(|idx| {
        let b = app.p2.badges.get(idx)?;
        let ic = b
            .icon_url
            .as_deref()
            .and_then(|u| app.covers.get_or_request_badge(u, sel_badge_px, !b.unlocked));
        Some((b.clone(), ic))
    });

    div()
        .id("profile-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(20.0))
        // Hero card
        .child(
            div()
                .rounded(px(16.0))
                .bg(with_alpha(c.bg_secondary, 0.78))
                .p(px(22.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(20.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(18.0))
                        .child(
                            div()
                                .p(px(3.0))
                                .rounded(px(46.0))
                                .bg(c.bar_fill())
                                .child(cover_box(avatar_img, 84.0, 42.0, c)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(div().text_size(px(26.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(display_name))
                                .when_some(prof.as_ref(), |el, p| {
                                    el.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .px(px(10.0))
                                                    .py(px(3.0))
                                                    .rounded(px(12.0))
                                                    .bg(c.primary_soft)
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c.primary)
                                                    .child(if p.level_title.trim().is_empty() {
                                                        format!("Lv. {}", p.level)
                                                    } else {
                                                        format!("Lv. {} · {}", p.level, p.level_title)
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .text_color(c.text_secondary)
                                                    .child(format!("{} XP · {}/{} badges", p.total_xp, p.unlocked_badges, p.total_badges)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w(px(280.0))
                                            .h(px(8.0))
                                            .rounded(px(4.0))
                                            .bg(c.bg_elevated)
                                            .overflow_hidden()
                                            .child(div().h_full().w(relative(p.level_progress)).bg(c.bar_fill())),
                                    )
                                }),
                        ),
                )
                .child(
                    div()
                        .id("prof-signout")
                        .px(px(14.0))
                        .py(px(8.0))
                        .rounded(px(10.0))
                        .bg(c.bg_elevated)
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.bg_hover))
                        .child(icon("logout", 17.0, c.text_secondary))
                        .child(div().text_size(px(13.0)).text_color(c.text_primary).child("Sign out"))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                            this.sign_out();
                            this.navigate(Screen::Home, window);
                            cx.notify();
                        })),
                ),
        )
        // Coins row
        .when_some(prof.as_ref(), |el, p| {
            let coins = [
                ("Neuro Coins", p.neuro_coin, coin_neuro),
                ("Evil Coins", p.evil_coin, coin_evil),
                ("Twins Coins", p.twins_coin, coin_twins),
            ];
            el.child(div().flex().gap(px(14.0)).children(coins.into_iter().map(|(lbl, val, im)| {
                div()
                    .flex_1()
                    .rounded(px(14.0))
                    .bg(with_alpha(c.bg_secondary, 0.7))
                    .p(px(16.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(img(im).w(px(36.0)).h(px(36.0)).object_fit(ObjectFit::Contain))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_size(px(12.0)).text_color(c.text_muted).child(lbl))
                            .child(div().text_size(px(20.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(val.to_string())),
                    )
            })))
        })
        // Storage & Limits (4-card progress row matching profile.slint)
        .when_some(app.p2.upload_limits.clone(), |el, lim| {
            let ratio = |cur: u64, max: u64| -> f32 {
                if max == 0 { 0.0 } else { (cur as f32 / max as f32).clamp(0.0, 1.0) }
            };
            let fmt_mb = |bytes: u64| -> String {
                let mb = bytes as f64 / (1024.0 * 1024.0);
                if mb >= 1024.0 {
                    format!("{:.1} GB", mb / 1024.0)
                } else if mb >= 10.0 {
                    format!("{mb:.0} MB")
                } else {
                    format!("{mb:.1} MB")
                }
            };
            let cards: Vec<(&str, String, String, f32, Hsla)> = vec![
                (
                    "Songs Uploaded",
                    lim.current_song_count.to_string(),
                    if lim.max_songs > 0 { format!(" / {}", lim.max_songs) } else { String::new() },
                    ratio(lim.current_song_count as u64, lim.max_songs as u64),
                    c.primary,
                ),
                (
                    "Storage Used",
                    fmt_mb(lim.used_storage_bytes),
                    if lim.max_storage_bytes > 0 { format!(" / {}", fmt_mb(lim.max_storage_bytes)) } else { String::new() },
                    ratio(lim.used_storage_bytes, lim.max_storage_bytes),
                    c.accent,
                ),
                (
                    "Playlists",
                    lim.current_playlist_count.to_string(),
                    if lim.playlist_limit > 0 { format!(" / {}", lim.playlist_limit) } else { String::new() },
                    ratio(lim.current_playlist_count as u64, lim.playlist_limit as u64),
                    rgb(0xA78BFA).into(),
                ),
                (
                    "Songs per Playlist",
                    lim.song_per_playlist_limit.to_string(),
                    String::new(),
                    1.0,
                    rgb(0xF59E0B).into(),
                ),
            ];
            el.child(
                div()
                    .rounded(px(14.0))
                    .bg(c.bg_secondary)
                    .border_1()
                    .border_color(c.bg_elevated)
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c.text_muted)
                            .child("STORAGE & LIMITS"),
                    )
                    .child(div().flex().gap(px(10.0)).children(cards.into_iter().map(
                        |(lbl, val, max_v, prog, bar_col)| {
                            div()
                                .flex_1()
                                .min_w_0()
                                .rounded(px(10.0))
                                .bg(c.bg_primary)
                                .border_1()
                                .border_color(c.border_subtle)
                                .p(px(12.0))
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(div().text_size(px(11.5)).text_color(c.text_muted).child(lbl))
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .child(
                                            div()
                                                .text_size(px(16.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c.text_primary)
                                                .child(val),
                                        )
                                        .when(!max_v.is_empty(), |e| {
                                            e.child(div().text_size(px(12.0)).text_color(c.text_muted).child(max_v))
                                        }),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(5.0))
                                        .rounded(px(3.0))
                                        .bg(c.bg_elevated)
                                        .overflow_hidden()
                                        .child(div().h_full().w(relative(prog)).bg(bar_col)),
                                )
                        },
                    ))),
            )
        })
        // Badges section (rarity filter chips + badge detail card + grid)
        .child({
            let total_badges = badges.len();
            let unlocked_badges = badges.iter().filter(|(b, _)| b.unlocked).count();
            let rarity_filter = app.p2.badge_rarity_filter;
            let rarity_chips = [
                ("pf-r-all", "All", 0i32),
                ("pf-r-com", "Common", 1),
                ("pf-r-rar", "Rare", 2),
                ("pf-r-epi", "Epic", 3),
                ("pf-r-leg", "Legendary", 4),
            ];
            let filtered_badges: Vec<(usize, nk_core::api::profile::Badge, Option<std::sync::Arc<RenderImage>>)> = badges
                .iter()
                .enumerate()
                .filter(|(_, (b, _))| match rarity_filter {
                    1 => b.rarity == 0,
                    2 => b.rarity == 1,
                    3 => b.rarity == 2,
                    4 => b.rarity == 3,
                    _ => true,
                })
                .map(|(i, (b, ic))| (i, b.clone(), ic.clone()))
                .collect();
            let sel_badge = sel_badge_hires;

            let rarity_meta = |r: u8| -> (Rgba, &'static str, &'static str) {
                match r {
                    3 => (rgb(0xF59E0B), "Legendary", "★★★★"),
                    2 => (rgb(0xA855F7), "Epic", "★★★"),
                    1 => (rgb(0x38BDF8), "Rare", "★★"),
                    _ => (rgb(0x6B7A98), "Common", "★"),
                }
            };

            let render_badge_icon = |ic: Option<std::sync::Arc<RenderImage>>,
                                     side: f32,
                                     radius: f32,
                                     lock_sz: f32,
                                     unlocked: bool,
                                     rarity_col: Rgba| {
                let glow_blur = if side > 56.0 { 14.0 } else { 9.0 };
                div()
                    .relative()
                    .w(px(side))
                    .h(px(side))
                    .flex_shrink_0()
                    .rounded(px(radius))
                    .bg(if unlocked { c.bg_elevated } else { c.bg_primary })
                    .border_2()
                    .border_color(if unlocked { rarity_col.into() } else { c.bg_hover })
                    .shadow(vec![BoxShadow {
                        color: with_alpha(rarity_col, 0.42),
                        offset: point(px(0.0), px(0.0)),
                        blur_radius: px(glow_blur),
                        spread_radius: px(0.0),
                    }])
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if let Some(ri) = ic {
                        img(ri)
                            .w(px(side))
                            .h(px(side))
                            .rounded(px(radius))
                            .object_fit(ObjectFit::Cover)
                            .into_any_element()
                    } else {
                        icon("star", side * 0.55, rarity_col.into()).into_any_element()
                    })
                    .when(!unlocked, |el| {
                        el.child(div().absolute().inset_0().bg(rgba(0x00000060)))
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon("lock", lock_sz, with_alpha(c.text_primary, 0.92))),
                            )
                    })
            };

            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(20.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .child(if total_badges > 0 {
                                    format!("Badges ({unlocked_badges} / {total_badges})")
                                } else {
                                    "Badges".to_owned()
                                }),
                        )
                        .child(div().flex().flex_wrap().gap(px(6.0)).children(rarity_chips.into_iter().map(
                            |(id, lbl, f)| {
                                let active = rarity_filter == f;
                                div()
                                    .id(id)
                                    .px(px(12.0))
                                    .py(px(5.0))
                                    .rounded(px(14.0))
                                    .bg(if active { c.primary_soft } else { c.bg_elevated })
                                    .border_1()
                                    .border_color(if active { c.border_accent } else { c.border_subtle })
                                    .text_size(px(12.5))
                                    .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                                    .text_color(if active { c.primary } else { c.text_secondary })
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(c.bg_hover))
                                    .child(lbl)
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                        this.p2.badge_rarity_filter = f;
                                        cx.notify();
                                    }))
                            },
                        ))),
                )
                // Selected badge detail card
                .when_some(sel_badge, |el, (b, ic)| {
                    let (rarity_col, r_lbl, r_stars) = rarity_meta(b.rarity);
                    let frac = if b.condition_value > 0 {
                        (b.current_progress as f32 / b.condition_value as f32).clamp(0.0, 1.0)
                    } else if b.unlocked {
                        1.0
                    } else {
                        0.0
                    };
                    let req = if !b.requirement.trim().is_empty() {
                        b.requirement.trim().to_owned()
                    } else if !b.description.trim().is_empty() {
                        b.description.trim().to_owned()
                    } else {
                        "Keep listening to unlock this badge.".to_owned()
                    };
                    let prog_txt = if b.condition_value > 0 {
                        format!("{} / {}", b.current_progress.min(b.condition_value), b.condition_value)
                    } else if b.unlocked {
                        "Completed".to_owned()
                    } else {
                        "In progress".to_owned()
                    };
                    el.child(
                        div()
                            .rounded(px(14.0))
                            .bg(with_alpha(c.bg_secondary, 0.9))
                            .border_1()
                            .border_color(with_alpha(rarity_col, 0.65))
                            .p(px(18.0))
                            .flex()
                            .items_center()
                            .gap(px(16.0))
                            .child(render_badge_icon(ic, 72.0, 14.0, 32.0, b.unlocked, rarity_col))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(18.0))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c.text_primary)
                                                    .child(b.name),
                                            )
                                            .child(
                                                div()
                                                    .px(px(8.0))
                                                    .py(px(2.0))
                                                    .rounded(px(8.0))
                                                    .bg(with_alpha(rarity_col, 0.18))
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rarity_col)
                                                    .child(format!("{r_stars} {r_lbl}")),
                                            )
                                            .child(
                                                div()
                                                    .px(px(8.0))
                                                    .py(px(2.0))
                                                    .rounded(px(8.0))
                                                    .bg(if b.unlocked {
                                                        with_alpha(rgb(0x22C55E), 0.18)
                                                    } else {
                                                        c.bg_elevated
                                                    })
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(if b.unlocked { rgb(0x22C55E).into() } else { c.text_muted })
                                                    .child(if b.unlocked { "Unlocked" } else { "Locked" }),
                                            ),
                                    )
                                    .when(!b.description.is_empty(), |el| {
                                        el.child(div().text_size(px(13.0)).text_color(c.text_secondary).child(b.description))
                                    })
                                    .child(div().text_size(px(12.5)).text_color(c.text_muted).child(format!("Requirement: {req}")))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .h(px(6.0))
                                                    .rounded(px(3.0))
                                                    .bg(c.bg_elevated)
                                                    .overflow_hidden()
                                                    .child(div().h_full().w(relative(frac)).bg(rarity_col)),
                                            )
                                            .child(div().text_size(px(12.0)).text_color(c.text_secondary).child(prog_txt)),
                                    ),
                            )
                            .child(icon_button(
                                "pf-badge-close",
                                "close",
                                18.0,
                                false,
                                true,
                                c,
                                cx.listener(|this, _, _, cx| {
                                    this.p2.selected_badge = None;
                                    cx.notify();
                                }),
                            )),
                    )
                })
                .child(if filtered_badges.is_empty() {
                    div()
                        .text_size(px(14.0))
                        .text_color(c.text_muted)
                        .child(if app.p2.profile_loading {
                            "Loading profile…"
                        } else if total_badges == 0 {
                            "No badges yet."
                        } else {
                            "No badges in this rarity."
                        })
                        .into_any_element()
                } else {
                    let sel_idx = app.p2.selected_badge;
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(12.0))
                        .children(filtered_badges.into_iter().map(|(orig_idx, b, ic)| {
                            let (rarity_col, r_lbl, _) = rarity_meta(b.rarity);
                            let is_sel = sel_idx == Some(orig_idx);
                            let frac = if b.condition_value > 0 {
                                (b.current_progress as f32 / b.condition_value as f32).clamp(0.0, 1.0)
                            } else if b.unlocked {
                                1.0
                            } else {
                                0.0
                            };
                            div()
                                .id(("pf-badge", orig_idx))
                                .w(px(240.0))
                                .p(px(14.0))
                                .rounded(px(12.0))
                                .bg(with_alpha(c.bg_secondary, if b.unlocked || is_sel { 0.88 } else { 0.48 }))
                                .border_1()
                                .border_color(if is_sel {
                                    rarity_col.into()
                                } else if b.unlocked {
                                    with_alpha(rarity_col, 0.55)
                                } else {
                                    c.border_subtle
                                })
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.bg_hover))
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                    this.p2.selected_badge = if this.p2.selected_badge == Some(orig_idx) {
                                        None
                                    } else {
                                        Some(orig_idx)
                                    };
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(render_badge_icon(ic, 48.0, 10.0, 20.0, b.unlocked, rarity_col))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .child(
                                                    div()
                                                        .text_size(px(14.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(if b.unlocked { c.text_primary } else { c.text_muted })
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(b.name),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(rarity_col)
                                                        .child(format!(
                                                            "{r_lbl} · {}",
                                                            if b.unlocked { "Unlocked" } else { "Locked" }
                                                        )),
                                                ),
                                        ),
                                )
                                .child(div().text_size(px(12.0)).text_color(c.text_secondary).child(b.description))
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(5.0))
                                        .rounded(px(3.0))
                                        .bg(c.bg_elevated)
                                        .overflow_hidden()
                                        .child(div().h_full().w(relative(frac)).bg(rarity_col)),
                                )
                        }))
                        .into_any_element()
                })
        })
        .into_any_element()
}

// =============================================================================
// RADIO LIVE CHAT DRAWER (1:1 port of components/chat_panel.slint)
// =============================================================================

pub fn render_chat_panel(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let count = app.p2.chat_messages.len();
    let status = app.p2.chat_status.clone();
    let users = app.p2.chat_user_count;
    let draft = app.p2.chat_draft.clone();
    let focused = app.p2.active_input == ActiveInput::RadioChat;
    let signed_in = app.p2.signed_in();
    let utc_offset = app.p2.utc_offset_secs;
    let np_strip = app
        .p2
        .chat_now_playing
        .as_ref()
        .filter(|n| !n.title.is_empty())
        .map(|n| {
            let next_str = n.next_title.clone().unwrap_or_default();
            (n.title.clone(), n.artist.clone(), next_str, n.art.clone())
        })
        .or_else(|| {
            app.radio_state.as_ref().and_then(|r| {
                let cur = r.current.as_ref()?;
                let next_str = r.upcoming.first().map(|u| u.title.clone()).unwrap_or_default();
                Some((
                    cur.title.clone(),
                    cur.original_artists.join(", "),
                    next_str,
                    cur.cover_url.clone(),
                ))
            })
        });
    let np_art_px = app.cover_px(40);
    let np_strip_rendered = np_strip.map(|(title, artist, next_str, art_url)| {
        let art_img = art_url.as_deref().and_then(|u| app.covers.get_or_request(u, np_art_px, false));
        let sub = if next_str.is_empty() {
            artist
        } else if artist.is_empty() {
            format!("Next: {next_str}")
        } else {
            format!("{artist} · Next: {next_str}")
        };
        div()
            .h(px(58.0))
            .px(px(8.0))
            .rounded(px(10.0))
            .bg(c.primary_soft)
            .border_1()
            .border_color(with_alpha(c.primary, 0.28))
            .flex()
            .items_center()
            .gap(px(10.0))
            .flex_shrink_0()
            .child(cover_box(art_img, 40.0, 6.0, c))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.primary)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(c.text_secondary)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(sub),
                    ),
            )
    });
    let guest_draft_preview = if !signed_in && !draft.trim().is_empty() {
        let em_px = app.cover_px(24);
        let emotes = app.p2.emotes.clone();
        let runs = chat::split_emotes(&draft, &emotes);
        let mut chips: Vec<AnyElement> = Vec::new();
        for run in runs {
            if let Run::Emote(em) = run {
                if let Some(ri) = app.covers.get_or_request_emote(&em.url, em_px) {
                    chips.push(
                        img(ri)
                            .h(px(22.0))
                            .max_w(px(48.0))
                            .object_fit(ObjectFit::Contain)
                            .into_any_element(),
                    );
                } else {
                    chips.push(
                        div()
                            .text_size(px(11.0))
                            .text_color(c.primary)
                            .child(format!(":{}:", em.name))
                            .into_any_element(),
                    );
                }
            }
        }
        Some(chips)
    } else {
        None
    };

    div()
        .id("chat-panel")
        .w(px(360.0))
        .h_full()
        .bg(c.bg_secondary)
        .border_l_1()
        .border_color(c.border_default)
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            if this.p2.active_input != ActiveInput::None {
                this.p2.active_input = ActiveInput::None;
                cx.notify();
            }
        }))
        // Header
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(icon("chat", 19.0, c.primary))
                        .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Radio Chat"))
                        .when(users > 0, |el| {
                            el.child(
                                div()
                                    .px(px(7.0))
                                    .py(px(1.0))
                                    .rounded(px(10.0))
                                    .bg(c.bg_elevated)
                                    .text_size(px(11.0))
                                    .text_color(c.text_secondary)
                                    .child(format!("{users}")),
                            )
                        }),
                )
                .child(icon_button(
                    "chat-close",
                    "close",
                    19.0,
                    false,
                    true,
                    c,
                    cx.listener(|this, _, _, cx| {
                        this.p2.chat_open = false;
                        cx.notify();
                    }),
                )),
        )
        // Language room tabs + connection status
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().flex().gap(px(6.0)).children(Lang::ALL.into_iter().map(|lang| {
                    let active = app.p2.chat_lang == lang;
                    div()
                        .id(SharedString::from(format!("chat-lang-{}", lang.code())))
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(12.0))
                        .bg(if active { c.primary_soft } else { c.bg_elevated })
                        .border_1()
                        .border_color(if active { c.border_accent } else { c.border_subtle })
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if active { c.primary } else { c.text_secondary })
                        .cursor_pointer()
                        .child(lang.label())
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                            this.chat_set_lang(lang);
                            cx.notify();
                        }))
                })))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(if status == "Connected" { rgb(0x22C55E).into() } else { c.text_muted })
                        .child(status),
                ),
        )
        // Compact Radio Now Playing header strip (matching chat_panel.slint)
        .when_some(np_strip_rendered, |el, strip| el.child(strip))
        // Messages feed (variable-height scroll container + Jump to bottom pill)
        .child(if count == 0 {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .text_color(c.text_muted)
                .child("Waiting for messages…")
                .into_any_element()
        } else {
            let msgs = app.p2.chat_messages.clone();
            let emote_px = app.cover_px(28);
            let emotes = app.p2.emotes.clone();
            let max_y: f32 = app.chat_vscroll.max_offset().height.into();
            let cur_y: f32 = (-app.chat_vscroll.offset().y).into();
            let scrolled_up = max_y > 16.0 && cur_y < max_y - 36.0;
            let scroll_ref = app.chat_vscroll.clone();

            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(
                    div()
                        .id("radio-chat-scroll")
                        .track_scroll(&app.chat_vscroll)
                        .size_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(msgs.into_iter().enumerate().map(|(i, m)| {
                            let mid = m.id.clone();
                            let name = m.display_name.clone();
                            render_chat_row(
                                ("rc", i),
                                &m,
                                utc_offset,
                                &emotes,
                                &mut app.covers,
                                emote_px,
                                c,
                                Some(Box::new(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.chat_reply_to = Some((mid.clone(), name.clone()));
                                    this.p2.active_input = ActiveInput::RadioChat;
                                    cx.notify();
                                }))),
                            )
                        })),
                )
                .when(scrolled_up, |el| {
                    el.child(
                        div()
                            .id("chat-jump-bottom")
                            .absolute()
                            .bottom(px(8.0))
                            .right(px(12.0))
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded(px(16.0))
                            .bg(c.primary)
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(c.primary_light))
                            .child(icon("arrow-down", 15.0, c.bg_primary))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c.bg_primary)
                                    .child("Jump to bottom"),
                            )
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                scroll_ref.scroll_to_bottom();
                            }),
                    )
                })
                .into_any_element()
        })
        // Reply chip
        .when_some(app.p2.chat_reply_to.clone(), |el, (_, who)| {
            el.child(
                div()
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(8.0))
                    .bg(c.bg_elevated)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(12.0)).text_color(c.primary).child(format!("Replying to {who}")))
                    .child(
                        div()
                            .id("chat-cancel-reply")
                            .cursor_pointer()
                            .child(icon("close", 14.0, c.text_muted))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.p2.chat_reply_to = None;
                                cx.notify();
                            })),
                    ),
            )
        })
        .when_some(app.p2.chat_notice.clone(), |el, note| {
            el.child(div().text_size(px(12.0)).text_color(c.accent).child(note))
        })
        // Searchable Emote Picker popover
        .when(app.p2.chat_picker_open, |el| {
            el.child(render_emote_picker(app, false, c, cx))
        })
        // Draft input + Emote button + Send
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .id("chat-emote-btn")
                        .w(px(36.0))
                        .h(px(38.0))
                        .rounded(px(10.0))
                        .bg(if app.p2.chat_picker_open { c.primary_soft } else { c.bg_elevated })
                        .border_1()
                        .border_color(if app.p2.chat_picker_open { c.border_accent } else { c.border_subtle })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.bg_hover))
                        .child(icon(
                            "smile",
                            19.0,
                            if app.p2.chat_picker_open { c.primary } else { c.text_secondary },
                        ))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.p2.chat_picker_open = !this.p2.chat_picker_open;
                            if this.p2.chat_picker_open {
                                this.load_chat_emotes();
                                this.p2.active_input = ActiveInput::ChatEmoteSearch;
                            } else if this.p2.active_input == ActiveInput::ChatEmoteSearch {
                                this.p2.active_input = ActiveInput::RadioChat;
                            }
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id("chat-draft-input")
                        .flex_1()
                        .min_w_0()
                        .h(px(38.0))
                        .px(px(12.0))
                        .rounded(px(10.0))
                        .bg(c.bg_elevated)
                        .border_1()
                        .border_color(if focused { c.primary } else { c.border_subtle })
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(13.0))
                        .text_color(if draft.is_empty() { c.text_muted } else { c.text_primary })
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            if this.p2.signed_in() {
                                this.p2.active_input = ActiveInput::RadioChat;
                            } else {
                                this.p2.chat_picker_open = true;
                                this.load_chat_emotes();
                                this.p2.active_input = ActiveInput::ChatEmoteSearch;
                            }
                            cx.notify();
                        }))
                        .child(if let Some(chips) = guest_draft_preview {
                            if chips.is_empty() {
                                div().child(draft.clone()).into_any_element()
                            } else {
                                div().flex().items_center().gap(px(4.0)).children(chips).into_any_element()
                            }
                        } else if draft.is_empty() {
                            div()
                                .child(if signed_in {
                                    "Say something…".to_owned()
                                } else {
                                    "Guests can send emotes".to_owned()
                                })
                                .into_any_element()
                        } else if focused {
                            div().child(format!("{draft}|")).into_any_element()
                        } else {
                            div().child(draft.clone()).into_any_element()
                        }),
                )
                .when(!signed_in && !draft.trim().is_empty(), |el| {
                    el.child(
                        div()
                            .id("chat-guest-bs")
                            .w(px(34.0))
                            .h(px(38.0))
                            .rounded(px(10.0))
                            .bg(c.bg_elevated)
                            .border_1()
                            .border_color(c.border_subtle)
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(c.bg_hover))
                            .child(icon("backspace", 17.0, c.text_secondary))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.backspace_guest_emote(false);
                                cx.notify();
                            })),
                    )
                })
                .child(
                    div()
                        .id("chat-send-btn")
                        .w(px(38.0))
                        .h(px(38.0))
                        .rounded(px(10.0))
                        .bg(c.primary)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(icon("send", 18.0, c.bg_primary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.chat_send();
                            cx.notify();
                        })),
                ),
        )
}

fn render_emote_picker(
    app: &mut NeuroApp,
    is_room: bool,
    c: Colors,
    cx: &mut Context<NeuroApp>,
) -> impl IntoElement {
    let input_kind = if is_room { ActiveInput::RoomEmoteSearch } else { ActiveInput::ChatEmoteSearch };
    let query = if is_room {
        app.p2.room_picker_query.clone()
    } else {
        app.p2.chat_picker_query.clone()
    };
    let focused = app.p2.active_input == input_kind;
    let emotes: Vec<chat::Emote> = app.p2.emotes.search(&query, 72).into_iter().cloned().collect();
    let e_px = app.cover_px(32);
    let prefix = if is_room { "rm-em" } else { "rc-em" };

    div()
        .id(if is_room { "room-emote-picker" } else { "chat-emote-picker" })
        .w_full()
        .h(px(210.0))
        .rounded(px(12.0))
        .bg(c.bg_elevated)
        .border_1()
        .border_color(c.border_default)
        .p(px(8.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        // Search bar
        .child(
            div()
                .id(if is_room { "rm-em-search" } else { "rc-em-search" })
                .h(px(32.0))
                .px(px(10.0))
                .rounded(px(8.0))
                .bg(c.bg_primary)
                .border_1()
                .border_color(if focused { c.primary } else { c.border_subtle })
                .flex()
                .items_center()
                .gap(px(6.0))
                .cursor_text()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.p2.active_input = input_kind;
                    cx.notify();
                }))
                .child(icon("search", 15.0, if focused { c.primary } else { c.text_muted }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(12.5))
                        .text_color(if query.is_empty() { c.text_muted } else { c.text_primary })
                        .child(if query.is_empty() && !focused {
                            format!("Search {} emotes…", app.p2.emotes.all().len())
                        } else if focused {
                            format!("{query}|")
                        } else {
                            query
                        }),
                ),
        )
        // Emote grid
        .child(if emotes.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(c.text_muted)
                .child(if app.p2.emotes_loading {
                    "Loading emotes…"
                } else {
                    "No emotes match."
                })
                .into_any_element()
        } else {
            div()
                .id(if is_room { "rm-em-grid" } else { "rc-em-grid" })
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_wrap()
                .gap(px(4.0))
                .children(emotes.into_iter().enumerate().map(|(i, em)| {
                    let img_opt = app.covers.get_or_request(&em.url, e_px, false);
                    let name = em.name.clone();
                    let short = em.name.clone();
                    div()
                        .id((prefix, i))
                        .w(px(44.0))
                        .h(px(44.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.bg_hover))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.pick_chat_emote(&name, is_room);
                            cx.notify();
                        }))
                        .child(if let Some(ri) = img_opt {
                            img(ri)
                                .w(px(32.0))
                                .h(px(32.0))
                                .object_fit(ObjectFit::Contain)
                                .into_any_element()
                        } else {
                            div()
                                .text_size(px(10.0))
                                .text_color(c.text_muted)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(short)
                                .into_any_element()
                        })
                }))
                .into_any_element()
        })
}

fn chat_time_hhmm(timestamp: &str, offset_secs: i32) -> String {
    let b = timestamp.as_bytes();
    let digits = |r: std::ops::Range<usize>| -> Option<i64> {
        let s = timestamp.get(r)?;
        s.bytes().all(|c| c.is_ascii_digit()).then(|| s.parse().ok()).flatten()
    };
    if b.len() < 16 || b[10] != b'T' || b[13] != b':' {
        return String::new();
    }
    let (Some(h), Some(m)) = (digits(11..13), digits(14..16)) else {
        return String::new();
    };
    if h > 23 || m > 59 {
        return String::new();
    }
    let mins = (h * 60 + m + offset_secs as i64 / 60).rem_euclid(24 * 60);
    format!("{:02}:{:02}", mins / 60, mins % 60)
}

fn render_chat_row(
    id: (&'static str, usize),
    m: &ChatMessage,
    utc_offset: i32,
    emotes: &EmoteSet,
    covers: &mut CoverLoader,
    emote_px: u32,
    c: Colors,
    on_reply: Option<Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>>,
) -> AnyElement {
    let name_col = if m.is_admin {
        rgb(0xF59E0B).into()
    } else if m.is_bot {
        c.accent
    } else {
        c.primary
    };
    let hhmm = chat_time_hhmm(&m.timestamp, utc_offset);

    let body: AnyElement = if m.is_deleted {
        div()
            .text_size(px(12.5))
            .text_color(c.text_muted)
            .child("Message deleted")
            .into_any_element()
    } else {
        let runs = chat::split_emotes(&m.content, emotes);
        let has_special = runs.iter().any(|r| !matches!(r, Run::Text(_)));
        if !has_special {
            div()
                .text_size(px(13.0))
                .text_color(c.text_primary)
                .child(m.content.clone())
                .into_any_element()
        } else {
            let mut pieces: Vec<AnyElement> = Vec::new();
            for run in runs {
                match run {
                    Run::Text(t) => {
                        for word in t.split_whitespace() {
                            pieces.push(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(c.text_primary)
                                    .child(word.to_owned())
                                    .into_any_element(),
                            );
                        }
                    }
                    Run::Emote(em) => {
                        if let Some(ri) = covers.get_or_request_emote(&em.url, emote_px) {
                            pieces.push(
                                img(ri)
                                    .h(px(24.0))
                                    .max_w(px(64.0))
                                    .object_fit(ObjectFit::Contain)
                                    .into_any_element(),
                            );
                        } else {
                            pieces.push(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(c.primary)
                                    .child(format!(":{}:", em.name))
                                    .into_any_element(),
                            );
                        }
                    }
                    Run::Sticker => {
                        pieces.push(
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(6.0))
                                .bg(c.primary_softer)
                                .text_size(px(11.0))
                                .text_color(c.primary)
                                .child("[sticker]")
                                .into_any_element(),
                        );
                    }
                }
            }
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(4.0))
                .gap_y(px(2.0))
                .children(pieces)
                .into_any_element()
        }
    };

    let mut row = div()
        .id(id)
        .mb(px(6.0))
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(with_alpha(c.bg_elevated, 0.5))
        .flex()
        .flex_col()
        .gap(px(3.0))
        .when_some(m.reply_to.as_ref(), |el, r| {
            el.child(
                div()
                    .text_size(px(11.0))
                    .text_color(c.text_muted)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(format!("↩ {}: {}", r.display_name, r.content)),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(name_col)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(m.display_name.clone()),
                        )
                        .when(m.user_level > 0, |el| {
                            el.child(
                                div()
                                    .flex_shrink_0()
                                    .px(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(c.primary_softer)
                                    .text_size(px(10.0))
                                    .text_color(c.primary)
                                    .child(format!("Lv.{}", m.user_level)),
                            )
                        }),
                )
                .when(!hhmm.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(10.5))
                            .text_color(c.text_muted)
                            .child(hhmm),
                    )
                }),
        )
        .child(body);

    if let Some(cb) = on_reply {
        row = row
            .cursor_pointer()
            .hover(move |s| s.bg(c.bg_hover))
            .on_mouse_down(MouseButton::Left, move |ev, w, cx| cb(ev, w, cx));
    }
    row.into_any_element()
}

// =============================================================================
// LISTEN ALONG (Lobby + Active Synced Room)
// =============================================================================

pub fn render_listen_along(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    if app.p2.listen_viewing_room {
        if let Some(room) = app.p2.listen_room.clone() {
            return render_listen_room(app, room, c, cx).into_any_element();
        }
    }

    let connected_room = app.p2.listen_room.clone();
    let inv_focused = app.p2.active_input == ActiveInput::RoomInviteCode;
    let create_focused = app.p2.active_input == ActiveInput::CreateRoomName;
    let rooms = app.p2.listen_rooms.clone();

    div()
        .id("listen-lobby-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(px(24.0))
        .pb(px(84.0))
        .flex()
        .flex_col()
        .gap(px(20.0))
        // Connected-room rejoin banner (when browsing lobby while staying connected)
        .when_some(connected_room, |el, cr| {
            let listeners = cr.listener_count.max(app.p2.listen_listeners.len() as u32);
            el.child(
                div()
                    .rounded(px(14.0))
                    .bg(c.primary_soft)
                    .border_1()
                    .border_color(c.border_accent)
                    .px(px(16.0))
                    .py(px(12.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(icon("listen", 20.0, c.primary))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c.text_primary)
                                            .child(format!("Connected to {}", cr.name)),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(c.text_secondary)
                                            .child(format!("{listeners} listening · {}", app.p2.listen_status)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("la-show-room")
                                    .px(px(14.0))
                                    .py(px(6.0))
                                    .rounded(px(16.0))
                                    .bg(c.primary)
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c.bg_primary)
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(c.primary_light))
                                    .child("Show room")
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                        this.p2.listen_viewing_room = true;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id("la-banner-leave")
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(16.0))
                                    .bg(with_alpha(rgb(0xEF4444), 0.16))
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xEF4444))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(with_alpha(rgb(0xEF4444), 0.28)))
                                    .child("Leave")
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                        this.leave_listen_room();
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
        })
        // Header
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().text_size(px(28.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Listen Along"))
                        .child(div().text_size(px(13.0)).text_color(c.text_muted).child("Join a live listening room or host your own.")),
                )
                .child(
                    div()
                        .id("la-refresh")
                        .px(px(14.0))
                        .py(px(7.0))
                        .rounded(px(16.0))
                        .bg(c.bg_elevated)
                        .text_size(px(13.0))
                        .text_color(c.text_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.bg_hover))
                        .child(if app.p2.listen_loading { "Refreshing…" } else { "Refresh rooms" })
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.fetch_listen_rooms();
                            cx.notify();
                        })),
                ),
        )
        .when_some(app.p2.listen_error.clone(), |el, err| {
            el.child(
                div()
                    .px(px(14.0))
                    .py(px(10.0))
                    .rounded(px(10.0))
                    .bg(with_alpha(rgb(0xEF4444), 0.14))
                    .text_size(px(13.0))
                    .text_color(rgb(0xEF4444))
                    .child(err),
            )
        })
        // Join by code + Host room row
        .child(
            div()
                .flex()
                .gap(px(16.0))
                .child(
                    div()
                        .flex_1()
                        .rounded(px(14.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .p(px(18.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Join by invite code"))
                        .child(
                            div()
                                .flex()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("la-code-in")
                                        .flex_1()
                                        .min_w_0()
                                        .h(px(38.0))
                                        .px(px(12.0))
                                        .rounded(px(10.0))
                                        .bg(c.bg_elevated)
                                        .border_1()
                                        .border_color(if inv_focused { c.primary } else { c.border_subtle })
                                        .flex()
                                        .items_center()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(14.0))
                                        .text_color(if app.p2.listen_invite_input.is_empty() { c.text_muted } else { c.text_primary })
                                        .cursor_text()
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.p2.active_input = ActiveInput::RoomInviteCode;
                                            cx.notify();
                                        }))
                                        .child(if app.p2.listen_invite_input.is_empty() {
                                            "Invite code…".to_owned()
                                        } else if inv_focused {
                                            format!("{}|", app.p2.listen_invite_input)
                                        } else {
                                            app.p2.listen_invite_input.clone()
                                        }),
                                )
                                .child(
                                    div()
                                        .id("la-join-code-btn")
                                        .px(px(16.0))
                                        .h(px(38.0))
                                        .rounded(px(10.0))
                                        .bg(c.play_btn_bg())
                                        .flex()
                                        .items_center()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.bg_primary)
                                        .cursor_pointer()
                                        .child("Join")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            let code = this.p2.listen_invite_input.trim().to_owned();
                                            if !code.is_empty() {
                                                this.p2.listen_invite_input.clear();
                                                this.join_listen_target(Target::Code(code));
                                                cx.notify();
                                            }
                                        })),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .rounded(px(14.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .p(px(18.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Host a room"))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(div().text_size(px(12.0)).text_color(c.text_secondary).child("Public"))
                                        .child(toggle_switch(
                                            "la-pub-toggle",
                                            app.p2.listen_create_public,
                                            c,
                                            cx.listener(|this, _, _, cx| {
                                                this.p2.listen_create_public = !this.p2.listen_create_public;
                                                cx.notify();
                                            }),
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("la-create-in")
                                        .flex_1()
                                        .min_w_0()
                                        .h(px(38.0))
                                        .px(px(12.0))
                                        .rounded(px(10.0))
                                        .bg(c.bg_elevated)
                                        .border_1()
                                        .border_color(if create_focused { c.primary } else { c.border_subtle })
                                        .flex()
                                        .items_center()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(14.0))
                                        .text_color(if app.p2.listen_create_name.is_empty() { c.text_muted } else { c.text_primary })
                                        .cursor_text()
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.p2.active_input = ActiveInput::CreateRoomName;
                                            cx.notify();
                                        }))
                                        .child(if app.p2.listen_create_name.is_empty() {
                                            "Room name…".to_owned()
                                        } else if create_focused {
                                            format!("{}|", app.p2.listen_create_name)
                                        } else {
                                            app.p2.listen_create_name.clone()
                                        }),
                                )
                                .child(
                                    div()
                                        .id("la-create-btn")
                                        .px(px(16.0))
                                        .h(px(38.0))
                                        .rounded(px(10.0))
                                        .bg(c.primary_soft)
                                        .border_1()
                                        .border_color(c.border_accent)
                                        .flex()
                                        .items_center()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.primary)
                                        .cursor_pointer()
                                        .child("Create")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.create_listen_room();
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
        )
        // Public rooms list
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(format!("Public rooms ({})", rooms.len())))
                .child(if rooms.is_empty() {
                    div()
                        .rounded(px(14.0))
                        .bg(with_alpha(c.bg_secondary, 0.6))
                        .p(px(24.0))
                        .text_size(px(14.0))
                        .text_color(c.text_muted)
                        .child(if app.p2.listen_loading {
                            "Loading public rooms…"
                        } else {
                            "No public Listen Along rooms are live right now."
                        })
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(12.0))
                        .children(rooms.into_iter().enumerate().map(|(i, room)| {
                            let rid = room.id.clone();
                            div()
                                .id(("la-room", i))
                                .w(px(300.0))
                                .p(px(16.0))
                                .rounded(px(14.0))
                                .bg(with_alpha(c.bg_secondary, 0.78))
                                .border_1()
                                .border_color(c.border_subtle)
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.bg_hover).border_color(c.border_accent))
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                    this.join_listen_target(Target::Room(rid.clone()));
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(room.name))
                                        .child(
                                            div()
                                                .px(px(8.0))
                                                .py(px(2.0))
                                                .rounded(px(10.0))
                                                .bg(c.primary_soft)
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c.primary)
                                                .child(format!("{} listening", room.listener_count)),
                                        ),
                                )
                                .child(div().text_size(px(12.0)).text_color(c.text_muted).child(format!("Hosted by {}", room.host_name)))
                                .when_some(room.now_title, |el, np| {
                                    el.child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(c.text_secondary)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(format!("♪ {np}")),
                                    )
                                })
                        }))
                        .into_any_element()
                }),
        )
        .into_any_element()
}

fn render_listen_room(
    app: &mut NeuroApp,
    room: nk_core::listen::Room,
    c: Colors,
    cx: &mut Context<NeuroApp>,
) -> impl IntoElement {
    let ctl = app.listen_controls();
    let chat_focused = app.p2.active_input == ActiveInput::RoomChat;
    let draft = app.p2.listen_chat_draft.clone();
    let queue_items = app.p2.listen_queue.clone();
    let listeners = app.p2.listen_listeners.clone();
    let now_song = app.p2.listen_playback.song.clone();
    let now_playing_id = now_song.as_ref().map(|s| s.queue_item_id.clone());
    let is_playing = app.p2.listen_playback.playing;
    let repeat_mode = app.p2.listen_repeat;
    let invite_url = if !room.invite_code.is_empty() {
        format!("https://neurokaraoke.com/listen-along?code={}", room.invite_code)
    } else {
        format!("https://neurokaraoke.com/listen-along/{}", room.id)
    };
    let active_tab = app.p2.listen_tab;

    // Room chat scroll + emotes state
    let emote_px = app.cover_px(28);
    let emotes = app.p2.emotes.clone();
    let room_msgs = app.p2.listen_chat.clone();
    let r_max_y: f32 = app.room_chat_vscroll.max_offset().height.into();
    let r_cur_y: f32 = (-app.room_chat_vscroll.offset().y).into();
    let r_scrolled_up = r_max_y > 16.0 && r_cur_y < r_max_y - 36.0;
    let r_scroll_ref = app.room_chat_vscroll.clone();

    let add_song_modal = if app.p2.listen_add_song_open {
        Some(render_listen_add_song_modal(app, c, cx).into_any_element())
    } else {
        None
    };
    let add_pl_modal = if app.p2.listen_add_pl_open {
        Some(render_listen_add_playlist_modal(app, c, cx).into_any_element())
    } else {
        None
    };
    let settings_modal = if app.p2.listen_settings_open {
        Some(render_listen_settings_modal(app, c, cx).into_any_element())
    } else {
        None
    };
    let close_modal = if app.p2.listen_close_confirm {
        Some(render_listen_close_confirm(c, cx).into_any_element())
    } else {
        None
    };

    div()
        .relative()
        .size_full()
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        // Room header + host transport
        .child(
            div()
                .rounded(px(14.0))
                .bg(c.radio_card_bg())
                .border_1()
                .border_color(c.border_accent)
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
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
                                        .flex_wrap()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .id("la-back-rooms")
                                                .px(px(10.0))
                                                .py(px(5.0))
                                                .rounded(px(10.0))
                                                .bg(c.bg_elevated)
                                                .border_1()
                                                .border_color(c.border_subtle)
                                                .flex()
                                                .items_center()
                                                .gap(px(4.0))
                                                .text_size(px(12.0))
                                                .text_color(c.text_secondary)
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(c.bg_hover).text_color(c.text_primary))
                                                .child(icon("back", 14.0, c.text_secondary))
                                                .child("Rooms")
                                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                    this.p2.listen_viewing_room = false;
                                                    this.fetch_listen_rooms();
                                                    cx.notify();
                                                })),
                                        )
                                        .child(div().text_size(px(20.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(room.name.clone()))
                                        .when(!room.invite_code.is_empty(), |el| {
                                            el.child(
                                                div()
                                                    .px(px(8.0))
                                                    .py(px(2.0))
                                                    .rounded(px(8.0))
                                                    .bg(c.bg_elevated)
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(c.primary)
                                                    .child(format!("Code: {}", room.invite_code)),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("la-copy-invite")
                                                .px(px(9.0))
                                                .py(px(3.0))
                                                .rounded(px(8.0))
                                                .bg(c.bg_elevated)
                                                .border_1()
                                                .border_color(c.border_subtle)
                                                .flex()
                                                .items_center()
                                                .gap(px(5.0))
                                                .text_size(px(11.5))
                                                .text_color(c.text_secondary)
                                                .cursor_pointer()
                                                .hover(move |s| s.bg(c.bg_hover).text_color(c.text_primary))
                                                .child(icon("copy", 13.0, c.text_secondary))
                                                .child("Copy invite")
                                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                    cx.write_to_clipboard(ClipboardItem::new_string(invite_url.clone()));
                                                    this.show_toast("Copied invite link");
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(c.text_secondary)
                                        .child(format!(
                                            "Host: {} · {} listening · {}{}",
                                            room.host_name,
                                            room.listener_count.max(listeners.len() as u32),
                                            app.p2.listen_status,
                                            if ctl.is_host { " · You are host" } else if ctl.is_leader { " · Co-host" } else { "" }
                                        )),
                                )
                                .when_some(now_song, |el, s| {
                                    el.child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c.primary_light)
                                            .child(format!("♪ {}", s.title)),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .when(ctl.can_settings, |el| {
                                    el.child(
                                        div()
                                            .id("la-settings-btn")
                                            .px(px(12.0))
                                            .py(px(7.0))
                                            .rounded(px(10.0))
                                            .bg(c.bg_elevated)
                                            .border_1()
                                            .border_color(c.border_subtle)
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .text_size(px(12.5))
                                            .text_color(c.text_primary)
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(c.bg_hover))
                                            .child(icon("settings", 15.0, c.text_secondary))
                                            .child("Settings")
                                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                this.listen_open_settings();
                                                cx.notify();
                                            })),
                                    )
                                })
                                .when(ctl.can_close, |el| {
                                    el.child(
                                        div()
                                            .id("la-close-btn")
                                            .px(px(12.0))
                                            .py(px(7.0))
                                            .rounded(px(10.0))
                                            .bg(with_alpha(rgb(0xEF4444), 0.18))
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xEF4444))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(with_alpha(rgb(0xEF4444), 0.30)))
                                            .child("Close room")
                                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                this.p2.listen_close_confirm = true;
                                                cx.notify();
                                            })),
                                    )
                                })
                                .when(!ctl.can_close, |el| {
                                    el.child(
                                        div()
                                            .id("la-leave-btn")
                                            .px(px(14.0))
                                            .py(px(7.0))
                                            .rounded(px(10.0))
                                            .bg(with_alpha(rgb(0xEF4444), 0.18))
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xEF4444))
                                            .cursor_pointer()
                                            .child("Leave room")
                                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                this.leave_listen_room();
                                                cx.notify();
                                            })),
                                    )
                                }),
                        ),
                )
                // Host / Co-host playback transport bar
                .when(ctl.is_leader || ctl.can_play_now, |el| {
                    let rep_icon = if repeat_mode == nk_core::listen::RepeatMode::One {
                        "repeat-one"
                    } else {
                        "repeat"
                    };
                    el.child(
                        div()
                            .pt(px(8.0))
                            .border_t_1()
                            .border_color(with_alpha(c.border_subtle, 0.7))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .when(ctl.is_leader, |el| {
                                el.child(icon_button(
                                    "la-prev",
                                    "previous",
                                    18.0,
                                    false,
                                    true,
                                    c,
                                    cx.listener(|this, _, _, cx| {
                                        this.listen_skip_prev();
                                        cx.notify();
                                    }),
                                ))
                                .child(
                                    div()
                                        .id("la-playpause")
                                        .w(px(34.0))
                                        .h(px(34.0))
                                        .rounded(px(17.0))
                                        .bg(c.primary)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(c.primary_light))
                                        .child(icon(if is_playing { "pause" } else { "play" }, 18.0, c.bg_primary))
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.listen_play_pause();
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(icon_button(
                                "la-next",
                                "next",
                                18.0,
                                false,
                                true,
                                c,
                                cx.listener(|this, _, _, cx| {
                                    this.listen_skip_next();
                                    cx.notify();
                                }),
                            ))
                            .when(ctl.can_edit_queue, |el| {
                                el.child(icon_button(
                                    "la-shuffle",
                                    "shuffle",
                                    17.0,
                                    false,
                                    true,
                                    c,
                                    cx.listener(|this, _, _, cx| {
                                        this.listen_shuffle();
                                        cx.notify();
                                    }),
                                ))
                                .child(icon_button(
                                    "la-repeat",
                                    rep_icon,
                                    17.0,
                                    repeat_mode != nk_core::listen::RepeatMode::Off,
                                    true,
                                    c,
                                    cx.listener(|this, _, _, cx| {
                                        this.listen_cycle_repeat();
                                        cx.notify();
                                    }),
                                ))
                            }),
                    )
                }),
        )
        // Main split: Queue & Listeners (left) | Room Chat (right)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap(px(16.0))
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .min_w_0()
                        .rounded(px(14.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .p(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        // Tabs (Queue | Listeners) + Add buttons
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id("la-tab-q")
                                                .px(px(12.0))
                                                .py(px(5.0))
                                                .rounded(px(14.0))
                                                .bg(if active_tab == ListenTab::Queue { c.primary_soft } else { c.bg_elevated })
                                                .border_1()
                                                .border_color(if active_tab == ListenTab::Queue { c.border_accent } else { c.border_subtle })
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(if active_tab == ListenTab::Queue { c.primary } else { c.text_secondary })
                                                .cursor_pointer()
                                                .child(format!("Queue ({})", queue_items.len()))
                                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                    this.p2.listen_tab = ListenTab::Queue;
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            div()
                                                .id("la-tab-ppl")
                                                .px(px(12.0))
                                                .py(px(5.0))
                                                .rounded(px(14.0))
                                                .bg(if active_tab == ListenTab::Listeners { c.primary_soft } else { c.bg_elevated })
                                                .border_1()
                                                .border_color(if active_tab == ListenTab::Listeners { c.border_accent } else { c.border_subtle })
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(if active_tab == ListenTab::Listeners { c.primary } else { c.text_secondary })
                                                .cursor_pointer()
                                                .child(format!("Listeners ({})", listeners.len()))
                                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                    this.p2.listen_tab = ListenTab::Listeners;
                                                    cx.notify();
                                                })),
                                        ),
                                )
                                .when(ctl.can_add, |el| {
                                    el.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .id("la-add-song-btn")
                                                    .px(px(10.0))
                                                    .py(px(5.0))
                                                    .rounded(px(14.0))
                                                    .bg(c.primary)
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c.bg_primary)
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(c.primary_light))
                                                    .child(icon("add", 15.0, c.bg_primary))
                                                    .child("Add song")
                                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        this.p2.listen_add_song_open = true;
                                                        this.p2.active_input = ActiveInput::ListenAddSongSearch;
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .id("la-add-pl-btn")
                                                    .px(px(10.0))
                                                    .py(px(5.0))
                                                    .rounded(px(14.0))
                                                    .bg(c.bg_elevated)
                                                    .border_1()
                                                    .border_color(c.border_subtle)
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(c.text_primary)
                                                    .cursor_pointer()
                                                    .hover(move |s| s.bg(c.bg_hover))
                                                    .child(icon("playlist-add", 15.0, c.text_secondary))
                                                    .child("Playlist")
                                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                        this.p2.listen_add_pl_open = true;
                                                        cx.notify();
                                                    })),
                                            ),
                                    )
                                }),
                        )
                        // Active tab content
                        .child(if active_tab == ListenTab::Queue {
                            let q_len = queue_items.len();
                            div()
                                .id("la-q-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .children(queue_items.into_iter().enumerate().map(|(i, s)| {
                                    let is_now = now_playing_id.as_deref() == Some(s.queue_item_id.as_str());
                                    let is_first = i == 0;
                                    let is_last = i + 1 >= q_len;
                                    div()
                                        .id(("la-qrow", i))
                                        .px(px(10.0))
                                        .py(px(7.0))
                                        .rounded(px(8.0))
                                        .bg(if is_now { c.primary_soft } else { with_alpha(c.bg_elevated, 0.45) })
                                        .border_1()
                                        .border_color(if is_now { c.border_accent } else { transparent() })
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .hover(move |st| st.bg(c.bg_hover))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(1.0))
                                                .child(
                                                    div()
                                                        .text_size(px(13.0))
                                                        .font_weight(if is_now { FontWeight::BOLD } else { FontWeight::MEDIUM })
                                                        .text_color(if is_now { c.primary } else { c.text_primary })
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(format!("{}. {}", i + 1, s.title)),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(c.text_muted)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(s.artists.join(", ")),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(2.0))
                                                .when(ctl.can_play_now, |el| {
                                                    el.child(
                                                        div()
                                                            .id(("la-q-play", i))
                                                            .w(px(26.0))
                                                            .h(px(26.0))
                                                            .rounded(px(13.0))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .cursor_pointer()
                                                            .hover(move |st| st.bg(c.bg_elevated))
                                                            .child(icon("play", 15.0, c.primary))
                                                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                                this.listen_play_song_at(i);
                                                                cx.notify();
                                                            })),
                                                    )
                                                })
                                                .when(ctl.can_edit_queue, |el| {
                                                    el.child(
                                                        div()
                                                            .id(("la-q-next", i))
                                                            .w(px(26.0))
                                                            .h(px(26.0))
                                                            .rounded(px(13.0))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .cursor_pointer()
                                                            .hover(move |st| st.bg(c.bg_elevated))
                                                            .child(icon("play-next", 15.0, c.text_secondary))
                                                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                                this.listen_prioritize_song(i);
                                                                cx.notify();
                                                            })),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(("la-q-up", i))
                                                            .w(px(26.0))
                                                            .h(px(26.0))
                                                            .rounded(px(13.0))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .when(!is_first, |b| {
                                                                b.cursor_pointer().hover(move |st| st.bg(c.bg_elevated)).on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(move |this, _, _, cx| {
                                                                        this.listen_move_song(i, true);
                                                                        cx.notify();
                                                                    }),
                                                                )
                                                            })
                                                            .child(icon(
                                                                "arrow-up",
                                                                15.0,
                                                                if is_first { c.text_muted } else { c.text_secondary },
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(("la-q-dn", i))
                                                            .w(px(26.0))
                                                            .h(px(26.0))
                                                            .rounded(px(13.0))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .when(!is_last, |b| {
                                                                b.cursor_pointer().hover(move |st| st.bg(c.bg_elevated)).on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(move |this, _, _, cx| {
                                                                        this.listen_move_song(i, false);
                                                                        cx.notify();
                                                                    }),
                                                                )
                                                            })
                                                            .child(icon(
                                                                "arrow-down",
                                                                15.0,
                                                                if is_last { c.text_muted } else { c.text_secondary },
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(("la-q-rm", i))
                                                            .w(px(26.0))
                                                            .h(px(26.0))
                                                            .rounded(px(13.0))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .cursor_pointer()
                                                            .hover(move |st| st.bg(c.bg_elevated))
                                                            .child(icon("close", 15.0, rgb(0xEF4444).into()))
                                                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                                this.listen_remove_song(i);
                                                                cx.notify();
                                                            })),
                                                    )
                                                }),
                                        )
                                }))
                                .into_any_element()
                        } else {
                            div()
                                .id("la-ppl-scroll")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .children(listeners.into_iter().enumerate().map(|(i, l)| {
                                    let uid_co = l.user_id.clone();
                                    let uid_k = l.user_id.clone();
                                    let name_co = l.display_name.clone();
                                    let name_k = l.display_name.clone();
                                    let is_co = l.is_co_host;
                                    div()
                                        .id(("la-lrow", i))
                                        .px(px(12.0))
                                        .py(px(8.0))
                                        .rounded(px(10.0))
                                        .bg(with_alpha(c.bg_elevated, 0.5))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.0))
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .w(px(28.0))
                                                        .h(px(28.0))
                                                        .rounded(px(14.0))
                                                        .bg(c.primary_soft)
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_size(px(11.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(c.primary)
                                                        .child(chat::initials(&l.display_name)),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(13.0))
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(c.text_primary)
                                                        .overflow_hidden()
                                                        .whitespace_nowrap()
                                                        .text_ellipsis()
                                                        .child(l.display_name.clone()),
                                                )
                                                .when(l.is_host, |el| {
                                                    el.child(
                                                        div()
                                                            .px(px(6.0))
                                                            .py(px(1.0))
                                                            .rounded(px(6.0))
                                                            .bg(c.primary_soft)
                                                            .text_size(px(10.5))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(c.primary)
                                                            .child("Host"),
                                                    )
                                                })
                                                .when(!l.is_host && is_co, |el| {
                                                    el.child(
                                                        div()
                                                            .px(px(6.0))
                                                            .py(px(1.0))
                                                            .rounded(px(6.0))
                                                            .bg(with_alpha(rgb(0xA855F7), 0.2))
                                                            .text_size(px(10.5))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(rgb(0xC084FC))
                                                            .child("Co-host"),
                                                    )
                                                }),
                                        )
                                        .when(ctl.can_manage_people && !l.is_host, |el| {
                                            el.child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .id(("la-cohost", i))
                                                            .px(px(8.0))
                                                            .py(px(4.0))
                                                            .rounded(px(8.0))
                                                            .bg(if is_co { c.primary_soft } else { c.bg_elevated })
                                                            .border_1()
                                                            .border_color(if is_co { c.border_accent } else { c.border_subtle })
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(4.0))
                                                            .text_size(px(11.5))
                                                            .text_color(if is_co { c.primary } else { c.text_secondary })
                                                            .cursor_pointer()
                                                            .hover(move |s| s.bg(c.bg_hover))
                                                            .child(icon("shield", 13.0, if is_co { c.primary } else { c.text_secondary }))
                                                            .child(if is_co { "Remove co-host" } else { "Co-host" })
                                                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                                this.listen_toggle_cohost(uid_co.clone(), !is_co, &name_co);
                                                                cx.notify();
                                                            })),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(("la-kick", i))
                                                            .w(px(28.0))
                                                            .h(px(28.0))
                                                            .rounded(px(8.0))
                                                            .bg(with_alpha(rgb(0xEF4444), 0.14))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .cursor_pointer()
                                                            .hover(|s| s.bg(with_alpha(rgb(0xEF4444), 0.28)))
                                                            .child(icon("person-remove", 15.0, rgb(0xEF4444).into()))
                                                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                                                this.listen_kick_user(uid_k.clone(), &name_k);
                                                                cx.notify();
                                                            })),
                                                    ),
                                            )
                                        })
                                }))
                                .into_any_element()
                        }),
                )
                // Right column: Room Chat with inline emotes, Jump to bottom, and Emote Picker
                .child(
                    div()
                        .w(px(360.0))
                        .h_full()
                        .rounded(px(14.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .p(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(div().text_size(px(15.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Room Chat"))
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .child(
                                    div()
                                        .id("la-chat-scroll")
                                        .track_scroll(&app.room_chat_vscroll)
                                        .size_full()
                                        .overflow_y_scroll()
                                        .flex()
                                        .flex_col()
                                        .children(room_msgs.into_iter().enumerate().map(|(i, m)| {
                                            render_chat_row(("lac", i), &m, app.p2.utc_offset_secs, &emotes, &mut app.covers, emote_px, c, None)
                                        })),
                                )
                                .when(r_scrolled_up, |el| {
                                    el.child(
                                        div()
                                            .id("la-chat-jump-bottom")
                                            .absolute()
                                            .bottom(px(8.0))
                                            .right(px(10.0))
                                            .px(px(11.0))
                                            .py(px(5.0))
                                            .rounded(px(16.0))
                                            .bg(c.primary)
                                            .flex()
                                            .items_center()
                                            .gap(px(4.0))
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(c.primary_light))
                                            .child(icon("arrow-down", 14.0, c.bg_primary))
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c.bg_primary)
                                                    .child("Jump to bottom"),
                                            )
                                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                cx.stop_propagation();
                                                r_scroll_ref.scroll_to_bottom();
                                            }),
                                    )
                                }),
                        )
                        .when(app.p2.room_picker_open, |el| {
                            el.child(render_emote_picker(app, true, c, cx))
                        })
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("la-emote-btn")
                                        .w(px(36.0))
                                        .h(px(36.0))
                                        .rounded(px(8.0))
                                        .bg(if app.p2.room_picker_open { c.primary_soft } else { c.bg_elevated })
                                        .border_1()
                                        .border_color(if app.p2.room_picker_open { c.border_accent } else { c.border_subtle })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(c.bg_hover))
                                        .child(icon(
                                            "smile",
                                            18.0,
                                            if app.p2.room_picker_open { c.primary } else { c.text_secondary },
                                        ))
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.p2.room_picker_open = !this.p2.room_picker_open;
                                            if this.p2.room_picker_open {
                                                this.load_chat_emotes();
                                                this.p2.active_input = ActiveInput::RoomEmoteSearch;
                                            } else if this.p2.active_input == ActiveInput::RoomEmoteSearch {
                                                this.p2.active_input = ActiveInput::RoomChat;
                                            }
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id("la-chat-in")
                                        .flex_1()
                                        .min_w_0()
                                        .h(px(36.0))
                                        .px(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(c.bg_elevated)
                                        .border_1()
                                        .border_color(if chat_focused { c.primary } else { c.border_subtle })
                                        .flex()
                                        .items_center()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(13.0))
                                        .text_color(if draft.is_empty() { c.text_muted } else { c.text_primary })
                                        .cursor_text()
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.p2.active_input = ActiveInput::RoomChat;
                                            cx.notify();
                                        }))
                                        .child(if draft.is_empty() {
                                            "Chat in room…".to_owned()
                                        } else if chat_focused {
                                            format!("{draft}|")
                                        } else {
                                            draft
                                        }),
                                )
                                .child(
                                    div()
                                        .id("la-chat-send")
                                        .w(px(36.0))
                                        .h(px(36.0))
                                        .rounded(px(8.0))
                                        .bg(c.primary)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .child(icon("send", 17.0, c.bg_primary))
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.send_listen_chat();
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
        )
        .when_some(add_song_modal, |el, m| el.child(m))
        .when_some(add_pl_modal, |el, m| el.child(m))
        .when_some(settings_modal, |el, m| el.child(m))
        .when_some(close_modal, |el, m| el.child(m))
}

fn render_listen_add_song_modal(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let q = app.p2.listen_add_song_query.trim().to_lowercase();
    let focused = app.p2.active_input == ActiveInput::ListenAddSongSearch;
    let matches: Vec<nk_core::models::Song> = if q.is_empty() {
        app.all_songs
            .iter()
            .filter(|s| s.server_id.is_some())
            .take(30)
            .cloned()
            .collect()
    } else {
        app.search_index
            .query(&q, 40)
            .into_iter()
            .filter_map(|i| app.all_songs.get(i))
            .filter(|s| s.server_id.is_some())
            .take(30)
            .cloned()
            .collect()
    };

    div()
        .id("la-add-song-bg")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.p2.listen_add_song_open = false;
            if this.p2.active_input == ActiveInput::ListenAddSongSearch {
                this.p2.active_input = ActiveInput::None;
            }
            cx.notify();
        }))
        .child(
            div()
                .id("la-add-song-card")
                .w(px(520.0))
                .max_h(px(560.0))
                .rounded(px(16.0))
                .bg(c.bg_secondary)
                .border_1()
                .border_color(c.border_default)
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Add song to room"))
                        .child(icon_button(
                            "la-as-close",
                            "close",
                            18.0,
                            false,
                            true,
                            c,
                            cx.listener(|this, _, _, cx| {
                                this.p2.listen_add_song_open = false;
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    div()
                        .id("la-as-input")
                        .h(px(40.0))
                        .px(px(12.0))
                        .rounded(px(10.0))
                        .bg(c.bg_elevated)
                        .border_1()
                        .border_color(if focused { c.primary } else { c.border_subtle })
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.p2.active_input = ActiveInput::ListenAddSongSearch;
                            cx.notify();
                        }))
                        .child(icon("search", 17.0, if focused { c.primary } else { c.text_muted }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(13.5))
                                .text_color(if app.p2.listen_add_song_query.is_empty() { c.text_muted } else { c.text_primary })
                                .child(if app.p2.listen_add_song_query.is_empty() && !focused {
                                    "Search catalog songs…".to_owned()
                                } else if focused {
                                    format!("{}|", app.p2.listen_add_song_query)
                                } else {
                                    app.p2.listen_add_song_query.clone()
                                }),
                        ),
                )
                .child(
                    div()
                        .id("la-as-list")
                        .flex_1()
                        .min_h(px(280.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .children(matches.into_iter().enumerate().map(|(i, song)| {
                            let sid = song.server_id.clone().unwrap_or_default();
                            let in_q = app.p2.listen_queue.iter().any(|x| x.song_id.eq_ignore_ascii_case(&sid));
                            let s_add = song.clone();
                            div()
                                .id(("la-as-row", i))
                                .px(px(10.0))
                                .py(px(8.0))
                                .rounded(px(8.0))
                                .bg(with_alpha(c.bg_elevated, 0.5))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.bg_hover))
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                    this.listen_add_song(&s_add);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(c.text_primary)
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(song.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(c.text_muted)
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(crate::widgets::artist_line(&song)),
                                        ),
                                )
                                .child(icon(
                                    if in_q { "check" } else { "add" },
                                    17.0,
                                    if in_q { rgb(0x22C55E).into() } else { c.primary },
                                ))
                        })),
                ),
        )
}

fn render_listen_add_playlist_modal(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let favs = app.p2.lib.favorites.clone();
    let setlists: Vec<(String, Vec<nk_core::models::Song>)> = app
        .catalog
        .setlists
        .iter()
        .take(25)
        .map(|s| (s.title.clone(), s.songs.clone()))
        .collect();

    div()
        .id("la-add-pl-bg")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.p2.listen_add_pl_open = false;
            cx.notify();
        }))
        .child(
            div()
                .id("la-add-pl-card")
                .w(px(460.0))
                .max_h(px(520.0))
                .rounded(px(16.0))
                .bg(c.bg_secondary)
                .border_1()
                .border_color(c.border_default)
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Add playlist to room"))
                        .child(icon_button(
                            "la-apl-close",
                            "close",
                            18.0,
                            false,
                            true,
                            c,
                            cx.listener(|this, _, _, cx| {
                                this.p2.listen_add_pl_open = false;
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    div()
                        .id("la-apl-list")
                        .flex_1()
                        .min_h(px(260.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .when(!favs.is_empty(), |el| {
                            let cnt = favs.len();
                            el.child(
                                div()
                                    .id("la-apl-favs")
                                    .px(px(12.0))
                                    .py(px(10.0))
                                    .rounded(px(10.0))
                                    .bg(c.primary_soft)
                                    .border_1()
                                    .border_color(c.border_accent)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(c.bg_hover))
                                    .child(div().text_size(px(13.5)).font_weight(FontWeight::BOLD).text_color(c.primary).child("My Favourites"))
                                    .child(div().text_size(px(12.0)).text_color(c.text_secondary).child(format!("{cnt} songs")))
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                        this.listen_add_playlist_songs("Favourites", &favs);
                                        cx.notify();
                                    })),
                            )
                        })
                        .children(setlists.into_iter().enumerate().map(|(i, (name, songs))| {
                            let cnt = songs.len();
                            div()
                                .id(("la-apl-sl", i))
                                .px(px(12.0))
                                .py(px(9.0))
                                .rounded(px(10.0))
                                .bg(with_alpha(c.bg_elevated, 0.5))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.bg_hover))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .text_size(px(13.0))
                                        .text_color(c.text_primary)
                                        .child(name.clone()),
                                )
                                .child(div().text_size(px(12.0)).text_color(c.text_muted).child(format!("{cnt} songs")))
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                    this.listen_add_playlist_songs(&name, &songs);
                                    cx.notify();
                                }))
                        })),
                ),
        )
}

fn render_listen_settings_modal(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let draft = &app.p2.listen_settings_draft;
    div()
        .id("la-set-bg")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.p2.listen_settings_open = false;
            cx.notify();
        }))
        .child(
            div()
                .id("la-set-card")
                .w(px(420.0))
                .rounded(px(16.0))
                .bg(c.bg_secondary)
                .border_1()
                .border_color(c.border_default)
                .p(px(22.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Room settings"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(13.5)).text_color(c.text_primary).child("Public room (listed in lobby)"))
                        .child(toggle_switch(
                            "la-s-pub",
                            draft.public,
                            c,
                            cx.listener(|this, _, _, cx| {
                                this.p2.listen_settings_draft.public = !this.p2.listen_settings_draft.public;
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(13.5)).text_color(c.text_primary).child("Allow listeners to add songs"))
                        .child(toggle_switch(
                            "la-s-add",
                            draft.listeners_add,
                            c,
                            cx.listener(|this, _, _, cx| {
                                this.p2.listen_settings_draft.listeners_add = !this.p2.listen_settings_draft.listeners_add;
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_size(px(13.5)).text_color(c.text_primary).child("Allow listeners to skip & pick songs"))
                        .child(toggle_switch(
                            "la-s-ctl",
                            draft.listeners_control,
                            c,
                            cx.listener(|this, _, _, cx| {
                                this.p2.listen_settings_draft.listeners_control = !this.p2.listen_settings_draft.listeners_control;
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("la-s-cancel")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .text_size(px(13.0))
                                .text_color(c.text_secondary)
                                .cursor_pointer()
                                .child("Cancel")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.p2.listen_settings_open = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("la-s-save")
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(10.0))
                                .bg(c.primary)
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.bg_primary)
                                .cursor_pointer()
                                .child("Save")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.listen_save_settings();
                                    cx.notify();
                                })),
                        ),
                ),
        )
}

fn render_listen_close_confirm(c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    div()
        .id("la-cls-bg")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.p2.listen_close_confirm = false;
            cx.notify();
        }))
        .child(
            div()
                .id("la-cls-card")
                .w(px(380.0))
                .rounded(px(16.0))
                .bg(c.bg_secondary)
                .border_1()
                .border_color(c.border_default)
                .p(px(22.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Close this room?"))
                .child(div().text_size(px(13.0)).text_color(c.text_secondary).child("Closing ends the session for all listeners currently in the room."))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("la-cls-no")
                                .px(px(14.0))
                                .py(px(7.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .text_size(px(13.0))
                                .text_color(c.text_secondary)
                                .cursor_pointer()
                                .child("Cancel")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.p2.listen_close_confirm = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("la-cls-yes")
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(10.0))
                                .bg(rgb(0xEF4444))
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .cursor_pointer()
                                .child("Close room")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.listen_close_room_now();
                                    cx.notify();
                                })),
                        ),
                ),
        )
}

// =============================================================================
// DAILY BANDLE QUIZ (1:1 port of screens/quiz.slint)
// =============================================================================

pub fn render_quiz(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let tab = app.p2.quiz_tab;
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let secs_left = 86_400 - (now_unix % 86_400);
    let countdown_str = format!(
        "Next challenge in {:02}:{:02}:{:02}",
        secs_left / 3600,
        (secs_left / 60) % 60,
        secs_left % 60
    );
    let tab_btn = |id: &'static str, lbl: &'static str, t: QuizTab| {
        let active = tab == t;
        div()
            .id(id)
            .px(px(16.0))
            .py(px(7.0))
            .rounded(px(18.0))
            .bg(if active { c.primary_soft } else { c.bg_elevated })
            .border_1()
            .border_color(if active { c.border_accent } else { c.border_subtle })
            .text_size(px(13.0))
            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
            .text_color(if active { c.primary } else { c.text_secondary })
            .cursor_pointer()
            .child(lbl)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.p2.quiz_tab = t;
                if t == QuizTab::Leaderboard && this.p2.quiz_board.is_none() && !this.p2.quiz_board_loading {
                    this.load_quiz_board(this.p2.quiz_board_tab);
                }
                cx.notify();
            }))
    };

    div()
        .id("quiz-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(px(24.0))
        .pb(px(84.0))
        .flex()
        .flex_col()
        .gap(px(20.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(div().text_size(px(28.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Daily Bandle"))
                        .child(tab_btn("qz-tab-play", "Play", QuizTab::Play))
                        .child(tab_btn("qz-tab-board", "Leaderboard", QuizTab::Leaderboard)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(12.0))
                                .bg(c.bg_elevated)
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c.text_secondary)
                                .child(countdown_str),
                        )
                        .when_some(app.p2.quiz_today.as_ref(), |el, t| {
                            let day = t.date.split('T').next().unwrap_or(&t.date).to_owned();
                            el.child(div().text_size(px(13.0)).text_color(c.text_muted).child(day))
                        }),
                ),
        )
        .child(if tab == QuizTab::Play {
            render_quiz_play(app, c, cx).into_any_element()
        } else {
            render_quiz_board(app, c, cx).into_any_element()
        })
}

fn render_quiz_play(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    if app.p2.quiz_loading {
        return div().p(px(24.0)).text_color(c.text_muted).child("Loading today's Bandle challenge…").into_any_element();
    }

    let u = &app.p2.quiz_user;
    let attempts = &app.p2.quiz_status.attempts;
    let finished = app.p2.quiz_finished.clone();
    let clip = app.p2.quiz_clip.clone();
    let focused = app.p2.active_input == ActiveInput::QuizGuess;
    let suggestions: Vec<_> = app.p2.quiz_suggestions().into_iter().cloned().collect();
    let win_pct = if u.played == 0 {
        0
    } else {
        (u.won as f32 * 100.0 / u.played as f32).round() as u32
    };
    let mut clip_lens: [u32; 6] = [3, 6, 9, 15, 30, 60];
    for a in attempts {
        if let Some(slot) = (a.number as usize).checked_sub(1).and_then(|i| clip_lens.get_mut(i)) {
            if a.clip_secs > 0 {
                *slot = a.clip_secs;
            }
        }
    }
    if let Some(ref cl) = clip {
        if let Some(slot) = (cl.attempt as usize).checked_sub(1).and_then(|i| clip_lens.get_mut(i)) {
            if cl.clip_secs > 0 {
                *slot = cl.clip_secs;
            }
        }
    }
    let next_idx = attempts.len();
    let skip_lbl = match (clip_lens.get(next_idx), clip_lens.get(next_idx + 1)) {
        (Some(&now_s), Some(&nxt_s)) if nxt_s > now_s => format!("Skip (+{}s)", nxt_s - now_s),
        _ => "Skip".to_owned(),
    };

    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .max_w(px(760.0))
        // User stats row
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .children(
                    [
                        ("Streak", u.streak.to_string()),
                        ("Best Streak", u.longest_streak.to_string()),
                        ("Played", u.played.to_string()),
                        ("Win %", format!("{win_pct}%")),
                    ]
                    .into_iter()
                    .map(|(k, v)| {
                        div()
                            .flex_1()
                            .rounded(px(12.0))
                            .bg(with_alpha(c.bg_secondary, 0.7))
                            .p(px(14.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(div().text_size(px(11.0)).text_color(c.text_muted).child(k))
                            .child(div().text_size(px(20.0)).font_weight(FontWeight::BOLD).text_color(c.primary).child(v))
                    }),
                ),
        )
        // 6 Clip-length attempt tiles (matching quiz.slint ClipTile)
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .children((0..6usize).map(|idx| {
                    let att = attempts.get(idx);
                    let is_active = att.is_none() && idx == attempts.len() && finished.is_none();
                    let secs_lbl = format!("{}s", clip_lens[idx]);
                    let (bg, border, fg, sub) = match att {
                        Some(a) if a.status == Status::Correct => (
                            rgb(0x22C55E).into(),
                            rgb(0x22C55E).into(),
                            rgb(0xFFFFFF).into(),
                            a.guessed_title.clone().unwrap_or_else(|| "Correct".into()),
                        ),
                        Some(a) if a.status == Status::Skipped => (
                            c.bg_hover,
                            c.text_muted,
                            c.text_secondary,
                            "Skipped".to_owned(),
                        ),
                        Some(a) => (
                            rgb(0xEF4444).into(),
                            rgb(0xEF4444).into(),
                            rgb(0xFFFFFF).into(),
                            a.guessed_title.clone().unwrap_or_else(|| "Wrong".into()),
                        ),
                        None if is_active => (
                            c.primary_soft,
                            c.primary,
                            c.text_primary,
                            "Current".to_owned(),
                        ),
                        None => (
                            with_alpha(c.bg_secondary, 0.5),
                            with_alpha(c.primary, 0.35),
                            c.text_primary,
                            String::new(),
                        ),
                    };
                    let mut tile = div()
                        .flex_1()
                        .min_w_0()
                        .h(px(64.0))
                        .px(px(6.0))
                        .rounded(px(10.0))
                        .bg(bg)
                        .border_1()
                        .border_color(border)
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(fg)
                                .child(secs_lbl),
                        )
                        .when(!sub.is_empty(), |el| {
                            el.child(
                                div()
                                    .w_full()
                                    .text_center()
                                    .text_size(px(10.5))
                                    .text_color(with_alpha(fg, 0.88))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(sub),
                            )
                        });
                    if is_active {
                        tile = tile.border_2().shadow(vec![BoxShadow {
                            color: with_alpha(c.primary, 0.45),
                            offset: point(px(0.0), px(0.0)),
                            blur_radius: px(12.0),
                            spread_radius: px(0.0),
                        }]);
                    }
                    tile
                })),
        )
        .when_some(app.p2.quiz_error.clone(), |el, err| {
            el.child(div().text_size(px(13.0)).text_color(rgb(0xEF4444)).child(err))
        })
        // Either Finished Card (+ Guess Distribution & Global Today) OR Active Clip + Guess Controls
        .child(if let Some(fin) = finished {
            let answer_title = fin.song_title.clone();
            let answer_artist = fin.artist.clone();
            let dist = u.distribution;
            let dist_max = dist.iter().copied().max().unwrap_or(1).max(1);
            let global = app.p2.quiz_global.clone();
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .rounded(px(16.0))
                        .bg(with_alpha(c.bg_secondary, 0.85))
                        .border_1()
                        .border_color(if fin.won { rgb(0x22C55E) } else { rgb(0xEF4444) })
                        .p(px(24.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(22.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if fin.won { rgb(0x22C55E) } else { rgb(0xEF4444) })
                                .child(if fin.won { "You got today's song!" } else { "Better luck tomorrow!" }),
                        )
                        .child(div().text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD).text_color(c.text_primary).child(answer_title.clone()))
                        .child(div().text_size(px(14.0)).text_color(c.text_secondary).child(answer_artist.clone()))
                        .child(
                            div()
                                .pt(px(6.0))
                                .child(
                                    div()
                                        .id("qz-play-ans")
                                        .w(px(170.0))
                                        .px(px(16.0))
                                        .py(px(9.0))
                                        .rounded(px(20.0))
                                        .bg(c.play_btn_bg())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(6.0))
                                        .cursor_pointer()
                                        .child(icon("play", 18.0, c.bg_primary))
                                        .child(div().text_size(px(14.0)).font_weight(FontWeight::BOLD).text_color(c.bg_primary).child("Play full song"))
                                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                            if let Some(song) = this.catalog.song_by_credits(&answer_title, &answer_artist, "").cloned() {
                                                this.play_list(vec![song], 0);
                                                cx.notify();
                                            }
                                        })),
                                ),
                        ),
                )
                // Guess Distribution Bar Chart + Everyone Today (matching quiz.slint results)
                .child(
                    div()
                        .rounded(px(16.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .p(px(20.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(15.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Guess distribution"))
                                .when_some(global, |el, g| {
                                    el.child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(c.text_secondary)
                                            .child(format!(
                                                "Today: {} players · {:.0}% won · avg {:.1} tries",
                                                g.players, g.win_rate, g.average_attempt
                                            )),
                                    )
                                }),
                        )
                        .children(dist.into_iter().enumerate().map(|(i, cnt)| {
                            let frac = if cnt == 0 { 0.02 } else { (cnt as f32 / dist_max as f32).clamp(0.05, 1.0) };
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .w(px(28.0))
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c.text_secondary)
                                        .child(format!("#{}", i + 1)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .h(px(10.0))
                                        .rounded(px(5.0))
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
                .into_any_element()
        } else {
            let fx_lbl = clip.as_ref().map(|cl| bandle::effect_label(cl.effect)).unwrap_or("");
            div()
                .rounded(px(16.0))
                .bg(with_alpha(c.bg_secondary, 0.8))
                .p(px(22.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                // Play Clip bar
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .id("qz-play-clip")
                                .px(px(20.0))
                                .py(px(10.0))
                                .rounded(px(22.0))
                                .bg(c.play_btn_bg())
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.play_btn_hover_bg()))
                                .child(icon("play", 20.0, c.bg_primary))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.bg_primary)
                                        .child(match &clip {
                                            Some(cl) => format!("Play clip #{} ({}s)", cl.attempt, cl.clip_secs),
                                            None => "Loading clip…".into(),
                                        }),
                                )
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.play_quiz_clip();
                                    cx.notify();
                                })),
                        )
                        .when(!fx_lbl.is_empty(), |el| {
                            el.child(
                                div()
                                    .px(px(10.0))
                                    .py(px(4.0))
                                    .rounded(px(12.0))
                                    .bg(c.accent_soft)
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c.accent)
                                    .child(format!("Effect: {fx_lbl}")),
                            )
                        }),
                )
                // Guess input + buttons
                .child(
                    div()
                        .flex()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("qz-guess-in")
                                .flex_1()
                                .min_w_0()
                                .h(px(42.0))
                                .px(px(14.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .border_1()
                                .border_color(if focused { c.primary } else { c.border_subtle })
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(14.0))
                                .text_color(if app.p2.quiz_guess_input.is_empty() { c.text_muted } else { c.text_primary })
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.active_input = ActiveInput::QuizGuess;
                                    cx.notify();
                                }))
                                .child(if app.p2.quiz_guess_input.is_empty() {
                                    "Type a song name to guess…".to_owned()
                                } else if focused {
                                    format!("{}|", app.p2.quiz_guess_input)
                                } else {
                                    app.p2.quiz_guess_input.clone()
                                }),
                        )
                        .child(
                            div()
                                .id("qz-submit")
                                .px(px(18.0))
                                .h(px(42.0))
                                .rounded(px(10.0))
                                .bg(c.primary)
                                .flex()
                                .items_center()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.bg_primary)
                                .cursor_pointer()
                                .child("Guess")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.submit_quiz_guess(false);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("qz-skip")
                                .px(px(16.0))
                                .h(px(42.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .flex()
                                .items_center()
                                .text_size(px(14.0))
                                .text_color(c.text_secondary)
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.bg_hover).text_color(c.text_primary))
                                .child(skip_lbl)
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.submit_quiz_guess(true);
                                    cx.notify();
                                })),
                        ),
                )
                // Autocomplete suggestions
                .when(!suggestions.is_empty(), |el| {
                    el.child(
                        div()
                            .rounded(px(10.0))
                            .bg(c.bg_elevated)
                            .border_1()
                            .border_color(c.border_default)
                            .p(px(4.0))
                            .flex()
                            .flex_col()
                            .children(suggestions.into_iter().enumerate().map(|(i, s)| {
                                let picked = s.clone();
                                div()
                                    .id(("qz-sug", i))
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(7.0))
                                    .text_size(px(13.0))
                                    .text_color(c.text_primary)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(c.bg_hover))
                                    .child(s.label)
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.p2.quiz_guess_input = picked.label.clone();
                                        this.p2.quiz_selected_song = Some(picked.clone());
                                        cx.notify();
                                    }))
                            })),
                    )
                })
                .into_any_element()
        })
        .into_any_element()
}

fn render_quiz_board(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let tabs = [
        ("qb-today", "Today", Board::Today),
        ("qb-week", "This week", Board::Week),
        ("qb-month", "This month", Board::Month),
        ("qb-all", "All time", Board::AllTime),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(div().flex().gap(px(8.0)).children(tabs.into_iter().map(|(id, lbl, b)| {
            let active = app.p2.quiz_board_tab == b;
            div()
                .id(id)
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(14.0))
                .bg(if active { c.primary_soft } else { c.bg_elevated })
                .border_1()
                .border_color(if active { c.border_accent } else { c.border_subtle })
                .text_size(px(13.0))
                .text_color(if active { c.primary } else { c.text_secondary })
                .cursor_pointer()
                .child(lbl)
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    this.load_quiz_board(b);
                    cx.notify();
                }))
        })))
        .child(if let Some(ref page) = app.p2.quiz_board {
            let cols = app.p2.quiz_board_tab.columns();
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(div().flex().gap(px(12.0)).children(page.stats.iter().map(|st| {
                    div()
                        .flex_1()
                        .rounded(px(12.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(div().text_size(px(11.0)).text_color(c.text_muted).child(st.label.clone()))
                        .child(
                            div()
                                .text_size(px(18.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(match st.good {
                                    Some(true) => rgb(0x22C55E).into(),
                                    Some(false) => rgb(0xEF4444).into(),
                                    None => c.text_primary,
                                })
                                .child(if st.rate.is_empty() { st.value.clone() } else { format!("{} ({})", st.value, st.rate) }),
                        )
                })))
                .child(
                    div()
                        .rounded(px(14.0))
                        .bg(with_alpha(c.bg_secondary, 0.7))
                        .p(px(12.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(6.0))
                                .flex()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_muted)
                                .child(div().w(px(44.0)).child("#"))
                                .child(div().flex_1().child("Player"))
                                .child(div().w(px(90.0)).child(cols[0]))
                                .child(div().w(px(80.0)).child(cols[1]))
                                .child(div().w(px(70.0)).child(cols[2])),
                        )
                        .children(page.rows.iter().take(25).map(|r| {
                            div()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(8.0))
                                .bg(if r.rank <= 3 { c.primary_softer } else { transparent() })
                                .flex()
                                .items_center()
                                .text_size(px(13.0))
                                .child(div().w(px(44.0)).font_weight(FontWeight::BOLD).text_color(c.primary).child(format!("#{}", r.rank)))
                                .child(div().flex_1().text_color(c.text_primary).child(r.name.clone()))
                                .child(div().w(px(90.0)).font_weight(FontWeight::SEMIBOLD).text_color(c.text_primary).child(r.score.clone()))
                                .child(div().w(px(80.0)).text_color(c.text_secondary).child(r.middle.clone()))
                                .child(div().w(px(70.0)).text_color(c.text_muted).child(r.last.clone()))
                        })),
                )
                .into_any_element()
        } else {
            div().text_color(c.text_muted).child(if app.p2.quiz_board_loading { "Loading leaderboard…" } else { "No leaderboard data." }).into_any_element()
        })
}
