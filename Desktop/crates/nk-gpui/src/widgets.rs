use crate::theme::{transparent, with_alpha, Colors};
use gpui::prelude::FluentBuilder;
use gpui::*;
use nk_core::models::Song;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// Crisp Material Design SVG icon served via `NkAssets`.
pub fn icon(name: &str, size_px: f32, color: Hsla) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .w(px(size_px))
        .h(px(size_px))
        .text_color(color)
        .flex_shrink_0()
}

/// Exact `IconButton` from `components/player_bar.slint`: 36×36 circle with hover bg and 4px active dot.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon_name: &str,
    icon_size: f32,
    active: bool,
    enabled: bool,
    c: Colors,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let fg = if !enabled {
        c.text_muted
    } else if active {
        c.primary
    } else {
        c.text_secondary
    };
    let bg = if enabled && active { c.primary_softer } else { transparent() };

    let mut btn = div()
        .id(id)
        .relative()
        .w(px(36.0))
        .h(px(36.0))
        .rounded(px(18.0))
        .bg(bg)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .child(icon(icon_name, icon_size, fg))
        .when(active && enabled, |el| {
            el.child(
                div()
                    .absolute()
                    .bottom(px(3.0))
                    .w(px(4.0))
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(c.primary),
            )
        });

    if enabled {
        btn = btn
            .cursor_pointer()
            .hover(move |s| s.bg(c.bg_hover))
            .on_mouse_down(MouseButton::Left, on_click);
    }
    btn
}

/// Exact `Cover` from `components/cover.slint`: rounded image or `bg-elevated` tile with `music-note` SVG.
/// Always wraps `img` in an `.overflow_hidden()` container so non-square covers never bleed outside.
pub fn cover_box(image: Option<Arc<RenderImage>>, size_px: f32, radius_px: f32, c: Colors) -> AnyElement {
    cover_rect(image, size_px, size_px, radius_px, c)
}

/// Rounded rectangular image box with guaranteed clip bounds (e.g. 16:9 video thumbnails).
pub fn cover_rect(
    image: Option<Arc<RenderImage>>,
    w_px: f32,
    h_px: f32,
    radius_px: f32,
    c: Colors,
) -> AnyElement {
    if let Some(img_data) = image {
        div()
            .w(px(w_px))
            .h(px(h_px))
            .rounded(px(radius_px))
            .overflow_hidden()
            .bg(c.bg_elevated)
            .flex_shrink_0()
            .child(
                img(img_data)
                    .w(px(w_px))
                    .h(px(h_px))
                    .rounded(px(radius_px))
                    .object_fit(ObjectFit::Cover),
            )
            .into_any_element()
    } else {
        div()
            .w(px(w_px))
            .h(px(h_px))
            .rounded(px(radius_px))
            .bg(c.bg_elevated)
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .child(icon("music-note", (h_px * 0.42).clamp(18.0, 56.0), c.text_muted))
            .into_any_element()
    }
}

/// Formats `original artist · cover singer` exactly like `nk-app::media::artist_line`.
pub fn artist_line(song: &Song) -> String {
    match (song.artist.is_empty(), song.cover_artists.is_empty()) {
        (false, false) => format!("{} · {}", song.artist, song.cover_artists),
        (false, true) => song.artist.clone(),
        (true, false) => song.cover_artists.clone(),
        (true, true) => String::new(),
    }
}

