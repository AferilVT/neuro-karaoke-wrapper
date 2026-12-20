//! "Report a bug": the website's form, for the desktop app. Reports go through the relay in
//! `nk_core::api::bug_report`; a build without one opens the GitHub issues page instead.
use crate::app::NeuroApp;
use crate::phase2_state::{ActiveInput, P2Msg};
use crate::theme::{with_alpha, Colors};
use crate::widgets::icon;
use crate::motion;
use gpui::prelude::FluentBuilder;
use gpui::*;
use nk_core::api::bug_report::{self, BugReport, AREAS, MAX_DESCRIPTION};
use nk_core::NkError;
use std::time::{Duration, Instant};

/// Keeps a stuck button or an impatient user from flooding the channel.
const COOLDOWN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct BugForm {
    pub open: bool,
    pub area: usize,
    pub description: String,
    pub contact: String,
    sending: bool,
    error: Option<String>,
    last_sent: Option<Instant>,
    pub scroll: ScrollHandle,
}

impl BugForm {
    /// Why the report can't be sent right now; None when it can.
    fn blocked(&self, now: Instant) -> Option<String> {
        if self.description.trim().is_empty() {
            return Some("Describe the bug first.".to_owned());
        }
        let wait = COOLDOWN.checked_sub(now.duration_since(self.last_sent?))?;
        (!wait.is_zero()).then(|| format!("You just sent a report. Try again in {} s.", wait.as_secs().max(1)))
    }

    fn finished(&mut self, res: &Result<(), NkError>, now: Instant) {
        self.sending = false;
        match res {
            Ok(()) => {
                self.open = false;
                self.description.clear();
                self.error = None;
                self.last_sent = Some(now);
            }
            // What was typed stays, so it can be sent again.
            Err(e) => self.error = Some(bug_report::failure_text(e).to_owned()),
        }
    }
}

impl NeuroApp {
    pub fn open_bug_report(&mut self) {
        if bug_report::relay().is_none() {
            if webbrowser::open(bug_report::ISSUES_URL).is_err() {
                self.show_toast("Couldn't open the browser");
            }
            return;
        }
        self.p2.bug.open = true;
        self.p2.bug.error = None;
        self.p2.active_input = ActiveInput::BugDescription;
    }

    pub fn close_bug_report(&mut self) {
        self.p2.bug.open = false;
        if matches!(self.p2.active_input, ActiveInput::BugDescription | ActiveInput::BugContact) {
            self.p2.active_input = ActiveInput::None;
        }
    }

