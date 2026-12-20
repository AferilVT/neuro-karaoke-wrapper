use crate::app::{NeuroApp, SoundTab};
use crate::phase2_state::ActiveInput;
use crate::theme::{transparent, with_alpha, Colors};
use crate::widgets::{artist_line, cover_box, format_ms, icon, icon_button, toggle_switch};
use crate::motion;
use gpui::prelude::FluentBuilder;
use gpui::*;
use nk_audio::dsp::PRESETS;
use nk_audio::effects::{EffectParams, MAX_PITCH, MAX_SPEED, MIN_SPEED};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

const BAND_LABELS: [&str; 10] = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

/// Exact 1:1 port of `components/queue_panel.slint`: 380px slide-over right panel on `bg-secondary`.
pub fn render_queue_panel(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let now = app.now_song().cloned();
    let q_px = app.cover_px(40);
    let now_cover = now
        .as_ref()
        .and_then(|s| s.cover_url.as_deref())
        .and_then(|u| app.covers.get_or_request(u, q_px, false));
    let up_count = app.state.queue_rows().len();

    div()
        .id("queue-panel")
        .w(px(380.0))
        .h_full()
        .bg(c.bg_secondary)
        .border_l_1()
        .border_color(c.border_default)
        .p(px(24.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        // Header
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(22.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c.text_primary)
                        .child("Queue"),
                )
                .child(icon_button(
                    "q-close",
                    "close",
                    20.0,
                    false,
                    true,
                    c,
                    cx.listener(|this, _, _, cx| {
                        this.queue_open = false;
                        cx.notify();
                    }),
                )),
        )
        // Now playing
        .child(
            div()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c.primary)
                .child("Now playing"),
        )
        .child(if let Some(song) = now {
            div()
                .h(px(58.0))
                .px(px(8.0))
                .rounded(px(10.0))
                .bg(c.primary_soft)
                .border_1()
                .border_color(with_alpha(c.primary, 0.28))
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(cover_box(now_cover, 40.0, 8.0, c))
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
                                .text_color(c.primary)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(song.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(c.text_secondary)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(artist_line(&song)),
                        ),
                )
                .into_any_element()
        } else {
            div()
                .text_size(px(14.0))
                .text_color(c.text_secondary)
                .child("Nothing is playing.")
                .into_any_element()
        })
        // Up next header + Clear
        .child(
            div()
                .pt(px(6.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.text_secondary)
                        .child(format!("Up next · {up_count}")),
                )
                .when(up_count > 0, |el| {
                    el.child(
                        div()
                            .id("q-clear")
                            .px(px(12.0))
                            .py(px(4.0))
                            .rounded(px(14.0))
                            .text_size(px(13.0))
                            .text_color(c.text_secondary)
                            .cursor_pointer()
                            .active(motion::pressed)
                            .hover(move |s| s.bg(c.bg_hover).text_color(c.text_primary))
                            .child("Clear")
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                this.state.queue.clear_upcoming();
                                cx.notify();
                            })),
                    )
                }),
        )
        // Up next list
        .child(if up_count == 0 {
            div()
                .text_size(px(14.0))
                .text_color(c.text_secondary)
                .child("Nothing queued. Hover a song in any list and pick Play next or Add to queue.")
                .into_any_element()
        } else {
            uniform_list(
                "queue-upcoming-list",
                up_count,
                cx.processor(move |this, range: Range<usize>, _window, cx| {
                    let up = this.state.queue_rows();
                    let n = up.len();
                    // Rows before `offset` are the queue's resume point, not movable.
                    let offset = n - this.state.queue.upcoming().len();
                    let mut rows = Vec::with_capacity(range.len());
                    for pos in range {
                        let Some(&item_idx) = up.get(pos) else { continue };
                        let Some(song) = this.state.queue.items().get(item_idx).cloned() else { continue };
                        let q_px = this.cover_px(40);
                        let thumb = song
                            .cover_url
                            .as_deref()
                            .and_then(|u| this.covers.get_or_request(u, q_px, false));
                        let grp: SharedString = format!("qi-{pos}").into();
                        let fixed = pos < offset;
                        let is_first = fixed || pos == offset;
                        let is_last = fixed || pos + 1 >= n;
                        let up_pos = pos.saturating_sub(offset);

                        rows.push(
                            div()
                                .id(("q-row", pos))
                                .w_full()
                                .group(grp.clone())
                                .h(px(56.0))
                                .px(px(8.0))
                                .rounded(px(8.0))
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(c.bg_hover))
                                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                    this.play_queued(item_idx);
                                    cx.notify();
                                }))
                                .child(cover_box(thumb, 40.0, 8.0, c))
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
                                                .child(song.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(c.text_secondary)
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis()
                                                .child(artist_line(&song)),
                                        ),
                                )
                                // Hover reorder / remove
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(2.0))
                                        .opacity(0.0)
                                        .group_hover(grp, |s| s.opacity(1.0))
                                        .child(
                                            div()
                                                .id(("q-up", pos))
                                                .w(px(26.0))
                                                .h(px(26.0))
                                                .rounded(px(13.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .when(!is_first, |el| {
                                                    el.hover(move |s| s.bg(c.bg_elevated)).on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            this.state.queue.move_upcoming(up_pos, up_pos - 1);
                                                            cx.notify();
                                                        }),
                                                    )
                                                })
                                                .child(icon(
                                                    "arrow-up",
                                                    17.0,
                                                    if is_first { c.text_muted } else { c.text_secondary },
                                                )),
                                        )
                                        .child(
                                            div()
                                                .id(("q-dn", pos))
                                                .w(px(26.0))
                                                .h(px(26.0))
                                                .rounded(px(13.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .when(!is_last, |el| {
                                                    el.hover(move |s| s.bg(c.bg_elevated)).on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _, _, cx| {
                                                            cx.stop_propagation();
                                                            this.state.queue.move_upcoming(up_pos, up_pos + 1);
                                                            cx.notify();
                                                        }),
                                                    )
                                                })
                                                .child(icon(
                                                    "arrow-down",
                                                    17.0,
                                                    if is_last { c.text_muted } else { c.text_secondary },
                                                )),
                                        )
                                        .child(
                                            div()
                                                .id(("q-rm", pos))
                                                .w(px(26.0))
                                                .h(px(26.0))
                                                .rounded(px(13.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .hover(move |s| s.bg(c.bg_elevated))
                                                .child(icon("close", 16.0, c.text_secondary))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        if !fixed {
                                                            this.state.queue.remove(item_idx);
                                                        }
                                                        cx.notify();
                                                    }),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(c.text_muted)
                                        .child(if song.duration_ms > 0 { format_ms(song.duration_ms) } else { String::new() }),
                                ),
                        );
                    }
                    rows
                }),
            )
            .track_scroll(app.queue_scroll.clone())
            .flex_1()
            .w_full()
            .into_any_element()
        })
}