/// Exact `Bar` from `components/player_bar.slint`: thin gradient fill bar (`primary -> accent`),
/// expands on hover with white/primary-ringed thumb, smooth click + drag in `0..=1`.
pub fn gradient_bar(
    id: impl Into<ElementId>,
    value: f32,
    bounds_cell: Rc<Cell<Bounds<Pixels>>>,
    c: Colors,
    on_pick: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let frac = value.clamp(0.0, 1.0);
    let bounds_down = bounds_cell.clone();
    let bounds_move = bounds_cell.clone();
    let on_pick = Rc::new(on_pick);
    let on_pick_move = on_pick.clone();
    let group_name: SharedString = format!("bar-{:?}", id.into()).into();
    let bar_id: ElementId = group_name.clone().into();

    div()
        .id(bar_id)
        .group(group_name.clone())
        .relative()
        .flex_1()
        .h(px(16.0))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
            let b = bounds_down.get();
            let w: f32 = b.size.width.into();
            if w > 1.0 {
                let rel: f32 = (ev.position.x - b.origin.x).into();
                on_pick((rel / w).clamp(0.0, 1.0), window, cx);
            }
        })
        .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
            if ev.pressed_button == Some(MouseButton::Left) {
                let b = bounds_move.get();
                let w: f32 = b.size.width.into();
                if w > 1.0 {
                    let rel: f32 = (ev.position.x - b.origin.x).into();
                    on_pick_move((rel / w).clamp(0.0, 1.0), window, cx);
                }
            }
        })
        .child(
            div()
                .w_full()
                .h(px(4.0))
                .group_hover(group_name.clone(), |s| s.h(px(6.0)))
                .rounded(px(99.0))
                .bg(c.bg_hover)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(frac))
                        .rounded(px(99.0))
                        .bg(c.bar_fill()),
                ),
        )
        .child(
            div()
                .absolute()
                .left(relative(frac))
                .ml(px(-6.5))
                .w(px(13.0))
                .h(px(13.0))
                .rounded(px(6.5))
                .bg(c.text_primary)
                .border_2()
                .border_color(c.primary)
                .opacity(0.0)
                .group_hover(group_name, |s| s.opacity(1.0)),
        )
        .child(
            canvas(
                move |bounds, _, _| {
                    bounds_cell.set(bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
}

/// Exact `SongItem` from `components/song_list.slint`: 58px row, 46px cover, index→play/eq icon,
/// hover `play-next` and `queue-add` action buttons, duration on the right.
#[allow(clippy::too_many_arguments)]
pub fn song_row(
    id: (&'static str, usize),
    number: usize,
    song: &Song,
    thumb: Option<Arc<RenderImage>>,
    is_current: bool,
    c: Colors,
    on_play: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_play_next: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_add_queue: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    on_menu: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let group: SharedString = format!("sr-{}-{}", id.0, id.1).into();
    let bg = if is_current { c.primary_softer } else { transparent() };
    let on_menu = Rc::new(on_menu);
    let on_menu_rclick = on_menu.clone();

    div()
        .w_full()
        .px(px(16.0))
        .child(
            div()
                .id(id)
                .w_full()
                .group(group.clone())
                .h(px(58.0))
                .px(px(12.0))
                .rounded(px(10.0))
                .bg(bg)
                .flex()
                .items_center()
                .gap(px(14.0))
                .cursor_pointer()
                .hover(move |s| {
                    if is_current {
                        s.bg(c.primary_soft)
                    } else {
                        s.bg(c.surface_subtle)
                    }
                })
                .on_mouse_down(MouseButton::Left, on_play)
                .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
                    cx.stop_propagation();
                    on_menu_rclick(ev, window, cx);
                })
                // Left index / equalizer / hover-play
                .child(
                    div()
                        .w(px(26.0))
                        .flex()
                        .items_center()
                        .justify_end()
                        .flex_shrink_0()
                        .child(if is_current {
                            icon("equalizer", 18.0, c.primary).into_any_element()
                        } else {
                            div()
                                .relative()
                                .w(px(26.0))
                                .h(px(20.0))
                                .flex()
                                .items_center()
                                .justify_end()
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(c.text_muted)
                                        .group_hover(group.clone(), |s| s.opacity(0.0))
                                        .child(number.to_string()),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .items_center()
                                        .justify_end()
                                        .opacity(0.0)
                                        .group_hover(group.clone(), |s| s.opacity(1.0))
                                        .child(icon("play", 18.0, c.primary)),
                                )
                                .into_any_element()
                        }),
                )
                // Cover
                .child(cover_box(thumb, 46.0, 8.0, c))
                // Title & artist
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if is_current { c.primary } else { c.text_primary })
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(song.title.clone()),
                        )
                        .when(!artist_line(song).is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(c.text_secondary)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(artist_line(song)),
                            )
                        }),
                )
                // Hover queue buttons
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .flex_shrink_0()
                        .opacity(0.0)
                        .group_hover(group, |s| s.opacity(1.0))
                        .child(
                            div()
                                .id(SharedString::from(format!("pn-{}-{}", id.0, id.1)))
                                .w(px(32.0))
                                .h(px(32.0))
                                .rounded(px(16.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(move |s| s.bg(c.bg_hover))
                                .child(icon("play-next", 19.0, c.text_secondary))
                                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                    cx.stop_propagation();
                                    on_play_next(ev, window, cx);
                                }),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("qa-{}-{}", id.0, id.1)))
                                .w(px(32.0))
                                .h(px(32.0))
                                .rounded(px(16.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(move |s| s.bg(c.bg_hover))
                                .child(icon("queue-add", 19.0, c.text_secondary))
                                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                    cx.stop_propagation();
                                    on_add_queue(ev, window, cx);
                                }),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("qm-{}-{}", id.0, id.1)))
                                .w(px(32.0))
                                .h(px(32.0))
                                .rounded(px(16.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(move |s| s.bg(c.bg_hover))
                                .child(icon("more", 19.0, c.text_secondary))
                                .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                    cx.stop_propagation();
                                    on_menu(ev, window, cx);
                                }),
                        ),
                )
                // Duration
                .child(
                    div()
                        .w(px(46.0))
                        .flex()
                        .justify_end()
                        .flex_shrink_0()
                        .text_size(px(13.0))
                        .text_color(if is_current { c.primary } else { c.text_muted })
                        .child(if song.duration_ms > 0 { format_ms(song.duration_ms) } else { String::new() }),
                ),
        )
        .into_any_element()
}