    pub fn send_bug_report(&mut self) {
        let Some(url) = bug_report::relay() else { return };
        if self.p2.bug.sending {
            return;
        }
        if let Some(why) = self.p2.bug.blocked(Instant::now()) {
            self.p2.bug.error = Some(why);
            return;
        }
        self.p2.bug.sending = true;
        self.p2.bug.error = None;
        let report = BugReport {
            area: AREAS[self.p2.bug.area].to_owned(),
            description: self.p2.bug.description.clone(),
            contact: self.p2.bug.contact.clone(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            system: bug_report::system_info(),
        };
        let client = self.client.clone();
        let tx = self.p2.tx.clone();
        let _ = std::thread::Builder::new().name("nk-gpui-bug".into()).spawn(move || {
            let _ = tx.send(P2Msg::BugReportSent(bug_report::send(&client, url, &report)));
        });
    }

    pub fn on_bug_report_sent(&mut self, res: Result<(), NkError>) {
        self.p2.bug.finished(&res, Instant::now());
        if res.is_ok() {
            self.close_bug_report();
            self.show_toast("Report sent. Thank you!");
        }
    }
}

fn caret(text: &str, focused: bool, hint: &str) -> String {
    match (text.is_empty(), focused) {
        (true, false) => hint.to_owned(),
        (_, true) => format!("{text}|"),
        _ => text.to_owned(),
    }
}

pub fn render_bug_report(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let form = &app.p2.bug;
    let desc_f = app.p2.active_input == ActiveInput::BugDescription;
    let contact_f = app.p2.active_input == ActiveInput::BugContact;
    let ready = !form.sending && !form.description.trim().is_empty();
    let label = |text: &'static str| div().text_size(px(12.0)).text_color(c.text_secondary).child(text);
    app.corners.round_bottom(div())
        .id("bug-bg")
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(0x00000088))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id("bug-card")
                .w(px(520.0))
                .rounded(px(16.0))
                .bg(c.bg_secondary)
                .border_1()
                .border_color(c.border_default)
                .p(px(22.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(icon("bug", 24.0, c.primary))
                        .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Report a Bug")),
                )
                .child(label("Where did the bug occur?"))
                .child(div().flex().flex_wrap().gap(px(6.0)).children(AREAS.iter().enumerate().map(|(i, name)| {
                    let on = i == form.area;
                    div()
                        .id(("bug-area", i))
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(14.0))
                        .bg(if on { c.primary_soft } else { c.bg_elevated })
                        .border_1()
                        .border_color(if on { c.primary } else { c.border_subtle })
                        .text_size(px(12.5))
                        .text_color(if on { c.primary } else { c.text_secondary })
                        .cursor_pointer()
                        .child(*name)
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                            this.p2.bug.area = i;
                            cx.notify();
                        }))
                })))
                .child(label("Description *"))
                .child(
                    div()
                        .id("bug-desc")
                        .h(px(150.0))
                        .w_full()
                        .p(px(12.0))
                        .rounded(px(10.0))
                        .bg(c.bg_elevated)
                        .border_1()
                        .border_color(if desc_f { c.primary } else { c.border_subtle })
                        .overflow_y_scroll()
                        .track_scroll(&form.scroll)
                        .text_size(px(14.0))
                        .text_color(if form.description.is_empty() { c.text_muted } else { c.text_primary })
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.p2.active_input = ActiveInput::BugDescription;
                            cx.notify();
                        }))
                        .child(div().w_full().child(caret(&form.description, desc_f, "What happened, and what did you do just before?"))),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .text_size(px(11.5))
                        .text_color(c.text_muted)
                        .child(format!("{} / {MAX_DESCRIPTION}", form.description.chars().count())),
                )
                .child(label("Your Discord name (optional, so we can ask about it)"))
                .child(
                    div()
                        .id("bug-contact")
                        .h(px(38.0))
                        .px(px(12.0))
                        .rounded(px(10.0))
                        .bg(c.bg_elevated)
                        .border_1()
                        .border_color(if contact_f { c.primary } else { c.border_subtle })
                        .flex()
                        .items_center()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(14.0))
                        .text_color(if form.contact.is_empty() { c.text_muted } else { c.text_primary })
                        .cursor_text()
                        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.p2.active_input = ActiveInput::BugContact;
                            cx.notify();
                        }))
                        .child(caret(&form.contact, contact_f, "Leave empty to stay anonymous")),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(c.text_muted)
                        .child("Your app version and operating system are sent too. For screenshots or videos, message @aferil. on Discord."),
                )
                .when_some(form.error.clone(), |el, e| {
                    el.child(div().text_size(px(12.5)).text_color(rgb(0xEF4444)).child(e))
                })
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("bug-cancel")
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
                                    this.close_bug_report();
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("bug-send")
                                .px(px(16.0))
                                .py(px(7.0))
                                .rounded(px(10.0))
                                .bg(if ready { c.primary } else { with_alpha(c.primary, 0.4) })
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.bg_primary)
                                .when(ready, |el| el.cursor_pointer())
                                .child(if form.sending { "Sending…" } else { "Submit Report" })
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.send_bug_report();
                                    cx.notify();
                                })),
                        ),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::{BugForm, COOLDOWN};
    use nk_core::NkError;
    use std::time::{Duration, Instant};

    #[test]
    fn an_empty_report_is_blocked() {
        let form = BugForm { description: " \n ".into(), ..Default::default() };
        assert_eq!(form.blocked(Instant::now()).as_deref(), Some("Describe the bug first."));
    }

    #[test]
    fn a_failed_report_keeps_the_text_and_can_be_retried() {
        let now = Instant::now();
        let mut form = BugForm { open: true, sending: true, description: "it broke".into(), ..Default::default() };
        form.finished(&Err(NkError::Network("x".into())), now);
        assert!(form.open && !form.sending && form.error.is_some());
        assert_eq!(form.description, "it broke");
        assert_eq!(form.blocked(now), None);
    }

    #[test]
    fn a_sent_report_clears_the_form_and_starts_the_cooldown() {
        let now = Instant::now();
        let mut form = BugForm { open: true, sending: true, description: "it broke".into(), ..Default::default() };
        form.finished(&Ok(()), now);
        assert!(!form.open && form.description.is_empty());
        form.description = "again".into();
        assert!(form.blocked(now + Duration::from_secs(5)).is_some());
        assert_eq!(form.blocked(now + COOLDOWN), None);
    }
}
