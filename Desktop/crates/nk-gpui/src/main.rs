#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod assets;
mod bug_report;
mod chrome;
mod covers;
mod media_os;
mod motion;
mod panels;
mod phase2_screens;
mod chat;
mod listen;
mod phase2_state;
mod profile;
mod quiz;
mod screens;
mod song_features;
mod theme;
mod tray;
mod widgets;
mod window_frame;

use app::{NeuroApp, Screen, SidebarTipAnchor};
use assets::{NkAssets, ROBOTO_FONT};
use chrome::{render_player_bar, render_sidebar, render_title_bar, PANEL_GAP, PLAYER_HEIGHT, SIDEBAR_COLLAPSED, SIDEBAR_WIDTH};
use gpui::prelude::FluentBuilder;
use gpui::*;
use panels::{render_queue_panel, render_sleep_menu, render_sound_panel};
use phase2_screens::render_chat_panel;
use phase2_state::ActiveInput;
use screens::render_screen;
use song_features::{render_song_menu, render_toast};
use theme::with_alpha;
use widgets::icon;
use std::borrow::Cow;
use std::time::Instant;

impl Render for NeuroApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.dpi_scale = window.scale_factor().clamp(1.0, 2.5);
        self.corners = window_frame::Corners::of(window);
        let corners = self.corners;
        let c = self.colors();
        let chrome_hidden = self.screen == Screen::NowPlaying && self.np_fullscreen;

        let title_bar = if !chrome_hidden {
            Some(render_title_bar(self, c, window).into_any_element())
        } else {
            None
        };
        let sidebar = if !chrome_hidden {
            let bar = render_sidebar(self, c, cx).into_any_element();
            let (from, to) = if self.sidebar_collapsed { (SIDEBAR_WIDTH, SIDEBAR_COLLAPSED) } else { (SIDEBAR_COLLAPSED, SIDEBAR_WIDTH) };
            Some(match motion::sidebar_width(self.sidebar_moved, from, to) {
                None => bar,
                Some(w) => {
                    window.request_animation_frame();
                    let frame = div().w(px(w)).h_full().flex_shrink_0().overflow_hidden().rounded(px(14.0)).bg(c.bg_primary);
                    frame.child(bar).into_any_element()
                }
            })
        } else {
            None
        };
        let page = render_screen(self, c, window, cx);
        let player_bar = if !chrome_hidden {
            Some(render_player_bar(self, c, cx).into_any_element())
        } else {
            None
        };
        let queue_drawer = if self.queue_open && !chrome_hidden {
            Some(render_queue_panel(self, c, cx).into_any_element())
        } else {
            None
        };
        let chat_drawer = if self.p2.chat_open && !chrome_hidden && !self.queue_open {
            Some(render_chat_panel(self, c, cx).into_any_element())
        } else {
            None
        };
        let sound_modal = if self.sound_open {
            Some(render_sound_panel(self, c, cx).into_any_element())
        } else {
            None
        };
        let sleep_menu = if self.sleep_open {
            Some(render_sleep_menu(self, c, cx).into_any_element())
        } else {
            None
        };
        let show_chat_fab = !chrome_hidden
            && !self.p2.chat_open
            && !self.queue_open
            && !(self.screen == Screen::ListenAlong && self.p2.listen_room.is_some() && self.p2.listen_viewing_room);
        let chat_fab = if show_chat_fab {
            Some(
                div()
                    .id("radio-chat-fab")
                    .absolute()
                    .right(px(22.0))
                    .bottom(px(PLAYER_HEIGHT + PANEL_GAP * 2.0 + 16.0))
                    .w(px(50.0))
                    .h(px(50.0))
                    .rounded(px(25.0))
                    .bg(linear_gradient(
                        135.0,
                        linear_color_stop(c.primary, 0.0),
                        linear_color_stop(c.accent, 1.0),
                    ))
                    .border_2()
                    .border_color(with_alpha(c.text_primary, 0.25))
                    .shadow(vec![BoxShadow {
                        color: with_alpha(c.primary, 0.35),
                        offset: point(px(0.0), px(4.0)),
                        blur_radius: px(12.0),
                        spread_radius: px(0.0),
                    }])
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .active(motion::pressed)
                    .hover(move |s| {
                        s.bg(linear_gradient(
                            135.0,
                            linear_color_stop(c.primary_light, 0.0),
                            linear_color_stop(c.accent, 1.0),
                        ))
                    })
                    .child(icon("chat", 23.0, c.bg_primary))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.chat_toggle();
                        cx.notify();
                    }))
                    .into_any_element(),
            )
        } else {
            None
        };

        let sidebar_tip = if self.sidebar_collapsed && !chrome_hidden {
            self.sidebar_hover_tip.as_ref().map(|(label, anchor)| {
                let mut pill = div()
                    .absolute()
                    .left(px(SIDEBAR_COLLAPSED + PANEL_GAP * 2.0))
                    .h(px(30.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .bg(c.bg_elevated)
                    .border_1()
                    .border_color(c.border_default)
                    .shadow(vec![BoxShadow {
                        color: rgba(0x00000070).into(),
                        offset: point(px(0.0), px(4.0)),
                        blur_radius: px(10.0),
                        spread_radius: px(0.0),
                    }])
                    .flex()
                    .items_center()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.text_primary)
                    .whitespace_nowrap()
                    .child(label.clone());
                pill = match *anchor {
                    SidebarTipAnchor::Top(y) => pill.top(px(y)),
                    SidebarTipAnchor::Bottom(b) => pill.bottom(px(b)),
                };
                pill.into_any_element()
            })
        } else {
            None
        };

        let user_menu = if self.p2.user_menu_open && !chrome_hidden {
            let x_pos = if self.sidebar_collapsed {
                SIDEBAR_COLLAPSED + PANEL_GAP * 2.0
            } else {
                PANEL_GAP + 14.0
            };
            let b_pos = if self.sidebar_collapsed {
                PLAYER_HEIGHT + PANEL_GAP * 2.0 + 48.0
            } else {
                PLAYER_HEIGHT + PANEL_GAP * 2.0 + 104.0
            };
            Some(
                div()
                    .id("user-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.p2.user_menu_open = false;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .id("user-menu-popover")
                            .absolute()
                            .left(px(x_pos))
                            .bottom(px(b_pos))
                            .w(px(SIDEBAR_WIDTH - 28.0))
                            .p(px(6.0))
                            .rounded(px(12.0))
                            .bg(c.bg_elevated)
                            .border_1()
                            .border_color(c.border_default)
                            .shadow(vec![BoxShadow {
                                color: rgba(0x00000080).into(),
                                offset: point(px(0.0), px(6.0)),
                                blur_radius: px(14.0),
                                spread_radius: px(0.0),
                            }])
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .id("um-profile")
                                    .h(px(38.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(12.0))
                                    .cursor_pointer()
                                    .active(motion::pressed)
                                    .hover(move |s| s.bg(c.bg_hover))
                                    .child(icon("person", 18.0, c.text_secondary))
                                    .child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(c.text_primary).child("Profile"))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                                        this.p2.user_menu_open = false;
                                        this.navigate(Screen::Profile, window);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id("um-signout")
                                    .h(px(38.0))
                                    .px(px(12.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .gap(px(12.0))
                                    .cursor_pointer()
                                    .active(motion::pressed)
                                    .hover(move |s| s.bg(c.bg_hover))
                                    .child(icon("logout", 18.0, c.text_secondary))
                                    .child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(c.text_primary).child("Sign Out"))
                                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                                        this.p2.user_menu_open = false;
                                        this.sign_out();
                                        this.navigate(Screen::Home, window);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        let bug_modal = self.p2.bug.open.then(|| crate::bug_report::render_bug_report(self, c, cx).into_any_element());

        let leave_room_modal = self.p2.listen_confirm.as_ref().map(|confirm| {
            let (title, text, label) = confirm.texts();
            corners.round_bottom(div())
                .id("la-confirm-bg")
                .absolute()
                .inset_0()
                .bg(rgba(0x00000088))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.p2.listen_confirm = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("la-confirm-card")
                        .w(px(400.0))
                        .rounded(px(16.0))
                        .bg(c.bg_secondary)
                        .border_1()
                        .border_color(c.border_default)
                        .p(px(22.0))
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(title))
                        .child(div().text_size(px(13.0)).text_color(c.text_secondary).child(text))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("la-confirm-no")
                                        .px(px(14.0))
                                        .py(px(7.0))
                                        .rounded(px(10.0))
                                        .bg(c.bg_elevated)
                                        .text_size(px(13.0))
                                        .text_color(c.text_secondary)
                                        .cursor_pointer()
                                        .active(motion::pressed)
                                        .hover(move |s| s.bg(c.bg_hover))
                                        .child("Cancel")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.p2.listen_confirm = None;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id("la-confirm-yes")
                                        .px(px(16.0))
                                        .py(px(7.0))
                                        .rounded(px(10.0))
                                        .bg(rgb(0xEF4444))
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xFFFFFF))
                                        .cursor_pointer()
                                        .child(label)
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.listen_confirm_yes();
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .into_any_element()
        });

        // Floating Update Available banner OR First-run Install Offer banner (matching app.slint)
        let offer_banner = if !chrome_hidden {
            if let Some(offer) = self.p2.update.offer() {
                let busy = offer.busy;
                let detail = offer.detail;
                let btn_lbl = offer.button;
                Some(
                    div()
                        .id("update-offer-banner")
                        .absolute()
                        .right(px(84.0))
                        .bottom(px(PLAYER_HEIGHT + PANEL_GAP * 2.0 + 16.0))
                        .w(px(360.0))
                        .p(px(14.0))
                        .rounded(px(14.0))
                        .bg(c.bg_elevated)
                        .border_1()
                        .border_color(c.border_accent)
                        .shadow(vec![BoxShadow {
                            color: rgba(0x00000080).into(),
                            offset: point(px(0.0), px(6.0)),
                            blur_radius: px(16.0),
                            spread_radius: px(0.0),
                        }])
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.text_primary)
                                        .child(offer.title),
                                )
                                .child(div().text_size(px(12.0)).text_color(c.text_secondary).child(detail)),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(8.0))
                                .when(!busy, |el| {
                                    el.child(
                                        div()
                                            .id("upd-ban-later")
                                            .px(px(12.0))
                                            .py(px(6.0))
                                            .rounded(px(10.0))
                                            .bg(c.bg_secondary)
                                            .text_size(px(12.5))
                                            .text_color(c.text_secondary)
                                            .cursor_pointer()
                                            .active(motion::pressed)
                                            .hover(move |s| s.bg(c.bg_hover))
                                            .child("Later")
                                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                                this.update_later();
                                                cx.notify();
                                            })),
                                    )
                                })
                                .child(
                                    div()
                                        .id("upd-ban-go")
                                        .px(px(14.0))
                                        .py(px(6.0))
                                        .rounded(px(10.0))
                                        .bg(if busy { c.bg_secondary } else { c.primary })
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if busy { c.text_muted } else { c.bg_primary })
                                        .when(!busy, |b| b.cursor_pointer().hover(move |s| s.bg(c.primary_light)))
                                        .child(if busy { "Updating…" } else { btn_lbl })
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.update_accept();
                                            cx.notify();
                                        })),
                                ),
                        )
                        .into_any_element(),
                )
            } else if self.p2.install_offer {
                Some(
                    div()
                        .id("install-offer-banner")
                        .absolute()
                        .right(px(84.0))
                        .bottom(px(PLAYER_HEIGHT + PANEL_GAP * 2.0 + 16.0))
                        .w(px(370.0))
                        .p(px(14.0))
                        .rounded(px(14.0))
                        .bg(c.bg_elevated)
                        .border_1()
                        .border_color(c.border_default)
                        .shadow(vec![BoxShadow {
                            color: rgba(0x00000080).into(),
                            offset: point(px(0.0), px(6.0)),
                            blur_radius: px(16.0),
                            spread_radius: px(0.0),
                        }])
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.text_primary)
                                        .child("Install Neuro Karaoke Player?"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(c.text_secondary)
                                        .child("Adds Start menu and desktop shortcuts and enables automatic updates."),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("inst-ban-no")
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(10.0))
                                        .bg(c.bg_secondary)
                                        .text_size(px(12.5))
                                        .text_color(c.text_secondary)
                                        .cursor_pointer()
                                        .active(motion::pressed)
                                        .hover(move |s| s.bg(c.bg_hover))
                                        .child("Not now")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.install_dismiss();
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id("inst-ban-yes")
                                        .px(px(14.0))
                                        .py(px(6.0))
                                        .rounded(px(10.0))
                                        .bg(c.primary)
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.bg_primary)
                                        .cursor_pointer()
                                        .active(motion::pressed)
                                        .hover(move |s| s.bg(c.primary_light))
                                        .child("Install")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.install_now();
                                            cx.notify();
                                        })),
                                ),
                        )
                        .into_any_element(),
                )
            } else {
                None
            }
        } else {
            None
        };

        let song_menu = render_song_menu(self, c, window, cx);
        let toast = render_toast(self, c);
        // Each message pops in, also when it replaces another.
        let toast_id: SharedString = format!("in-toast-{}", self.toast.as_ref().map_or("", |(m, _)| m)).into();

        // Keep the custom TitleBar OUTSIDE any `.track_focus` / `.on_mouse_down` ancestor:
        // GPUI's `track_focus` calls `window.prevent_default()` on bubble mouse-down, which on
        // Windows eats `WM_NCLBUTTONDOWN` and blocks native drag + Min/Max/Close caption buttons.
        corners.round(div())
            .id("nk-gpui-root")
            .capture_any_mouse_down(cx.listener(|_, _, _, cx| {
                motion::set_held(true);
                cx.notify();
            }))
            .capture_any_mouse_up(cx.listener(|_, _, _, cx| {
                motion::set_held(false);
                cx.notify();
            }))
            .relative()
            .size_full()
            .font_family("Roboto")
            .bg(if chrome_hidden { c.bg_primary } else { c.bg_base })
            .text_color(c.text_primary)
            .flex()
            .flex_col()
            // Frameless custom TitleBar (36px transparent on bg-base)
            .when_some(title_bar, |el, tb| el.child(tb))
            // Main floating panels body (focus & keyboard shortcuts live here)
            .child(
                div()
                    .id("nk-gpui-body")
                    .track_focus(&self.root_focus)
                    .on_key_down(cx.listener(NeuroApp::handle_key_down))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        if this.p2.active_input != ActiveInput::None {
                            this.p2.active_input = ActiveInput::None;
                            cx.notify();
                        }
                    }))
                    .relative()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .px(px(if chrome_hidden { 0.0 } else { PANEL_GAP }))
                    .pb(px(if chrome_hidden { 0.0 } else { PANEL_GAP }))
                    .flex()
                    .flex_col()
                    .gap(px(if chrome_hidden { 0.0 } else { PANEL_GAP }))
                    // Middle row: Sidebar + Page panel (+ optional Queue drawer)
                    .child(
                        div()
                            .flex_1()
                            .w_full()
                            .min_h_0()
                            .flex()
                            .gap(px(if chrome_hidden { 0.0 } else { PANEL_GAP }))
                            .when_some(sidebar, |el, sb| el.child(sb))
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .h_full()
                                    .min_w_0()
                                    .bg(c.bg_primary)
                                    .rounded(px(if chrome_hidden { 0.0 } else { 14.0 }))
                                    .overflow_hidden()
                                    // Top 280px soft palette glow (matches app.slint)
                                    .child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .right_0()
                                            .h(px(280.0))
                                            .bg(c.page_glow()),
                                    )
                                    // Active page + optional right-docked Queue or Radio Chat drawer
                                    .child(
                                        div()
                                            .relative()
                                            .size_full()
                                            .flex()
                                            .child(motion::page(self.page_id(), div().flex_1().h_full().min_w_0().child(page)))
                                            .when_some(queue_drawer, |el, q| el.child(motion::drawer("in-queue", q)))
                                            .when_some(chat_drawer, |el, ch| el.child(motion::drawer("in-chat", ch))),
                                    ),
                            ),
                    )
                    // Bottom Player Bar (84px floating bg-primary panel)
                    .when_some(player_bar, |el, pb| el.child(pb))
                    // Floating overlays (keep TitleBar unobstructed)
                    .when_some(sidebar_tip, |el, tip| el.child(tip))
                    .when_some(user_menu, |el, um| el.child(motion::pop("in-user-menu", um)))
                    .when_some(offer_banner, |el, ob| el.child(motion::pop("in-offer", ob)))
                    .when_some(chat_fab, |el, fab| el.child(fab))
                    .when_some(toast, |el, t| el.child(motion::pop(toast_id, t)))
                    .when_some(sleep_menu, |el, sm| el.child(motion::pop("in-sleep", sm)))
                    .when_some(sound_modal, |el, snd| el.child(motion::dialog("in-sound", snd)))
                    .when_some(leave_room_modal, |el, lm| el.child(motion::dialog("in-leave", lm)))
                    .when_some(song_menu, |el, sm| el.child(motion::pop("in-song-menu", sm)))
                    .when_some(bug_modal, |el, bm| el.child(motion::dialog("in-bug", bm))),
            )
            .children(window_frame::render_frame(window, corners, c))
    }
}

