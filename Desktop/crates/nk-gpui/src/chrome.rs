use crate::app::{NeuroApp, Screen, SidebarTipAnchor};
use crate::theme::{transparent, with_alpha, Colors};
use crate::widgets::{artist_line, cover_box, format_ms, gradient_bar, icon, icon_button};
use crate::motion;
use gpui::prelude::FluentBuilder;
use gpui::*;
use nk_audio::queue::RepeatMode;

pub const TITLE_HEIGHT: f32 = 36.0;
pub const PLAYER_HEIGHT: f32 = 84.0;
pub const SIDEBAR_WIDTH: f32 = 240.0;
pub const SIDEBAR_COLLAPSED: f32 = 72.0;
pub const PANEL_GAP: f32 = 8.0;

struct NavSpec {
    id: &'static str,
    label: &'static str,
    icon: &'static str,
    screen: Screen,
    section: Option<&'static str>,
}

const NAV_ITEMS: &[NavSpec] = &[
    NavSpec { id: "nav-home", label: "Home", icon: "home", screen: Screen::Home, section: None },
    NavSpec { id: "nav-search", label: "Search", icon: "search", screen: Screen::Search, section: None },
    NavSpec { id: "nav-library", label: "Library", icon: "library", screen: Screen::Library, section: None },
    NavSpec { id: "nav-setlists", label: "Setlists", icon: "album", screen: Screen::Setlists, section: Some("BROWSE") },
    NavSpec { id: "nav-artists", label: "Artists", icon: "person", screen: Screen::Artists, section: None },
    NavSpec { id: "nav-explore", label: "Explore", icon: "explore", screen: Screen::Explore, section: None },
    NavSpec { id: "nav-radio", label: "Radio", icon: "radio", screen: Screen::Radio, section: None },
    NavSpec { id: "nav-listen", label: "Listen Along", icon: "listen", screen: Screen::ListenAlong, section: Some("TOGETHER") },
    NavSpec { id: "nav-quiz", label: "Quiz", icon: "quiz", screen: Screen::Quiz, section: None },
    NavSpec { id: "nav-soundbites", label: "Soundbites", icon: "soundbites", screen: Screen::Soundbites, section: Some("MORE") },
    NavSpec { id: "nav-quotes", label: "Quotes", icon: "quote", screen: Screen::Quotes, section: None },
    NavSpec { id: "nav-videos", label: "Videos", icon: "videos", screen: Screen::Videos, section: None },
    NavSpec { id: "nav-stats", label: "Stats", icon: "stats", screen: Screen::Stats, section: None },
];

/// macOS puts its own close/minimize/zoom buttons on the left of our title bar; elsewhere we draw them.
fn draws_window_buttons(os: &str) -> bool {
    os != "macos"
}

