//! Installing this exe on the PC: the first-run offer, the Settings button, and the
//! `--uninstall` run that Apps & features starts. See `nk_app::platform::installer`.
#[cfg(windows)]
use crate::app::post;
use crate::app::App;
#[cfg(windows)]
use nk_app::install as install_logic;
use nk_app::install::InstallState;

#[cfg(windows)]
use nk_app::platform::installer;

/// Seconds the Electron app's uninstaller may take.
#[cfg(windows)]
const REPLACE_TIMEOUT_SECS: u64 = 120;

/// Seconds a running copy may take to close before uninstalling.
#[cfg(windows)]
const UNLOCK_TIMEOUT_SECS: u64 = 10;

/// Seconds a running copy may take to close when this copy takes over.
#[cfg(windows)]
const HANDOVER_TIMEOUT_SECS: u64 = 5;

impl App {
    #[cfg(windows)]
    fn install_state(&self) -> (InstallState, String) {
        let Some(t) = installer::target() else { return (InstallState::Unsupported, String::new()) };
        let state = installer::state(&t);
        let message = match state {
            InstallState::Installed => format!("In {}. Remove it from Windows' Installed apps.", t.dir.display()),
            InstallState::NotInstalled => {
                "Adds Neuro Karaoke Player to the Start menu and the desktop, and replaces the older app of the same name."
                    .to_owned()
            }
            InstallState::OtherCopy => {
                format!("The installed copy is in {}. Install this one to replace it.", t.dir.display())
            }
            InstallState::Unsupported => String::new(),
        };
        (state, message)
    }

    #[cfg(not(windows))]
    fn install_state(&self) -> (InstallState, String) {
        (InstallState::Unsupported, String::new())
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
        if w.get_set_installing() || !install_logic::can_install(self.install_state().0) {
            return;
        }
        let (Some(t), Ok(src)) = (installer::target(), std::env::current_exe()) else {
            return self.show_notice("Couldn't find where to install.");
        };
        // The older Electron app has shortcuts of the same name, so it's replaced or nothing is
        // installed. Test installs never touch it.
        let replace = match (installer::replaceable(), &t.test_root) {
            (Some(old), None) => {
                let yes = installer::message_box(
                    &format!(
                        "\"{}\" (the older app) is installed.\n\nRemove it and install this one instead? Its own settings are removed with it.",
                        old.display_name
                    ),
                    "Install Neuro Karaoke Player",
                    true,
                );
                if !yes {
                    return self.show_notice("Not installed: the older app is still there.");
                }
                Some(old)
            }
            _ => None,
        };
        w.set_set_installing(true);
        w.set_install_offer(false);
        std::thread::spawn(move || {
            // Our exe first, so a failed copy leaves the older app in place.
            let result = installer::stage(&t, &src)
                .and_then(|()| {
                    replace.map_or(Ok(()), |old| {
                        installer::remove_replaced(&old, std::time::Duration::from_secs(REPLACE_TIMEOUT_SECS))
                            .map_err(|e| format!("Couldn't remove the older app: {e}"))
                    })
                })
                .and_then(|()| installer::finish(&t));
            post(move |app| app.on_installed(t, result));
        });
    }

    #[cfg(windows)]
    fn on_installed(&mut self, t: installer::Target, result: Result<(), String>) {
        if let Some(w) = self.ui() {
            w.set_set_installing(false);
        }
        if let Err(e) = result {
            self.show_notice(&format!("Install failed: {e}"));
            return self.install_render();
        }
        if t.test_root.is_some() {
            self.show_notice(&format!("Installed (test) in {}", t.dir.display()));
            return self.install_render();
        }
        installer::message_box(
            "Neuro Karaoke Player is installed. It will now start from the Start menu copy.",
            "Install Neuro Karaoke Player",
            false,
        );
        match installer::launch_after_exit(&t.exe) {
            Ok(()) => self.quit(),
            Err(e) => {
                self.show_notice(&format!("Installed, but couldn't restart: {e}"));
                self.install_render();
            }
        }
    }
}

/// `--uninstall` (from Apps & features), before any window exists. Returns when done.
#[cfg(windows)]
pub fn run_uninstall() {
    use nk_core::paths::{self, DirKind};
    const TITLE: &str = "Uninstall Neuro Karaoke Player";
    let Some(t) = installer::target() else { return };
    if !installer::message_box("Remove Neuro Karaoke Player from this PC?", TITLE, true) {
        return;
    }
    let test_mode = t.test_root.is_some();
    let remove_data =
        !test_mode && installer::message_box("Also remove your settings, sign-in and saved song lists?", TITLE, true);
    // A running copy holds the exe: ask it to close, and wait until it has. A test uninstall
    // leaves the real app alone.
    if !test_mode {
        if let Some(file) = paths::instance_file() {
            nk_core::instance::forward(&file, &nk_core::instance::Message::Quit);
        }
    }
    if !installer::wait_unlocked(&t.exe, std::time::Duration::from_secs(UNLOCK_TIMEOUT_SECS)) {
        installer::message_box(
            "Neuro Karaoke Player is still running. Close it (and its tray icon), then uninstall again.",
            TITLE,
            false,
        );
        return;
    }
    let result = installer::uninstall(&t);
    let data: Vec<_> = [paths::data_dir(DirKind::Config), paths::data_dir(DirKind::Cache)].into_iter().flatten().collect();
    let removal = installer::remove_after_exit(&install_logic::removal_dirs(&t.dir, &data, remove_data, test_mode));
    match result.and(removal) {
        Ok(()) => installer::message_box("Neuro Karaoke Player was removed.", TITLE, false),
        Err(e) => installer::message_box(&format!("Neuro Karaoke Player was removed, but: {e}"), TITLE, false),
    };
}

#[cfg(not(windows))]
pub fn run_uninstall() {}

/// Startup, with an app already running: hands `message` to it and returns true (this launch
/// stops). If the running app is another copy (say the installed one, while this is a newer
/// download), a plain start asks whether to close it and run this one instead.
pub fn hand_over(file: &std::path::Path, message: &nk_core::instance::Message) -> bool {
    use nk_core::instance;
    #[cfg(windows)]
    use nk_core::instance::Message;
    #[cfg(windows)]
    if *message == Message::Show && instance::alive(file) {
        if let (Some(other), Ok(current)) = (instance::running_exe(file), std::env::current_exe()) {
            if !install_logic::same_path(&other, &current)
                && installer::message_box(
                    &format!(
                        "Neuro Karaoke Player is already running from\n{}\n\nClose it and start this copy instead?",
                        other.display()
                    ),
                    "Neuro Karaoke Player",
                    true,
                )
            {
                instance::forward(file, &Message::Quit);
                let until = std::time::Instant::now() + std::time::Duration::from_secs(HANDOVER_TIMEOUT_SECS);
                while instance::alive(file) && std::time::Instant::now() < until {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                return false;
            }
        }
    }
    instance::forward(file, message)
}
