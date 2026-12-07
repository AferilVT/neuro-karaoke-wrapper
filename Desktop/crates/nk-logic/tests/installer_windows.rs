//! Real install/uninstall into a temp folder and the `NeuroKaraokeTest` Apps & features key.
//! Ignored by default (touches HKCU); run with `cargo test --test installer_windows -- --ignored`.
#![cfg(windows)]
use nk_logic::install::InstallState;
use nk_logic::platform::installer;

#[test]
#[ignore]
fn installs_and_uninstalls_in_test_mode() {
    let root = std::env::temp_dir().join(format!("nk-install-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::env::set_var("NK_INSTALL_ROOT", &root);
    let src = root.join("download.exe");
    std::fs::write(&src, b"not really an exe").unwrap();

    let t = installer::target().unwrap();
    assert!(t.dir.starts_with(&root), "test mode stays in the temp root");
    assert_eq!(t.key, "NeuroKaraokeTest");
    assert_eq!(installer::state(&t), InstallState::NotInstalled);

    installer::install(&t, &src).unwrap();
    assert!(t.exe.exists());
    let lnk = root.join("Shortcuts").join("Neuro Karaoke Player.lnk");
    assert!(lnk.exists(), "shortcut created");
    assert_eq!(installer::state(&t), InstallState::OtherCopy, "the test binary is not the installed copy");

    installer::uninstall(&t).unwrap();
    assert!(!lnk.exists(), "shortcut removed");
    assert_eq!(installer::state(&t), InstallState::NotInstalled, "Apps & features entry removed");
    let _ = std::fs::remove_dir_all(&root);
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("nk-file-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Opens `path` the way a running exe is held: no sharing at all.
fn hold(path: &std::path::Path) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(0).open(path).unwrap()
}

#[test]
fn install_file_replaces_the_old_copy_whole() {
    let dir = scratch("replace");
    let (src, dst) = (dir.join("new.exe"), dir.join("NeuroKaraoke.exe"));
    std::fs::write(&src, b"version two").unwrap();
    std::fs::write(&dst, b"version one, longer").unwrap();
    installer::install_file(&src, &dst).unwrap();
    assert_eq!(std::fs::read(&dst).unwrap(), b"version two");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no staging file left behind");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn install_file_over_a_running_copy_says_to_close_it() {
    let dir = scratch("locked");
    let (src, dst) = (dir.join("new.exe"), dir.join("NeuroKaraoke.exe"));
    std::fs::write(&src, b"version two").unwrap();
    std::fs::write(&dst, b"version one").unwrap();
    let held = hold(&dst);
    let err = installer::install_file(&src, &dst).unwrap_err();
    assert!(err.contains("Close"), "{err}");
    drop(held);
    assert_eq!(std::fs::read(&dst).unwrap(), b"version one", "the old copy is untouched");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no staging file left behind");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wait_unlocked_waits_for_a_running_copy() {
    let dir = scratch("wait");
    let exe = dir.join("NeuroKaraoke.exe");
    assert!(installer::wait_unlocked(&exe, std::time::Duration::ZERO), "nothing there, nothing to wait for");
    std::fs::write(&exe, b"x").unwrap();
    let held = hold(&exe);
    assert!(!installer::wait_unlocked(&exe, std::time::Duration::from_millis(300)));
    drop(held);
    assert!(installer::wait_unlocked(&exe, std::time::Duration::from_millis(300)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_uninstaller_that_needs_admin_gets_a_plain_message() {
    let msg = installer::start_error(&std::io::Error::from_raw_os_error(740));
    assert!(msg.contains("administrator"), "{msg}");
}