/// Exact 1:1 port of `components/sound_panel.slint`: centered floating modal with
/// Equalizer (10 vertical dB sliders, presets, crossfade) + Effects (Bass, Speed, Pitch, Reverb).
pub fn render_sound_panel(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let tab = app.sound_tab;
    let eq_on = app.eq_enabled;
    let gains = app.eq_gains;
    let cf = app.crossfade_secs;
    let fx = app.effects;
    let entity = cx.entity().downgrade();

    let tab_btn = |id: &'static str, label: &'static str, t: SoundTab| {
        let active = tab == t;
        div()
            .id(id)
            .px(px(14.0))
            .py(px(6.0))
            .rounded(px(16.0))
            .bg(if active { c.primary_soft } else { transparent() })
            .border_1()
            .border_color(if active { c.border_accent } else { transparent() })
            .text_size(px(13.0))
            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
            .text_color(if active { c.primary } else { c.text_secondary })
            .cursor_pointer()
            .active(motion::pressed)
            .hover(move |s| if active { s } else { s.bg(c.bg_hover) })
            .child(label)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.sound_tab = t;
                cx.notify();
            }))
    };

    app.corners.round_bottom(div())
        .id("sound-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.sound_open = false;
            cx.notify();
        }))
        .child(
            div()
                .id("sound-dialog")
                .w(px(560.0))
                .rounded(px(16.0))
                .bg(c.bg_secondary)
                .border_1()
                .border_color(c.border_default)
                .p(px(24.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .text_size(px(20.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c.text_primary)
                                        .child("Sound"),
                                )
                                .child(tab_btn("snd-tab-eq", "Equalizer", SoundTab::Equalizer))
                                .child(tab_btn("snd-tab-fx", "Effects", SoundTab::Effects)),
                        )
                        .child(icon_button(
                            "snd-close",
                            "close",
                            20.0,
                            false,
                            true,
                            c,
                            cx.listener(|this, _, _, cx| {
                                this.sound_open = false;
                                cx.notify();
                            }),
                        )),
                )
                .child(if tab == SoundTab::Equalizer {
                    let cf_bounds = app.crossfade_bounds.clone();
                    let cf_entity = entity.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(16.0))
                        // Crossfade row
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c.text_primary)
                                                .child("Crossfade"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .text_color(c.text_secondary)
                                                .child(if cf == 0 { "Off".to_owned() } else { format!("{cf} s") }),
                                        ),
                                )
                                .child(horizontal_slider(
                                    "snd-cf",
                                    cf as f32 / 12.0,
                                    0.0,
                                    cf_bounds,
                                    c,
                                    move |frac, _, cx| {
                                        let _ = cf_entity.update(cx, |this, cx| {
                                            this.crossfade_secs = (frac * 12.0).round() as u8;
                                            this.save_settings();
                                            cx.notify();
                                        });
                                    },
                                )),
                        )
                        // Divider
                        .child(div().w_full().h(px(1.0)).bg(c.border_subtle))
                        // EQ enable + Reset
                        .child(
                            div()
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
                                                .text_size(px(14.0))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c.text_primary)
                                                .child("10-band Equalizer"),
                                        )
                                        .child(toggle_switch(
                                            "snd-eq-toggle",
                                            eq_on,
                                            c,
                                            cx.listener(|this, _, _, cx| {
                                                this.set_eq_enabled(!this.eq_enabled);
                                                cx.notify();
                                            }),
                                        )),
                                )
                                .child(
                                    div()
                                        .id("snd-eq-reset")
                                        .px(px(10.0))
                                        .py(px(4.0))
                                        .rounded(px(8.0))
                                        .bg(c.bg_elevated)
                                        .text_size(px(12.0))
                                        .text_color(c.text_secondary)
                                        .cursor_pointer()
                                        .active(motion::pressed)
                                        .hover(move |s| s.bg(c.bg_hover).text_color(c.text_primary))
                                        .child("Reset")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.reset_eq();
                                            cx.notify();
                                        })),
                                ),
                        )
                        // Presets row
                        .child(div().flex().flex_wrap().gap(px(6.0)).children(PRESETS.iter().enumerate().map(
                            |(idx, &(name, preset_gains))| {
                                let matched = eq_on && gains == preset_gains;
                                div()
                                    .id(("eq-preset", idx))
                                    .px(px(11.0))
                                    .py(px(4.0))
                                    .rounded(px(14.0))
                                    .bg(if matched { c.primary_soft } else { c.bg_elevated })
                                    .border_1()
                                    .border_color(if matched { c.border_accent } else { c.border_subtle })
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if matched { c.primary } else { c.text_secondary })
                                    .cursor_pointer()
                                    .active(motion::pressed)
                                    .hover(move |s| s.bg(c.bg_hover).text_color(c.text_primary))
                                    .child(name)
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                        this.apply_eq_preset(idx);
                                        cx.notify();
                                    }))
                            },
                        )))
                        // 10 vertical band sliders
                        .child(
                            div()
                                .w_full()
                                .h(px(184.0))
                                .pt(px(4.0))
                                .flex()
                                .justify_between()
                                .children((0..10).map(|band| {
                                    let val = gains[band];
                                    let norm = (val + 12.0) / 24.0;
                                    let knob_top = 1.0 - norm;
                                    let fill_top = knob_top.min(0.5);
                                    let fill_h = (knob_top - 0.5).abs();
                                    let b_cell = app.eq_bounds[band].clone();
                                    let b_down = b_cell.clone();
                                    let b_move = b_cell.clone();
                                    let ent_down = entity.clone();
                                    let ent_move = entity.clone();

                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(c.text_muted)
                                                .child(format!("{:+.0}", val)),
                                        )
                                        .child(
                                            div()
                                                .id(("eq-band", band))
                                                .relative()
                                                .w(px(32.0))
                                                .flex_1()
                                                .flex()
                                                .justify_center()
                                                .cursor_pointer()
                                                .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, _, cx| {
                                                    let b = b_down.get();
                                                    let h: f32 = b.size.height.into();
                                                    if h > 1.0 {
                                                        let rel: f32 = (ev.position.y - b.origin.y).into();
                                                        let v = (1.0 - (rel / h).clamp(0.0, 1.0)) * 24.0 - 12.0;
                                                        let _ = ent_down.update(cx, |this, cx| {
                                                            this.set_eq_band(band, v);
                                                            cx.notify();
                                                        });
                                                    }
                                                })
                                                .on_mouse_move(move |ev: &MouseMoveEvent, _, cx| {
                                                    if ev.pressed_button == Some(MouseButton::Left) {
                                                        let b = b_move.get();
                                                        let h: f32 = b.size.height.into();
                                                        if h > 1.0 {
                                                            let rel: f32 = (ev.position.y - b.origin.y).into();
                                                            let v = (1.0 - (rel / h).clamp(0.0, 1.0)) * 24.0 - 12.0;
                                                            let _ = ent_move.update(cx, |this, cx| {
                                                                this.set_eq_band(band, v);
                                                                cx.notify();
                                                            });
                                                        }
                                                    }
                                                })
                                                // Track + center-to-knob active fill
                                                .child(
                                                    div()
                                                        .relative()
                                                        .w(px(4.0))
                                                        .h_full()
                                                        .rounded(px(2.0))
                                                        .bg(c.bg_hover)
                                                        .child(
                                                            div()
                                                                .absolute()
                                                                .top(relative(fill_top))
                                                                .h(relative(fill_h))
                                                                .w_full()
                                                                .rounded(px(2.0))
                                                                .bg(if eq_on { c.primary } else { c.text_muted }),
                                                        ),
                                                )
                                                // Active knob
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .top(relative(knob_top))
                                                        .mt(px(-7.0))
                                                        .w(px(14.0))
                                                        .h(px(14.0))
                                                        .rounded(px(7.0))
                                                        .bg(if eq_on { c.text_primary } else { c.text_secondary })
                                                        .border_2()
                                                        .border_color(if eq_on { c.primary } else { c.text_muted }),
                                                )
                                                .child(
                                                    canvas(
                                                        move |bounds, _, _| {
                                                            b_cell.set(bounds);
                                                        },
                                                        |_, _, _, _| {},
                                                    )
                                                    .absolute()
                                                    .inset_0(),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(c.text_secondary)
                                                .child(BAND_LABELS[band]),
                                        )
                                })),
                        )
                        .into_any_element()
                } else {
                    let e1 = entity.clone();
                    let e2 = entity.clone();
                    let e3 = entity.clone();
                    let e4 = entity.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(16.0))
                        .child(effect_slider_row(
                            "fx-bass",
                            "Bass Boost",
                            format!("{}%", fx.bass.round() as i32),
                            fx.bass / 100.0,
                            0.0,
                            app.bass_bounds.clone(),
                            c,
                            move |frac, _, cx| {
                                let _ = e1.update(cx, |this, cx| {
                                    let mut p = this.effects;
                                    p.bass = (frac * 100.0).round();
                                    this.update_effects(p);
                                    cx.notify();
                                });
                            },
                        ))
                        .child(effect_slider_row(
                            "fx-speed",
                            "Playback Speed",
                            format!("{:.2}×", fx.speed),
                            (fx.speed - MIN_SPEED) / (MAX_SPEED - MIN_SPEED),
                            (1.0 - MIN_SPEED) / (MAX_SPEED - MIN_SPEED),
                            app.speed_bounds.clone(),
                            c,
                            move |frac, _, cx| {
                                let _ = e2.update(cx, |this, cx| {
                                    let mut p = this.effects;
                                    let raw = MIN_SPEED + frac * (MAX_SPEED - MIN_SPEED);
                                    p.speed = (raw * 20.0).round() / 20.0;
                                    this.update_effects(p);
                                    cx.notify();
                                });
                            },
                        ))
                        .child(effect_slider_row(
                            "fx-pitch",
                            "Pitch Shift",
                            format!("{:+} st", fx.pitch),
                            (fx.pitch + MAX_PITCH) as f32 / (2 * MAX_PITCH) as f32,
                            0.5,
                            app.pitch_bounds.clone(),
                            c,
                            move |frac, _, cx| {
                                let _ = e3.update(cx, |this, cx| {
                                    let mut p = this.effects;
                                    p.pitch = (frac * (2 * MAX_PITCH) as f32).round() as i32 - MAX_PITCH;
                                    this.update_effects(p);
                                    cx.notify();
                                });
                            },
                        ))
                        .child(effect_slider_row(
                            "fx-reverb",
                            "Reverb",
                            format!("{}%", fx.reverb.round() as i32),
                            fx.reverb / 100.0,
                            0.0,
                            app.reverb_bounds.clone(),
                            c,
                            move |frac, _, cx| {
                                let _ = e4.update(cx, |this, cx| {
                                    let mut p = this.effects;
                                    p.reverb = (frac * 100.0).round();
                                    this.update_effects(p);
                                    cx.notify();
                                });
                            },
                        ))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .child(
                                    div()
                                        .id("fx-reset")
                                        .px(px(12.0))
                                        .py(px(6.0))
                                        .rounded(px(8.0))
                                        .bg(c.bg_elevated)
                                        .text_size(px(13.0))
                                        .text_color(c.text_secondary)
                                        .cursor_pointer()
                                        .active(motion::pressed)
                                        .hover(move |s| s.bg(c.bg_hover).text_color(c.text_primary))
                                        .child("Reset effects")
                                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                            this.update_effects(EffectParams::default());
                                            cx.notify();
                                        })),
                                ),
                        )
                        .into_any_element()
                }),
        )
}

