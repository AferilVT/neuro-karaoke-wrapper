//! Self-update: the notice and the Settings section. The steps live in `nk_app::update_flow`.
use crate::app::{post, with_app, App};
use nk_app::update_flow::{self as flow, Accept};

pub struct UpdateState {
    pub flow: flow::UpdateState,
    timer: slint::Timer,
}

impl Default for UpdateState {
    fn default() -> Self {
        Self { flow: flow::UpdateState::default(), timer: slint::Timer::default() }
    }
}

/// Screenshot runs stay off the network unless they bring their own release list.
fn automatic_checks_allowed() -> bool {
    #[cfg(feature = "shots")]
    if std::env::var_os("NK_SHOT").is_some() {
        return std::env::var_os("NK_UPDATE_FEED").is_some();
    }
    true
}

impl App {
    /// Startup: clear an earlier update's leftovers and schedule the checks.
    pub fn update_start(&mut self) {
        self.update.flow.start();
        self.update_render();
        if !automatic_checks_allowed() {
            return;
        }
        slint::Timer::single_shot(flow::FIRST_CHECK_AFTER, || with_app(|a| a.update_auto_check()));
        self.update.timer.start(slint::TimerMode::Repeated, flow::CHECK_EVERY, || with_app(|a| a.update_auto_check()));
    }

    fn update_auto_check(&mut self) {
        if self.settings.auto_update_check {
            self.update_check(false);
        }
    }

    /// `manual` (the Settings button) reports what happened; automatic checks stay quiet.
    pub fn update_check(&mut self, manual: bool) {
        let Some(install) = self.update.flow.begin_check(manual) else { return };
        self.update_render();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let result = flow::find(&client, &install);
            post(move |app| {
                app.update.flow.checked(manual, result);
                app.update_render();
            });
        });
    }

    /// "Update now" (or "Download" where the app can't replace itself).
    pub fn update_accept(&mut self) {
        match self.update.flow.accept() {
            Accept::Nothing => {}
            Accept::Notice(notice) => self.show_notice(&notice),
            Accept::Download(install, found) => {
                let client = self.client.clone();
                std::thread::spawn(move || {
                    let result = flow::download_and_swap(&client, &install, &found, &mut |percent| {
                        post(move |app| {
                            app.update.flow.percent = percent;
                            app.update_render();
                        });
                    });
                    post(move |app| app.on_update_installed(result));
                });
            }
        }
        self.update_render();
    }

    fn on_update_installed(&mut self, result: Result<(), String>) {
        match self.update.flow.installed(result) {
            Ok(()) => self.quit(),
            Err(notice) => {
                self.show_notice(&notice);
                self.update_render();
            }
        }
    }

    pub fn update_later(&mut self) {
        self.update.flow.later();
        self.update_render();
    }

    pub fn set_auto_update_check(&mut self, on: bool) {
        self.settings.auto_update_check = on;
        self.save_settings();
        self.update_render();
    }

    /// Pushes the notice and the Settings section.
    pub(crate) fn update_render(&self) {
        let Some(w) = self.ui() else { return };
        w.set_set_auto_update(self.settings.auto_update_check);
        w.set_set_update_status(self.update.flow.status.as_str().into());
        let Some(offer) = self.update.flow.offer() else {
            w.set_update_offer(false);
            return;
        };
        w.set_update_title(offer.title.into());
        w.set_update_detail(offer.detail.into());
        w.set_update_button(offer.button.into());
        w.set_update_busy(offer.busy);
        w.set_update_offer(true);
    }
}
