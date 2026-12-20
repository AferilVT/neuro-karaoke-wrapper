//! Installing this exe on the PC, start to finish, without any UI toolkit: the Settings line,
//! the steps of an install (run on a worker thread), the `--uninstall` run that Apps & features
//! starts, and handing a launch over to a copy that's already running. The front end shows the
//! results; the dialogs here are the OS's own message boxes.
use crate::install::InstallState;
#[cfg(windows)]
use crate::install::{self as install_logic, UninstallEntry};
#[cfg(windows)]
use crate::platform::installer::{self, Target};

/// Seconds the Electron app's uninstaller may take.
#[cfg(windows)]
const REPLACE_TIMEOUT_SECS: u64 = 120;

/// Seconds a running copy may take to close before uninstalling.
#[cfg(windows)]
const UNLOCK_TIMEOUT_SECS: u64 = 10;

/// Seconds a running copy may take to close when this copy takes over.
#[cfg(windows)]
const HANDOVER_TIMEOUT_SECS: u64 = 5;

pub const INSTALL_TITLE: &str = "Install Neuro Karaoke Player";

/// Where this copy stands, and the line Settings shows under the Install button.
#[cfg(windows)]
pub fn status() -> (InstallState, String) {
    let Some(t) = installer::target() else { return (InstallState::Unsupported, String::new()) };
    let state = installer::state(&t);
    let message = match state {
        InstallState::Installed => format!("In {}. Remove it from Windows' Installed apps.", t.dir.display()),
        InstallState::NotInstalled => {
            "Adds Neuro Karaoke Player to the Start menu and the desktop, and replaces the older app of the same name."
                .to_owned()
        }
        InstallState::OtherCopy => format!("The installed copy is in {}. Install this one to replace it.", t.dir.display()),
        InstallState::Unsupported => String::new(),
    };
    (state, message)
}

#[cfg(not(windows))]
pub fn status() -> (InstallState, String) {
    (InstallState::Unsupported, String::new())
}

/// What an install will do, decided on the UI thread before the worker starts.
#[cfg(windows)]
pub struct Plan {
    pub target: Target,
    pub source: std::path::PathBuf,
    /// The older Electron app, removed as part of the install.
    pub replace: Option<UninstallEntry>,
}

/// Prepares an install, asking (with a message box) before replacing the older app.
/// `Err` is the notice to show when nothing will be installed.
#[cfg(windows)]
pub fn plan() -> Result<Plan, String> {
    if !install_logic::can_install(status().0) {
        return Err(String::new());
    }
    let (Some(target), Ok(source)) = (installer::target(), std::env::current_exe()) else {
        return Err("Couldn't find where to install.".to_owned());
    };
    // The older Electron app has shortcuts of the same name, so it's replaced or nothing is
    // installed. Test installs never touch it.
    let replace = match (installer::replaceable(), &target.test_root) {
        (Some(old), None) => {
            let yes = installer::message_box(
                &format!(
                    "\"{}\" (the older app) is installed.\n\nRemove it and install this one instead? Its own settings are removed with it.",
                    old.display_name
                ),
                INSTALL_TITLE,
                true,
            );
            if !yes {
                return Err("Not installed: the older app is still there.".to_owned());
            }
            Some(old)
        }
        _ => None,
    };
    Ok(Plan { target, source, replace })
}

/// The install itself; slow, so run it on a worker thread.
#[cfg(windows)]
pub fn run(plan: &Plan) -> Result<(), String> {
    // Our exe first, so a failed copy leaves the older app in place.
    installer::stage(&plan.target, &plan.source)
        .and_then(|()| {
            plan.replace.as_ref().map_or(Ok(()), |old| {
                installer::remove_replaced(old, std::time::Duration::from_secs(REPLACE_TIMEOUT_SECS))
                    .map_err(|e| format!("Couldn't remove the older app: {e}"))
            })
        })
        .and_then(|()| installer::finish(&plan.target))
}

/// What the app does once [`run`] has finished.
pub enum Finished {
    /// Show this notice and refresh the Settings line.
    Notice(String),
    /// The installed copy starts once this one exits: quit now.
    Quit,
}

/// After [`run`]: a test install only reports; a real one says so and restarts from the
/// installed copy.
#[cfg(windows)]
pub fn finished(plan: &Plan, result: Result<(), String>) -> Finished {
    if let Err(e) = result {
        return Finished::Notice(format!("Install failed: {e}"));
    }
    if plan.target.test_root.is_some() {
        return Finished::Notice(format!("Installed (test) in {}", plan.target.dir.display()));
    }
    installer::message_box(
        "Neuro Karaoke Player is installed. It will now start from the Start menu copy.",
        INSTALL_TITLE,
        false,
    );
    match installer::launch_after_exit(&plan.target.exe) {
        Ok(()) => Finished::Quit,
        Err(e) => Finished::Notice(format!("Installed, but couldn't restart: {e}")),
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
    use nk_core::instance::Message;
    // A package update leaves the old app running, often hidden. Starting the app again must
    // then start the new one. (A link may belong to a sign-in the old one has begun.)
    #[cfg(not(windows))]
    if *message == Message::Show && instance::replace_other_build(file, std::time::Duration::from_secs(5)) {
        return false;
    }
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