/// Exact 1:1 port of `components/sleep_menu.slint`: presets (5m..2h), custom minutes input, and Turn off.
pub fn render_sleep_menu(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let presets = [
        ("sleep-5", "5 minutes", 5u64),
        ("sleep-10", "10 minutes", 10),
        ("sleep-15", "15 minutes", 15),
        ("sleep-30", "30 minutes", 30),
        ("sleep-45", "45 minutes", 45),
        ("sleep-60", "1 hour", 60),
        ("sleep-120", "2 hours", 120),
    ];
    let active_left = app.sleep_left_label();
    let active_mins = app.sleep_minutes as u64;
    let custom_focused = app.p2.active_input == ActiveInput::SleepCustom;
    let custom_val = app.sleep_custom_input.clone();
    let custom_err = app.sleep_custom_error.clone();

    div()
        .id("sleep-overlay")
        .absolute()
        .inset_0()
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.sleep_open = false;
            if this.p2.active_input == ActiveInput::SleepCustom {
                this.p2.active_input = ActiveInput::None;
            }
            cx.notify();
        }))
        .child(
            div()
                .id("sleep-popover")
                .absolute()
                .right(px(160.0))
                .bottom(px(96.0))
                .w(px(236.0))
                .rounded(px(12.0))
                .bg(c.bg_elevated)
                .border_1()
                .border_color(c.border_default)
                .p(px(6.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // Header
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(8.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(icon("timer", 18.0, c.primary))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.text_primary)
                                .child(if active_left.is_empty() {
                                    "Sleep timer".to_owned()
                                } else {
                                    format!("Sleep timer · {active_left} left")
                                }),
                        ),
                )
                // Presets
                .children(presets.into_iter().map(|(id, label, mins)| {
                    let is_active = !active_left.is_empty() && active_mins == mins;
                    div()
                        .id(id)
                        .h(px(34.0))
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .text_size(px(13.0))
                        .font_weight(if is_active { FontWeight::BOLD } else { FontWeight::NORMAL })
                        .text_color(if is_active { c.primary } else { c.text_primary })
                        .cursor_pointer()
                        .active(motion::pressed)
                        .hover(move |s| s.bg(c.bg_hover))
                        .child(label)
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                            this.set_sleep_minutes(mins);
                            cx.notify();
                        }))
                }))
                // Divider
                .child(div().w_full().py(px(4.0)).child(div().w_full().h(px(1.0)).bg(c.bg_hover)))
                // Custom minutes input + Start button
                .child(
                    div()
                        .px(px(4.0))
                        .h(px(36.0))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("sleep-custom-input")
                                .flex_1()
                                .h_full()
                                .px(px(10.0))
                                .rounded(px(8.0))
                                .bg(c.bg_primary)
                                .border_1()
                                .border_color(if custom_focused { c.primary } else { transparent() })
                                .flex()
                                .items_center()
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.active_input = ActiveInput::SleepCustom;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w_full()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_size(px(13.0))
                                        .text_color(if custom_val.is_empty() { c.text_muted } else { c.text_primary })
                                        .child(if custom_val.is_empty() && !custom_focused {
                                            "Custom minutes".to_owned()
                                        } else if custom_focused {
                                            format!("{custom_val}|")
                                        } else {
                                            custom_val
                                        }),
                                ),
                        )
                        .child(
                            div()
                                .id("sleep-custom-start")
                                .w(px(56.0))
                                .h_full()
                                .rounded(px(8.0))
                                .bg(c.primary)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.bg_primary)
                                .cursor_pointer()
                                .active(motion::pressed)
                                .hover(move |s| s.bg(c.primary_light))
                                .child("Start")
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.submit_sleep_custom();
                                    cx.notify();
                                })),
                        ),
                )
                .when(!custom_err.is_empty(), |el| {
                    el.child(
                        div()
                            .px(px(10.0))
                            .py(px(2.0))
                            .text_size(px(12.0))
                            .text_color(c.accent)
                            .child(custom_err),
                    )
                })
                // Turn off
                .child(
                    div()
                        .id("sleep-off")
                        .h(px(34.0))
                        .px(px(12.0))
                        .rounded(px(8.0))
                        .flex()
                        .items_center()
                        .text_size(px(13.0))
                        .text_color(c.text_primary)
                        .cursor_pointer()
                        .active(motion::pressed)
                        .hover(move |s| s.bg(c.bg_hover))
                        .child("Turn off")
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            this.set_sleep_minutes(0);
                            cx.notify();
                        })),
                ),
        )
}

