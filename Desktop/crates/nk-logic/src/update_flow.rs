//! Self-update, start to finish, without any UI toolkit: look for a newer release, ask, then
//! download, check, swap and restart. Nothing is installed without "Update now". The front end
//! owns the timers and worker threads; [`UpdateState`] holds what it shows.
use crate::update::{self, Install};
use nk_core::api::http::Client;
use nk_core::update::{self as release, Release, Version};
use std::time::Duration;

/// When the first automatic check runs after start.
pub const FIRST_CHECK_AFTER: Duration = Duration::from_secs(10);
/// How often automatic checks repeat.
pub const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

pub fn current_version() -> Option<Version> {
    Version::parse(env!("CARGO_PKG_VERSION"))
}

/// The release list; debug builds (and front ends built for screenshots) can point it at a
/// local server with `NK_UPDATE_FEED`.
pub fn feed_url() -> String {
    if cfg!(any(debug_assertions, feature = "test-feed")) {
        if let Ok(url) = std::env::var("NK_UPDATE_FEED") {
            return url;
        }
    }
    release::FEED_URL.to_owned()
}

/// How this copy was installed, so it knows whether it can replace itself.
pub fn detect_here() -> Option<Install> {
    let exe = std::env::current_exe().ok()?;
    #[cfg(windows)]
    let installed = {
        use crate::platform::installer;
        installer::target().is_some_and(|t| installer::state(&t) == crate::install::InstallState::Installed)
    };
    #[cfg(not(windows))]
    let installed = false;
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    Some(update::detect(std::env::consts::OS, &exe, std::env::var_os("APPIMAGE").as_deref(), home.as_deref(), installed))
}

/// A newer release for this install, if there is one. Blocking: run it on a worker thread.
pub fn find(client: &Client, install: &Install) -> Result<Option<Release>, String> {
    let current = current_version().ok_or("this build has no version number")?;
    let feed = client.get_json(&feed_url()).map_err(|e| e.to_string())?;
    release::pick(&feed, current, install.target).map_err(|e| e.to_string())
}

/// Downloads the release file beside the app, checks it and swaps it in. `progress` gets the
/// percentage each time it changes. Blocking: run it on a worker thread.
pub fn download_and_swap(
    client: &Client,
    install: &Install,
    found: &Release,
    progress: &mut dyn FnMut(u32),
) -> Result<(), String> {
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
            progress(percent);
        }
    })
    .map_err(|e| e.to_string())?;
    update::swap(&staged, &install.file)?;
    #[cfg(windows)]
    if let Some(t) = crate::platform::installer::target() {
        // Only Apps & features' version number; the app itself is already updated.
        let _ = crate::platform::installer::write_version(&t, &found.version.to_string());
    }
    Ok(())
}

/// What the update notice and the Settings section show.
#[derive(Default)]
pub struct UpdateState {
    pub install: Option<Install>,
    /// A newer release, once found.
    pub release: Option<Release>,
    pub checking: bool,
    /// Downloading or swapping.
    pub busy: bool,
    pub percent: u32,
    /// "Later": the notice stays away until the next start (or a manual check).
    pub later: bool,
    /// The line under Settings' "Check for updates".
    pub status: String,
}

/// The update notice, when one should show.
pub struct Offer {
    pub title: String,
    pub detail: String,
    pub button: &'static str,
    pub busy: bool,
}

/// What [`UpdateState::accept`] asks the front end to do.
pub enum Accept {
    Nothing,
    /// Run [`download_and_swap`] on a worker thread with these.
    Download(Install, Release),
    /// Show this notice.
    Notice(String),
}

impl UpdateState {
    /// Startup: finds out how this copy was installed and clears an earlier update's leftovers.
    pub fn start(&mut self) {
        self.install = detect_here();
        if let Some(i) = self.install.as_ref().filter(|i| i.self_update) {
            update::cleanup(&i.file);
        }
    }

    pub fn self_update(&self) -> bool {
        self.install.as_ref().is_some_and(|i| i.self_update)
    }

    /// Begins a check: `Some(install)` to pass to [`find`] on a worker thread, `None` when one
    /// is already running or there's nothing to update.
    pub fn begin_check(&mut self, manual: bool) -> Option<Install> {
        if self.checking || self.busy {
            return None;
        }
        let install = self.install.clone()?;
        self.checking = true;
        if manual {
            self.status = "Checking…".to_owned();
        }
        Some(install)
    }

    /// `manual` (the Settings button) reports what happened; automatic checks stay quiet.
    pub fn checked(&mut self, manual: bool, result: Result<Option<Release>, String>) {
        self.checking = false;
        match result {
            Ok(Some(found)) => {
                self.status = format!("Version {} is ready.", found.version);
                self.release = Some(found);
                if manual {
                    self.later = false;
                }
            }
            Ok(None) => {
                self.release = None;
                self.status = "You have the latest version.".to_owned();
            }
            Err(e) => {
                if manual {
                    self.status = format!("Couldn't check for updates: {e}");
                } else {
                    eprintln!("update check failed: {e}");
                }
            }
        }
    }

    /// "Update now" (or "Download" where the app can't replace itself).
    pub fn accept(&mut self) -> Accept {
        if self.busy {
            return Accept::Nothing;
        }
        let (Some(install), Some(found)) = (self.install.clone(), self.release.clone()) else { return Accept::Nothing };
        if !install.self_update {
            self.later = true;
            return match crate::platform::open_url(&found.page_url) {
                Ok(()) => Accept::Nothing,
                Err(e) => Accept::Notice(format!("Couldn't open the download page: {e}")),
            };
        }
        self.busy = true;
        self.percent = 0;
        Accept::Download(install, found)
    }

    /// After [`download_and_swap`]: `Ok` means quit now (the new copy starts once this one
    /// exits); `Err` is the notice to show.
    pub fn installed(&mut self, result: Result<(), String>) -> Result<(), String> {
        let Some(file) = self.install.as_ref().map(|i| i.file.clone()) else { return Err("no install".to_owned()) };
        match result.and_then(|()| crate::platform::relaunch_after_exit(&file)) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.busy = false;
                self.status = format!("Update failed: {e}");
                Err(format!("Update failed: {e}"))
            }
        }
    }

    pub fn later(&mut self) {
        self.later = true;
    }

    /// The notice to show, if any.
    pub fn offer(&self) -> Option<Offer> {
        let found = self.release.as_ref().filter(|_| !self.later || self.busy)?;
        let self_update = self.self_update();
        let detail = if self.busy {
            format!("Downloading… {}%", self.percent)
        } else if self_update {
            "The app restarts when it's done.".to_owned()
        } else {
            "Download it from the release page.".to_owned()
        };
        Some(Offer {
            title: format!("Version {} is ready", found.version),
            detail,
            button: if self_update { "Update now" } else { "Download" },
            busy: self.busy,
        })
    }
}