/// Exact 1:1 port of `components/title_bar.slint`: 36px transparent bar on `bg-base`,
/// centered status text over the page area, draggable region, Windows caption buttons.
pub fn render_title_bar(app: &NeuroApp, c: Colors, window: &Window) -> impl IntoElement {
    let status = match app.now_song() {
        Some(s) => {
            let art = artist_line(s);
            if art.is_empty() { s.title.clone() } else { format!("{} — {art}", s.title) }
        }
        None => "NeuroKaraoke".to_owned(),
    };
    let maximized = window.is_maximized();
    let sidebar_w = if app.sidebar_collapsed { SIDEBAR_COLLAPSED } else { SIDEBAR_WIDTH };

    let caption_btn = |id: &'static str, glyph: &'static str, area: WindowControlArea, danger: bool| {
        let hover_bg = if danger { rgb(0xE81123).into() } else { with_alpha(c.bg_hover, 0.75) };
        let hover_fg: Hsla = if danger { rgb(0xFFFFFF).into() } else { c.text_primary };
        let grp: SharedString = format!("cap-{id}").into();
        let el = div()
            .id(id)
            .group(grp.clone())
            .w(px(36.0))
            .h_full()
            .rounded(px(12.0))
            .flex()
            .items_center()
            .justify_center()
            .window_control_area(area)
            .hover(move |s| s.bg(hover_bg))
            .child(
                svg()
                    .path(format!("icons/{glyph}.svg"))
                    .w(px(10.0))
                    .h(px(10.0))
                    .text_color(c.text_secondary)
                    .group_hover(grp, move |s| s.text_color(hover_fg)),
            );
        #[cfg(not(windows))]
        let el = el.cursor_pointer().on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            match area {
                WindowControlArea::Min => window.minimize_window(),
                WindowControlArea::Max => window.zoom_window(),
                WindowControlArea::Close => window.remove_window(),
                _ => {}
            }
        });
        el
    };

    let drag_region = div()
        .id("title-drag")
        .flex_1()
        .h_full()
        .pl(px(sidebar_w + PANEL_GAP * 2.0))
        .pr(px(16.0))
        .flex()
        .items_center()
        .justify_center()
        .window_control_area(WindowControlArea::Drag)
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c.text_muted)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(status),
        );
    #[cfg(not(windows))]
    let drag_region = drag_region.on_mouse_down(MouseButton::Left, |ev, window, _| {
        if ev.click_count >= 2 {
            window.zoom_window();
        } else {
            window.start_window_move();
        }
    });

    div()
        .id("title-bar")
        .w_full()
        .h(px(TITLE_HEIGHT))
        .flex()
        .items_center()
        .justify_between()
        .flex_shrink_0()
        // Draggable left + centered status region
        .child(drag_region)
        // Right-aligned Windows caption controls (PR #32 rounded padded buttons)
        .when(draws_window_buttons(std::env::consts::OS), |el| {
            el.child(
                div()
                    .h_full()
                    .p(px(4.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(caption_btn("win-min", "win-min", WindowControlArea::Min, false))
                    .child(caption_btn(
                        "win-max",
                        if maximized { "win-restore" } else { "win-max" },
                        WindowControlArea::Max,
                        false,
                    ))
                    .child(caption_btn("win-close", "win-close", WindowControlArea::Close, true)),
            )
        })
}

/// Exact 1:1 port of `components/sidebar.slint`: floating `bg-primary` rounded panel,
/// brand header + collapse toggle, grouped nav sections, bottom divider + Sign in + Settings.
pub fn render_sidebar(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let collapsed = app.sidebar_collapsed;
    let logo = app.logos.for_palette(app.theme_mode, app.current_singer());
    let current = app.screen;
    let signed_in = app.p2.signed_in();
    let user_name = app
        .p2
        .profile
        .as_ref()
        .map(|p| p.display_name.clone())
        .filter(|s| !s.is_empty())
        .or_else(|| app.p2.claims().map(|cl| cl.username.clone()))
        .unwrap_or_default();
    let user_level = app.p2.profile.as_ref().map_or(0, |p| p.level);
    let user_initials = app.p2.user_initials();
    let avatar_url = app
        .p2
        .profile
        .as_ref()
        .and_then(|p| p.avatar_url.clone())
        .or_else(|| app.p2.claims().map(|cl| cl.avatar_url()));
    let av_px = app.cover_px(36);
    let user_avatar = avatar_url.as_deref().and_then(|u| app.covers.get_or_request(u, av_px, false));

    let make_nav_row = |id: &'static str,
                        label: &'static str,
                        icon_name: &'static str,
                        active: bool,
                        on_click: Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>,
                        cx: &mut Context<NeuroApp>| {
        let fg = if active { c.primary } else { c.text_secondary };
        let bg = if active { c.primary_soft } else { transparent() };
        let grp: SharedString = format!("nr-{id}").into();

        div()
            .id(id)
            .group(grp.clone())
            // Shrinks in short windows so every entry still fits above Settings, like sidebar.slint.
            .flex_1()
            .min_h(px(26.0))
            .max_h(px(36.0))
            .rounded(px(10.0))
            .bg(bg)
            .px(px(if collapsed { 0.0 } else { 12.0 }))
            .flex()
            .items_center()
            .justify_center()
            .when(!collapsed, |el| el.justify_start().gap(px(14.0)))
            .cursor_pointer()
            .active(motion::pressed)
            .hover(move |s| if active { s } else { s.bg(c.surface_subtle) })
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                if !this.sidebar_collapsed {
                    return;
                }
                if *hovered {
                    // Rows stretch with the window, so the pill centres on the pointer's row.
                    let y = f32::from(window.mouse_position().y) - 15.0;
                    this.sidebar_hover_tip = Some((label.to_owned(), SidebarTipAnchor::Top(y)));
                    cx.notify();
                } else if this.sidebar_hover_tip.as_ref().is_some_and(|(l, _)| l == label) {
                    this.sidebar_hover_tip = None;
                    cx.notify();
                }
            }))
            .child(
                icon(icon_name, if collapsed { 19.0 } else { 18.0 }, fg)
                    .when(!active, |el| el.group_hover(grp.clone(), move |s| s.text_color(c.text_primary))),
            )
            .when(!collapsed, |el| {
                el.child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                        .text_color(fg)
                        .when(!active, |t| t.group_hover(grp, move |s| s.text_color(c.text_primary)))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(label),
                )
            })
            .on_mouse_down(MouseButton::Left, move |ev, w, cx| on_click(ev, w, cx))
    };

    // At least as tall as the scroll area, so rows and headings stretch toward their largest size;
    // below their smallest sizes the list scrolls.
    let mut nav_col = div().min_h(relative(1.0)).flex().flex_col().gap(px(2.0));
    for item in NAV_ITEMS {
        if let Some(sec) = item.section {
            if !collapsed {
                nav_col = nav_col.child(
                    div()
                        .flex_1()
                        .min_h(px(18.0))
                        .max_h(px(30.0))
                        .pl(px(12.0))
                        .pb(px(4.0))
                        .flex()
                        .items_end()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_muted)
                                .child(sec),
                        ),
                );
            } else {
                nav_col = nav_col.child(
                    div()
                        .h(px(13.0))
                        .flex_shrink_0()
                        .px(px(10.0))
                        .flex()
                        .items_center()
                        .child(div().w_full().h(px(1.0)).bg(c.border_subtle)),
                );
            }
        }
        let target = item.screen;
        let listener = Box::new(cx.listener(move |this, _, window, cx| {
            this.navigate(target, window);
            cx.notify();
        }));
        nav_col = nav_col.child(make_nav_row(item.id, item.label, item.icon, current == target, listener, cx));
    }

    div()
        .w(px(if collapsed { SIDEBAR_COLLAPSED } else { SIDEBAR_WIDTH }))
        .h_full()
        .bg(c.bg_primary)
        .rounded(px(14.0))
        .px(px(if collapsed { 10.0 } else { 12.0 }))
        .pt(px(8.0))
        .pb(px(10.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .flex_shrink_0()
        // Brand header
        .child(if !collapsed {
            div()
                .h(px(50.0))
                .pl(px(6.0))
                .pr(px(2.0))
                .pb(px(4.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    img(logo)
                        .w(px(32.0))
                        .h(px(32.0))
                        .object_fit(ObjectFit::Contain)
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(18.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c.primary)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child("NeuroKaraoke"),
                )
                .child(
                    div()
                        .id("sidebar-collapse-btn")
                        .w(px(30.0))
                        .h(px(30.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .active(motion::pressed)
                        .hover(move |s| s.bg(c.bg_hover))
                        .child(icon("sidebar-collapse", 18.0, c.text_muted))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.collapse_sidebar(true);
                            cx.notify();
                        })),
                )
                .into_any_element()
        } else {
            div()
                .pt(px(2.0))
                .pb(px(8.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("sidebar-logo-expand")
                        .w(px(36.0))
                        .h(px(36.0))
                        .rounded(px(10.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .active(motion::pressed)
                        .hover(move |s| s.bg(c.surface_subtle))
                        .child(img(logo).w(px(30.0)).h(px(30.0)).object_fit(ObjectFit::Contain))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.collapse_sidebar(false);
                            this.sidebar_hover_tip = None;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .id("sidebar-expand-btn")
                        .w(px(40.0))
                        .h(px(28.0))
                        .rounded(px(8.0))
                        .bg(c.surface_subtle)
                        .border_1()
                        .border_color(c.border_subtle)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .active(motion::pressed)
                        .hover(move |s| s.bg(c.bg_hover))
                        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                            if !this.sidebar_collapsed {
                                return;
                            }
                            if *hovered {
                                this.sidebar_hover_tip = Some(("Expand sidebar".to_owned(), SidebarTipAnchor::Top(54.0)));
                                cx.notify();
                            } else if this.sidebar_hover_tip.as_ref().is_some_and(|(l, _)| l == "Expand sidebar") {
                                this.sidebar_hover_tip = None;
                                cx.notify();
                            }
                        }))
                        .child(icon("sidebar-expand", 18.0, c.text_secondary))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.collapse_sidebar(false);
                            this.sidebar_hover_tip = None;
                            cx.notify();
                        })),
                )
                .into_any_element()
        })
        // Scrollable nav items
        .child(
            div()
                .id("sidebar-nav-scroll")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .child(nav_col),
        )
        // Divider
        .child(
            div()
                .h(px(9.0))
                .flex()
                .items_center()
                .child(div().w_full().h(px(1.0)).bg(c.border_subtle)),
        )
        // User chip (when signed in) OR Sign in row (matching sidebar.slint)
        .child(if signed_in {
            let tip_name = if user_name.is_empty() { "Profile".to_owned() } else { user_name.clone() };
            let menu_open = app.p2.user_menu_open;
            div()
                .id("sidebar-user-chip")
                .h(px(if collapsed { 46.0 } else { 50.0 }))
                .px(px(if collapsed { 0.0 } else { 8.0 }))
                .rounded(px(10.0))
                .bg(if current == Screen::Profile {
                    c.primary_soft
                } else if menu_open {
                    c.surface_subtle
                } else {
                    transparent()
                })
                .flex()
                .items_center()
                .justify_center()
                .when(!collapsed, |el| el.justify_start().gap(px(10.0)))
                .cursor_pointer()
                .active(motion::pressed)
                .hover(move |s| s.bg(c.surface_subtle))
                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                    if !this.sidebar_collapsed {
                        return;
                    }
                    if *hovered {
                        this.sidebar_hover_tip = Some((tip_name.clone(), SidebarTipAnchor::Bottom(PLAYER_HEIGHT + PANEL_GAP * 2.0 + 48.0)));
                        cx.notify();
                    } else if this.sidebar_hover_tip.as_ref().is_some_and(|(l, _)| l == &tip_name) {
                        this.sidebar_hover_tip = None;
                        cx.notify();
                    }
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.p2.user_menu_open = !this.p2.user_menu_open;
                    cx.notify();
                }))
                .child(
                    div()
                        .relative()
                        .w(px(38.0))
                        .h(px(38.0))
                        .flex_shrink_0()
                        .child(
                            div()
                                .w(px(36.0))
                                .h(px(36.0))
                                .p(px(2.0))
                                .rounded(px(18.0))
                                .bg(c.bar_fill())
                                .child(if let Some(av) = user_avatar {
                                    img(av)
                                        .w(px(32.0))
                                        .h(px(32.0))
                                        .rounded(px(16.0))
                                        .object_fit(ObjectFit::Cover)
                                        .into_any_element()
                                } else {
                                    div()
                                        .w(px(32.0))
                                        .h(px(32.0))
                                        .rounded(px(16.0))
                                        .bg(c.bg_elevated)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.text_primary)
                                        .child(user_initials)
                                        .into_any_element()
                                }),
                        )
                        .when(user_level > 0, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .right_0()
                                    .bottom_0()
                                    .px(px(4.0))
                                    .h(px(15.0))
                                    .rounded(px(7.5))
                                    .bg(c.primary)
                                    .border_1()
                                    .border_color(c.bg_primary)
                                    .flex()
                                    .items_center()
                                    .text_size(px(9.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c.bg_primary)
                                    .child(user_level.to_string()),
                            )
                        }),
                )
                .when(!collapsed, |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if current == Screen::Profile { c.primary } else { c.text_primary })
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(user_name),
                    )
                    .child(icon("chevron-right", 16.0, c.text_muted))
                })
                .into_any_element()
        } else {
            let listener = Box::new(cx.listener(|this, _, window, cx| {
                this.navigate(Screen::Library, window);
                cx.notify();
            }));
            // Fixed height: only the nav list above stretches.
            div()
                .h(px(30.0))
                .flex()
                .flex_col()
                .child(make_nav_row("nav-signin", "Sign in", "person", false, listener, cx))
                .into_any_element()
        })
        // Report a bug bottom row
        .child({
            let listener = Box::new(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.open_bug_report();
                cx.notify();
            }));
            div()
                .h(px(30.0))
                .flex()
                .flex_col()
                .child(make_nav_row("nav-bug", "Report a bug", "bug", false, listener, cx))
        })
        // Settings bottom row
        .child({
            let listener = Box::new(cx.listener(|this, _, window, cx| {
                this.navigate(Screen::Settings, window);
                cx.notify();
            }));
            div()
                .h(px(30.0))
                .flex()
                .flex_col()
                .child(make_nav_row("nav-settings", "Settings", "settings", current == Screen::Settings, listener, cx))
        })
}