fn horizontal_slider(
    id: &'static str,
    frac: f32,
    origin: f32,
    bounds_cell: Rc<Cell<Bounds<Pixels>>>,
    c: Colors,
    on_pick: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let f = frac.clamp(0.0, 1.0);
    let o = origin.clamp(0.0, 1.0);
    let lo = f.min(o);
    let span = (f - o).abs();
    let read_down = bounds_cell.clone();
    let read_move = bounds_cell.clone();
    let on_pick = Rc::new(on_pick);
    let on_pick_move = on_pick.clone();

    div()
        .id(id)
        .relative()
        .w_full()
        .h(px(20.0))
        .flex()
        .items_center()
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
            let b = read_down.get();
            let w: f32 = b.size.width.into();
            if w > 1.0 {
                let rel: f32 = (ev.position.x - b.origin.x).into();
                on_pick((rel / w).clamp(0.0, 1.0), window, cx);
            }
        })
        .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
            if ev.pressed_button == Some(MouseButton::Left) {
                let b = read_move.get();
                let w: f32 = b.size.width.into();
                if w > 1.0 {
                    let rel: f32 = (ev.position.x - b.origin.x).into();
                    on_pick_move((rel / w).clamp(0.0, 1.0), window, cx);
                }
            }
        })
        .child(
            div()
                .relative()
                .w_full()
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(c.bg_hover)
                .child(
                    div()
                        .absolute()
                        .left(relative(lo))
                        .w(relative(span))
                        .h_full()
                        .rounded(px(2.0))
                        .bg(c.primary),
                ),
        )
        .child(
            div()
                .absolute()
                .left(relative(f))
                .ml(px(-7.0))
                .w(px(14.0))
                .h(px(14.0))
                .rounded(px(7.0))
                .bg(c.text_primary),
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

#[allow(clippy::too_many_arguments)]
fn effect_slider_row(
    id: &'static str,
    label: &'static str,
    shown: String,
    frac: f32,
    origin: f32,
    bounds_cell: Rc<Cell<Bounds<Pixels>>>,
    c: Colors,
    on_pick: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.text_primary)
                        .child(label),
                )
                .child(div().text_size(px(13.0)).text_color(c.text_secondary).child(shown)),
        )
        .child(horizontal_slider(id, frac, origin, bounds_cell, c, on_pick))
}
