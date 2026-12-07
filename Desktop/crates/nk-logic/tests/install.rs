use nk_logic::install::{self, InstallState, RegValue, UninstallEntry};
use std::path::{Path, PathBuf};

// Windows paths: the installer only exists there.
#[cfg(windows)]
#[test]
fn installs_under_local_programs() {
    let dir = install::install_dir(Path::new(r"C:\Users\A\AppData\Local"));
    assert_eq!(dir, PathBuf::from(r"C:\Users\A\AppData\Local\Programs\NeuroKaraoke"));
    assert_eq!(install::installed_exe(&dir), dir.join("NeuroKaraoke.exe"));
}

#[test]
fn state_compares_paths_ignoring_case_and_slashes() {
    let installed = Path::new(r"C:\Users\A\AppData\Local\Programs\NeuroKaraoke\NeuroKaraoke.exe");
    let same = Path::new("c:/users/a/appdata/local/programs/neurokaraoke/neurokaraoke.EXE");
    assert_eq!(install::state(same, installed, true), InstallState::Installed);
    let other = Path::new(r"C:\Users\A\Downloads\NeuroKaraoke.exe");
    assert_eq!(install::state(other, installed, true), InstallState::OtherCopy);
    assert_eq!(install::state(other, installed, false), InstallState::NotInstalled);
    assert_eq!(InstallState::OtherCopy as i32, 2, "the Settings screen's number");
}

#[test]
fn uninstall_entry_runs_the_installed_exe() {
    let exe = Path::new(r"C:\P\NeuroKaraoke\NeuroKaraoke.exe");
    let v = install::uninstall_values(exe, "0.1.0", 9_000_000);
    let get = |name: &str| v.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone());
    assert_eq!(get("DisplayName"), Some(RegValue::Str("Neuro Karaoke Player".into())));
    assert_eq!(get("DisplayVersion"), Some(RegValue::Str("0.1.0".into())));
    assert_eq!(get("UninstallString"), Some(RegValue::Str(r#""C:\P\NeuroKaraoke\NeuroKaraoke.exe" --uninstall"#.into())));
    assert_eq!(get("DisplayIcon"), Some(RegValue::Str(r"C:\P\NeuroKaraoke\NeuroKaraoke.exe".into())));
    assert_eq!(get("EstimatedSize"), Some(RegValue::Dword(8790)), "KB, rounded up");
    assert_eq!(get("NoModify"), Some(RegValue::Dword(1)));
}

fn entry(key: &str, name: &str, quiet: &str) -> UninstallEntry {
    UninstallEntry { key: key.into(), display_name: name.into(), uninstall: format!("{quiet} x"), quiet_uninstall: quiet.into() }
}

#[test]
fn finds_the_electron_app_but_not_ourselves() {
    let entries = vec![
        entry("NeuroKaraoke", "Neuro Karaoke Player", r#""C:\P\NeuroKaraoke.exe" --uninstall"#),
        entry("Other", "Something Else", "x.exe"),
        entry("ac93d5c5-fe15", "Neuro Karaoke Player 1.8.1", r#""C:\P\Uninstall Neuro Karaoke Player.exe" /currentuser /S"#),
    ];
    assert_eq!(install::find_replaceable(&entries).map(|e| e.key.as_str()), Some("ac93d5c5-fe15"));
    assert!(install::find_replaceable(&entries[..2]).is_none());
}

#[test]
fn splits_a_quoted_command_line() {
    let (prog, args) = install::split_command(r#""C:\P\Uninstall Neuro Karaoke Player.exe" /currentuser /S"#).unwrap();
    assert_eq!(prog, r"C:\P\Uninstall Neuro Karaoke Player.exe");
    assert_eq!(args, vec!["/currentuser", "/S"]);
    let (prog, args) = install::split_command(r"C:\x\un.exe /S").unwrap();
    assert_eq!((prog.as_str(), args), (r"C:\x\un.exe", vec!["/S".to_owned()]));
    assert!(install::split_command("   ").is_none());
    assert!(install::split_command(r#""unterminated"#).is_none());
}

#[test]
fn uninstall_flag_is_recognised() {
    assert!(install::wants_uninstall(&["nk.exe".into(), "--uninstall".into()]));
    assert!(!install::wants_uninstall(&["nk.exe".into(), "neurokaraoke://x".into()]));
}

#[test]
fn our_test_key_and_our_own_uninstaller_are_never_replaced() {
    let entries = vec![
        entry("NeuroKaraokeTest", "Neuro Karaoke Player", r#""C:\T\NeuroKaraoke.exe" --uninstall"#),
        entry("SomeGuid", "Neuro Karaoke Player", r#""D:\Copy\NeuroKaraoke.exe" --uninstall"#),
    ];
    assert!(install::find_replaceable(&entries).is_none());
}

#[test]
fn test_mode_never_removes_real_data() {
    let dir = PathBuf::from(r"C:\T\Programs\NeuroKaraoke");
    let data = vec![PathBuf::from(r"C:\U\AppData\Roaming\nk-desktop"), PathBuf::from(r"C:\U\AppData\Local\nk-desktop")];
    assert_eq!(install::removal_dirs(&dir, &data, true, true), vec![dir.clone()]);
    assert_eq!(install::removal_dirs(&dir, &data, false, false), vec![dir.clone()]);
    let all = install::removal_dirs(&dir, &data, true, false);
    assert_eq!(all.len(), 3);
    assert_eq!(all[0], dir);
}

#[test]
fn another_copy_can_be_installed_over_the_installed_one() {
    assert!(install::can_install(InstallState::NotInstalled));
    assert!(install::can_install(InstallState::OtherCopy));
    assert!(!install::can_install(InstallState::Installed));
    assert!(!install::can_install(InstallState::Unsupported));
}
