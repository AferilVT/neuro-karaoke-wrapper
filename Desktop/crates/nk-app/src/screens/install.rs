//! Installing this exe on the PC: the first-run offer and the Settings button. The steps live in
//! `nk_app::install_flow`.
#[cfg(windows)]
use crate::app::post;
use crate::app::App;
use nk_app::install::InstallState;
use nk_app::install_flow;

pub use nk_app::install_flow::{hand_over, run_uninstall};

impl App {
    fn install_state(&self) -> (InstallState, String) {
        install_flow::status()
    }

    pub(crate) fn install_render(&self) {
        let Some(w) = self.ui() else { return };
        let (state, message) = self.install_state();
        w.set_set_install_state(state as i32);
        w.set_set_install_message(message.into());
    }

    /// Startup: offer to install when running an uninstalled copy (unless dismissed before).
    pub fn install_offer(&self) {
        let (state, _) = self.install_state();
        if let Some(w) = self.ui() {
            w.set_install_offer(state == InstallState::NotInstalled && !self.settings.install_dismissed);
        }
    }

    /// "Not now": the offer stays in Settings only.
    pub fn install_dismiss(&mut self) {
        self.settings.install_dismissed = true;
        self.save_settings();
        if let Some(w) = self.ui() {
            w.set_install_offer(false);
        }
    }

    #[cfg(not(windows))]
    pub fn install_now(&mut self) {}

    #[cfg(windows)]
    pub fn install_now(&mut self) {
        let Some(w) = self.ui() else { return };
        if w.get_set_installing() {
            return;
        }
        let plan = match install_flow::plan() {
            Ok(plan) => plan,
            Err(notice) if notice.is_empty() => return,
            Err(notice) => return self.show_notice(&notice),
        };
        w.set_set_installing(true);
        w.set_install_offer(false);
        std::thread::spawn(move || {
            let result = install_flow::run(&plan);
            post(move |app| app.on_installed(plan, result));
        });
    }

    #[cfg(windows)]
    fn on_installed(&mut self, plan: install_flow::Plan, result: Result<(), String>) {
        if let Some(w) = self.ui() {
            w.set_set_installing(false);
        }
        match install_flow::finished(&plan, result) {
            install_flow::Finished::Quit => self.quit(),
            install_flow::Finished::Notice(notice) => {
                self.show_notice(&notice);
                self.install_render();
            }
        }
    }
}