/// Exact `SectionTitle` from `screens/home.slint`.
pub fn section_title(
    title: impl Into<SharedString>,
    action: Option<(&'static str, &'static str)>,
    c: Colors,
    on_action: Option<Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>>,
) -> Div {
    let mut row = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(22.0))
                .font_weight(FontWeight::BOLD)
                .text_color(c.text_primary)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(title.into()),
        );

    if let (Some((id, label)), Some(cb)) = (action, on_action) {
        row = row.child(
            div()
                .id(id)
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(2.0))
                .pl(px(12.0))
                .pr(px(8.0))
                .py(px(5.0))
                .rounded(px(16.0))
                .bg(c.primary_softer)
                .cursor_pointer()
                .hover(move |s| s.bg(c.primary_soft))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.primary)
                        .child(label),
                )
                .child(icon("chevron-right", 16.0, c.primary))
                .on_mouse_down(MouseButton::Left, move |ev, w, cx| cb(ev, w, cx)),
        );
    }

    row
}

/// Exact `Switch` from `screens/settings.slint`.
pub fn toggle_switch(
    id: impl Into<ElementId>,
    on: bool,
    c: Colors,
    on_toggle: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(44.0))
        .h(px(24.0))
        .p(px(2.0))
        .rounded(px(12.0))
        .bg(if on { c.primary } else { c.bg_hover })
        .border_1()
        .border_color(if on { c.primary } else { c.border_default })
        .flex()
        .items_center()
        .justify_end()
        .when(!on, |el| el.justify_start())
        .cursor_pointer()
        .child(
            div()
                .w(px(18.0))
                .h(px(18.0))
                .rounded(px(9.0))
                .bg(if on { c.bg_primary } else { c.text_secondary }),
        )
        .on_mouse_down(MouseButton::Left, on_toggle)
}

/// Exact `ThemeChip` from `screens/settings.slint`.
pub fn theme_chip(
    id: impl Into<ElementId>,
    label: &'static str,
    swatch: Background,
    active: bool,
    c: Colors,
    on_click: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(34.0))
        .px(px(12.0))
        .rounded(px(17.0))
        .border_1()
        .border_color(if active { c.primary } else { c.border_subtle })
        .bg(if active { c.primary } else { c.bg_elevated })
        .flex()
        .items_center()
        .gap(px(7.0))
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(c.bg_hover).border_color(c.border_default)
            }
        })
        .child(
            div()
                .w(px(10.0))
                .h(px(10.0))
                .rounded(px(5.0))
                .bg(swatch)
                .border_1()
                .border_color(if active {
                    with_alpha(c.bg_primary, 0.5)
                } else {
                    with_alpha(c.text_primary, 0.25)
                }),
        )
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(if active { FontWeight::BOLD } else { FontWeight::MEDIUM })
                .text_color(if active { c.bg_primary } else { c.text_secondary })
                .child(label),
        )
        .on_mouse_down(MouseButton::Left, on_click)
}

pub fn format_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    format!("{}:{:02}", total_secs / 60, total_secs % 60)
}

pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        let rem = s.len() - i;
        if i > 0 && rem % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// What a list shows instead of rows: loading, empty, or failed. With `retry` a Retry button sits
/// under the message (as in the Slint app's failed states).
pub fn status_message(
    id: &'static str,
    text: impl Into<SharedString>,
    c: Colors,
    retry: Option<Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>>,
) -> AnyElement {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(12.0))
        .child(div().max_w(px(520.0)).text_center().text_color(c.text_muted).child(text.into()))
        .when_some(retry, |el, cb| {
            el.child(
                div()
                    .id(id)
                    .px(px(18.0))
                    .py(px(7.0))
                    .rounded(px(18.0))
                    .bg(c.bg_elevated)
                    .text_size(px(13.0))
                    .text_color(c.text_primary)
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.bg_hover))
                    .child("Retry")
                    .on_mouse_down(MouseButton::Left, move |ev, w, cx| cb(ev, w, cx)),
            )
        })
        .into_any_element()
}
