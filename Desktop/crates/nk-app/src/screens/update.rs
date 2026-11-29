//! Self-update: look for a newer release, ask, then download, check, swap and restart. Nothing
//! is installed without "Update now".
use crate::app::{post, with_app, App};
use nk_app::update::{self, Install};
use nk_core::api::http::Client;
use nk_core::update::{self as release, Release, Version};
use std::time::Duration;

const FIRST_CHECK_AFTER: Duration = Duration::from_secs(10);
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Default)]
pub struct UpdateState {
    install: Option<Install>,
    /// A newer release, once found.
    release: Option<Release>,
    checking: bool,
    /// Downloading or swapping.
    busy: bool,
    percent: u32,
    /// "Later": the notice stays away until the next start (or a manual check).
    later: bool,
    /// The line under Settings' "Check for updates".
    status: String,
    timer: slint::Timer,
}

fn current_version() -> Option<Version> {
    Version::parse(env!("CARGO_PKG_VERSION"))
}

/// The release list; test builds can point it at a local server.
fn feed_url() -> String {
    #[cfg(any(debug_assertions, feature = "shots"))]
    if let Ok(url) = std::env::var("NK_UPDATE_FEED") {
        return url;
    }
    release::FEED_URL.to_owned()
}

fn detect_here() -> Option<Install> {
    let exe = std::env::current_exe().ok()?;
    #[cfg(windows)]
    let installed = {
        use nk_app::platform::installer;
        installer::target().is_some_and(|t| installer::state(&t) == nk_app::install::InstallState::Installed)
    };
    #[cfg(not(windows))]
    let installed = false;
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    Some(update::detect(
        std::env::consts::OS,
        &exe,
        std::env::var_os("APPIMAGE").as_deref(),
        home.as_deref(),
        installed,
    ))
}

/// Screenshot runs stay off the network unless they bring their own release list.
fn automatic_checks_allowed() -> bool {
    #[cfg(feature = "shots")]
    if std::env::var_os("NK_SHOT").is_some() {
        return std::env::var_os("NK_UPDATE_FEED").is_some();
    }
    true
}

fn find(client: &Client, install: &Install) -> Result<Option<Release>, String> {
    let current = current_version().ok_or("this build has no version number")?;
    let feed = client.get_json(&feed_url()).map_err(|e| e.to_string())?;
    release::pick(&feed, current, install.target).map_err(|e| e.to_string())
}

/// Downloads the release file beside the app, checks it and swaps it in.
fn download_and_swap(client: &Client, install: &Install, found: &Release) -> Result<(), String> {
    let sums_url = found.sums_url.as_deref().ok_or("the release has no SHA256SUMS")?;
    let sums = client.get_bytes(sums_url).map_err(|e| e.to_string())?;
    let expected = release::expected_sha256(&String::from_utf8_lossy(&sums), &found.asset_name)
        .ok_or("SHA256SUMS doesn't list this file")?;
    let staged = update::staged_path(&install.file);
    let mut shown = 0u32;
    release::download_verified(client, &found.asset_url, &staged, &expected, &mut |done, total| {
        let percent = total.filter(|t| *t > 0).map_or(0, |t| (done * 100 / t) as u32);
        if percent != shown {
            shown = percent;
            post(move |app| {
                app.update.percent = percent;
                app.update_render();
            });
        }
    })
    .map_err(|e| e.to_string())?;
    update::swap(&staged, &install.file)?;
    #[cfg(windows)]
    if let Some(t) = nk_app::platform::installer::target() {
        // Only Apps & features' version number; the app itself is already updated.
        let _ = nk_app::platform::installer::write_version(&t, &found.version.to_string());
    }
    Ok(())
}

impl App {
    /// Startup: clear an earlier update's leftovers and schedule the checks.
    pub fn update_start(&mut self) {
        self.update.install = detect_here();
        if let Some(i) = self.update.install.as_ref().filter(|i| i.self_update) {
            update::cleanup(&i.file);
        }
        self.update_render();
        if !automatic_checks_allowed() {
            return;
        }
        slint::Timer::single_shot(FIRST_CHECK_AFTER, || with_app(|a| a.update_auto_check()));
        self.update.timer.start(slint::TimerMode::Repeated, CHECK_EVERY, || with_app(|a| a.update_auto_check()));
    }

    fn update_auto_check(&mut self) {
        if self.settings.auto_update_check {
            self.update_check(false);
        }
    }

    /// `manual` (the Settings button) reports what happened; automatic checks stay quiet.
    pub fn update_check(&mut self, manual: bool) {
        if self.update.checking || self.update.busy {
            return;
        }
        let Some(install) = self.update.install.clone() else { return };
        self.update.checking = true;
        if manual {
            self.update.status = "Checking…".to_owned();
            self.update_render();
        }
        let client = self.client.clone();
        std::thread::spawn(move || {
            let result = find(&client, &install);
            post(move |app| app.on_update_checked(manual, result));
        });
    }

    fn on_update_checked(&mut self, manual: bool, result: Result<Option<Release>, String>) {
        self.update.checking = false;
        match result {
            Ok(Some(found)) => {
                self.update.status = format!("Version {} is ready.", found.version);
                self.update.release = Some(found);
                if manual {
                    self.update.later = false;
                }
            }
            Ok(None) => {
                self.update.release = None;
                self.update.status = "You have the latest version.".to_owned();
            }
            Err(e) => {
                if manual {
                    self.update.status = format!("Couldn't check for updates: {e}");
                } else {
                    eprintln!("update check failed: {e}");
                }
            }
        }
        self.update_render();
    }

    /// "Update now" (or "Download" where the app can't replace itself).
    pub fn update_accept(&mut self) {
        if self.update.busy {
            return;
        }
        let (Some(install), Some(found)) = (self.update.install.clone(), self.update.release.clone()) else { return };
        if !install.self_update {
            if let Err(e) = nk_app::platform::open_url(&found.page_url) {
                return self.show_notice(&format!("Couldn't open the download page: {e}"));
            }
            self.update.later = true;
            return self.update_render();
        }
        self.update.busy = true;
        self.update.percent = 0;
        self.update_render();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let result = download_and_swap(&client, &install, &found);
            post(move |app| app.on_update_installed(result));
        });
    }

    fn on_update_installed(&mut self, result: Result<(), String>) {
        let Some(file) = self.update.install.as_ref().map(|i| i.file.clone()) else { return };
        match result.and_then(|()| nk_app::platform::relaunch_after_exit(&file)) {
            Ok(()) => self.quit(),
            Err(e) => {
                self.update.busy = false;
                self.update.status = format!("Update failed: {e}");
                self.show_notice(&format!("Update failed: {e}"));
                self.update_render();
            }
        }
    }

    pub fn update_later(&mut self) {
        self.update.later = true;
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
        let u = &self.update;
        let self_update = u.install.as_ref().is_some_and(|i| i.self_update);
        w.set_set_auto_update(self.settings.auto_update_check);
        w.set_set_update_status(u.status.as_str().into());
        let Some(found) = u.release.as_ref().filter(|_| !u.later || u.busy) else {
            w.set_update_offer(false);
            return;
        };
        let detail = if u.busy {
            format!("Downloading… {}%", u.percent)
        } else if self_update {
            "The app restarts when it's done.".to_owned()
        } else {
            "Download it from the release page.".to_owned()
        };
        w.set_update_title(format!("Version {} is ready", found.version).into());
        w.set_update_detail(detail.into());
        w.set_update_button(if self_update { "Update now" } else { "Download" }.into());
        w.set_update_busy(u.busy);
        w.set_update_offer(true);
    }
}