fn main() {
    nk_logic::platform::tune_allocator();
    let start_time = Instant::now();
    let args: Vec<String> = std::env::args().collect();
    if nk_logic::install::wants_uninstall(&args) {
        nk_logic::install_flow::run_uninstall();
        return;
    }
    // Single-instance handover & `neurokaraoke://` deep-link forwarding (nk-logic install_flow).
    let launch_msg = nk_core::instance::message_for_args(&args);
    let suppress_single_instance = std::env::var_os("NK_GPUI_SCREEN").is_some();
    if !suppress_single_instance {
        if let Some(path) = nk_core::paths::instance_file() {
            if nk_logic::install_flow::hand_over(&path, &launch_msg) {
                return;
            }
        }
    }

    Application::new().with_assets(NkAssets).run(move |cx: &mut App| {
        let _ = cx.text_system().add_fonts(vec![Cow::Borrowed(ROBOTO_FONT)]);
        let bounds = Bounds::centered(None, size(px(1280.0), px(800.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(960.0), px(600.0))),
            titlebar: Some(TitlebarOptions {
                title: Some("Neuro Karaoke Player".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(12.0), px(12.0))),
            }),
            window_decorations: window_frame::wanted(),
            focus: true,
            show: true,
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            let entity = cx.new(|cx| NeuroApp::new(start_time, window, cx));
            entity.read(cx).root_focus.focus(window);
            let close_entity = entity.downgrade();
            window.on_window_should_close(cx, move |_window, cx| {
                let mut allow_close = true;
                let _ = close_entity.update(cx, |app, _cx| {
                    if app.should_hide_to_tray_on_close() {
                        app.hide_to_tray();
                        allow_close = false;
                    }
                });
                allow_close
            });
            entity
        })
        .expect("open Neuro Karaoke GPUI window");
    });
}