/// Exact 1:1 port of `components/player_bar.slint`: 84px floating `bg-primary` panel,
/// left 28% track info, center transport + gradient seek bar, right 28% controls + volume.
pub fn render_player_bar(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let current = app.now_song().cloned();
    let has_song = current.is_some();
    let bar_px = app.cover_px(56);
    let cover = current
        .as_ref()
        .and_then(|s| s.cover_url.as_deref())
        .and_then(|u| app.covers.get_or_request(u, bar_px, false));

    let locked = app.live_radio();
    let shuffle = app.state.queue.shuffle();
    let repeat = app.state.queue.repeat();
    let progress = if app.duration_ms > 0 {
        (app.position_ms as f32 / app.duration_ms as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let sleep_left = app.sleep_left_label();
    let vol_icon = if app.volume <= 0.001 {
        "volume-mute"
    } else if app.volume < 0.4 {
        "volume-low"
    } else {
        "volume"
    };

    div()
        .w_full()
        .h(px(PLAYER_HEIGHT))
        .bg(c.bg_primary)
        .rounded(px(14.0))
        .pl(px(16.0))
        .pr(px(20.0))
        .flex()
        .items_center()
        .gap(px(16.0))
        .flex_shrink_0()
        // LEFT (28%): cover + title + artist
        .child(
            div()
                .w(relative(0.28))
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(
                    div()
                        .id("bar-cover")
                        .group("bar-cover-grp")
                        .relative()
                        .w(px(56.0))
                        .h(px(56.0))
                        .rounded(px(10.0))
                        .overflow_hidden()
                        .flex_shrink_0()
                        .when(has_song, |el| {
                            el.cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                                let next = if this.screen == Screen::NowPlaying {
                                    Screen::Home
                                } else {
                                    Screen::NowPlaying
                                };
                                this.navigate(next, window);
                                cx.notify();
                            }))
                        })
                        .child(cover_box(cover, 56.0, 10.0, c))
                        .when(has_song, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .rounded(px(10.0))
                                    .bg(rgba(0x00000055))
                                    .border_1()
                                    .border_color(c.primary)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .opacity(0.0)
                                    .group_hover("bar-cover-grp", |s| s.opacity(1.0))
                                    .child(icon("fullscreen", 22.0, rgb(0xFFFFFF).into())),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child({
                            let can_info = current.as_ref().and_then(|s| app.resolve_song_for_info(s)).is_some();
                            div()
                                .id("bar-title")
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c.text_primary)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .when(can_info, |el| {
                                    el.cursor_pointer()
                                        .hover(move |s| s.text_color(c.primary))
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.open_current_song_info();
                                            cx.notify();
                                        }))
                                })
                                .child(
                                    current
                                        .as_ref()
                                        .map(|s| s.title.clone())
                                        .unwrap_or_else(|| "Nothing playing".into()),
                                )
                        })
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(if app.playback_error.is_some() { c.accent } else { c.text_secondary })
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(if let Some(ref err) = app.playback_error {
                                    err.clone()
                                } else if app.buffering {
                                    "Buffering…".into()
                                } else {
                                    current.as_ref().map(artist_line).unwrap_or_default()
                                }),
                        ),
                ),
        )
        // CENTER: transport + progress
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(icon_button(
                            "pb-shuffle",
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
                            "pb-prev",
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
                        // 42px gradient circular Play/Pause button
                        .child(
                            div()
                                .id("pb-play")
                                .w(px(42.0))
                                .h(px(42.0))
                                .rounded(px(21.0))
                                .bg(c.play_btn_bg())
                                .border_1()
                                .border_color(with_alpha(c.text_primary, 0.2))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .active(motion::pressed)
                                .hover(move |s| s.bg(c.play_btn_hover_bg()))
                                .child(icon(if app.playing { "pause" } else { "play" }, 25.0, c.bg_primary))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.toggle_play_pause();
                                    cx.notify();
                                })),
                        )
                        .child(icon_button(
                            "pb-next",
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
                            "pb-repeat",
                            if repeat == RepeatMode::One { "repeat-one" } else { "repeat" },
                            19.0,
                            repeat != RepeatMode::Off && !locked,
                            !locked,
                            c,
                            cx.listener(|this, _, _, cx| {
                                this.cycle_repeat();
                                cx.notify();
                            }),
                        ))
                        .when(app.p2.signed_in(), |el| {
                            let fav_enabled = current.as_ref().and_then(|s| s.server_id.as_ref()).is_some();
                            let fav_on = current.as_ref().is_some_and(|s| app.p2.is_favorite(s));
                            el.child(icon_button(
                                "pb-fav",
                                if fav_on { "heart" } else { "heart-outline" },
                                19.0,
                                fav_on,
                                fav_enabled,
                                c,
                                cx.listener(|this, _, _, cx| {
                                    this.toggle_favorite_current();
                                    cx.notify();
                                }),
                            ))
                        }),
                )
                .child(if locked {
                    let live_lbl = app
                        .radio_state
                        .as_ref()
                        .map(|r| format!("{} listeners", r.listener_count))
                        .unwrap_or_else(|| "Radio".into());
                    div()
                        .h(px(18.0))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .px(px(8.0))
                                .h(px(18.0))
                                .rounded(px(9.0))
                                .bg(c.accent)
                                .flex()
                                .items_center()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.bg_primary)
                                .child("● LIVE"),
                        )
                        .child(div().text_size(px(13.0)).text_color(c.text_secondary).child(live_lbl))
                        .into_any_element()
                } else {
                    let entity = cx.entity().downgrade();
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .w(px(40.0))
                                .flex()
                                .justify_end()
                                .text_size(px(12.0))
                                .text_color(c.text_muted)
                                .child(format_ms(app.position_ms)),
                        )
                        .child(gradient_bar("pb-seek", progress, app.seek_bounds.clone(), c, move |frac, _, cx| {
                            let _ = entity.update(cx, |this, cx| {
                                if this.duration_ms > 0 {
                                    let target = (frac * this.duration_ms as f32).round() as u64;
                                    this.seek_to(target);
                                    cx.notify();
                                }
                            });
                        }))
                        .child(
                            div()
                                .w(px(40.0))
                                .text_size(px(12.0))
                                .text_color(c.text_muted)
                                .child(format_ms(app.duration_ms)),
                        )
                        .into_any_element()
                }),
        )
        // RIGHT (28%): Now Playing, Sleep, Queue, Equalizer, Volume
        .child({
            let entity = cx.entity().downgrade();
            div()
                .w(relative(0.28))
                .flex()
                .items_center()
                .justify_end()
                .gap(px(4.0))
                .child(icon_button(
                    "pb-np",
                    "fullscreen",
                    19.0,
                    app.screen == Screen::NowPlaying,
                    has_song,
                    c,
                    cx.listener(|this, _, window, cx| {
                        let next = if this.screen == Screen::NowPlaying {
                            Screen::Home
                        } else {
                            Screen::NowPlaying
                        };
                        this.navigate(next, window);
                        cx.notify();
                    }),
                ))
                .child(icon_button(
                    "pb-sleep",
                    "timer",
                    19.0,
                    !sleep_left.is_empty() || app.sleep_open,
                    true,
                    c,
                    cx.listener(|this, _, _, cx| {
                        this.sleep_open = !this.sleep_open;
                        this.sound_open = false;
                        cx.notify();
                    }),
                ))
                .when(!sleep_left.is_empty(), |el| {
                    el.child(
                        div()
                            .h(px(22.0))
                            .px(px(8.0))
                            .rounded(px(11.0))
                            .bg(c.primary_soft)
                            .border_1()
                            .border_color(with_alpha(c.primary, 0.35))
                            .flex()
                            .items_center()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.primary)
                            .child(sleep_left),
                    )
                })
                .child(icon_button(
                    "pb-queue",
                    "queue",
                    21.0,
                    app.queue_open,
                    true,
                    c,
                    cx.listener(|this, _, _, cx| {
                        this.queue_open = !this.queue_open;
                        cx.notify();
                    }),
                ))
                .child(icon_button(
                    "pb-sound",
                    "equalizer",
                    19.0,
                    app.eq_enabled || !app.effects.is_neutral() || app.sound_open,
                    true,
                    c,
                    cx.listener(|this, _, _, cx| {
                        this.sound_open = !this.sound_open;
                        this.sleep_open = false;
                        cx.notify();
                    }),
                ))
                .child(
                    div()
                        .id("pb-vol-icon")
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(px(14.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .active(motion::pressed)
                        .hover(move |s| s.bg(c.bg_hover))
                        .child(icon(
                            vol_icon,
                            19.0,
                            if app.volume <= 0.001 { c.text_muted } else { c.text_secondary },
                        ))
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.toggle_mute();
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .w(px(100.0))
                        .flex()
                        .items_center()
                        .child(gradient_bar("pb-vol", app.volume, app.volume_bounds.clone(), c, move |v, _, cx| {
                            let _ = entity.update(cx, |this, cx| {
                                this.set_volume(v);
                                cx.notify();
                            });
                        })),
                )
        })
}

#[cfg(test)]
mod tests {
    use super::draws_window_buttons;

    #[test]
    fn only_macos_brings_its_own_window_buttons() {
        assert!(draws_window_buttons("windows"));
        assert!(draws_window_buttons("linux"));
        assert!(!draws_window_buttons("macos"));
    }
}
