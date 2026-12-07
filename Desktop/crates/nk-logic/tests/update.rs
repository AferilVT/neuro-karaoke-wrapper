use nk_logic::update::{cleanup, detect, staged_path, swap};
use nk_core::update::Target;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nk-swap-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn each_kind_of_install_gets_its_own_file_and_only_some_update_themselves() {
    let home = Some(Path::new("/home/a"));
    let image = OsStr::new("/home/a/Apps/NeuroKaraoke.AppImage");
    let table: [(&str, &str, Option<&OsStr>, bool, Target, bool, &str); 7] = [
        ("windows", "/p/NeuroKaraoke.exe", None, true, Target::Windows, true, "/p/NeuroKaraoke.exe"),
        ("windows", "/dl/nk.exe", None, false, Target::Windows, false, "/dl/nk.exe"),
        ("linux", "/tmp/.mount_x/usr/bin/neurokaraoke", Some(image), false, Target::AppImage, true, "/home/a/Apps/NeuroKaraoke.AppImage"),
        ("linux", "/home/a/.local/bin/neurokaraoke", None, false, Target::LinuxBinary, true, "/home/a/.local/bin/neurokaraoke"),
        ("linux", "/usr/bin/neurokaraoke", None, false, Target::LinuxPackage, false, "/usr/bin/neurokaraoke"),
        ("linux", "/usr/bin/neurokaraoke", Some(OsStr::new("")), false, Target::LinuxPackage, false, "/usr/bin/neurokaraoke"),
        ("macos", "/Applications/N.app/Contents/MacOS/neurokaraoke", None, false, Target::Mac, false, "/Applications/N.app/Contents/MacOS/neurokaraoke"),
    ];
    for (os, exe, appimage, installed, target, self_update, file) in table {
        let got = detect(os, Path::new(exe), appimage, home, installed);
        assert_eq!((got.target, got.self_update, got.file.as_path()), (target, self_update, Path::new(file)), "{os} {exe}");
    }
}

#[test]
fn swap_replaces_the_file_even_with_spaces_and_japanese_in_the_path() {
    let dir = scratch("swap").join("my apps カラオケ");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("NeuroKaraoke.exe");
    std::fs::write(&file, b"old").unwrap();
    let staged = staged_path(&file);
    assert_eq!(staged.parent(), Some(dir.as_path()), "same folder, so the rename is atomic");
    std::fs::write(&staged, b"new").unwrap();
    swap(&staged, &file).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"new");
    assert!(!staged.exists());
    cleanup(&file);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "only the app is left");
}

#[test]
fn a_failed_swap_leaves_the_old_file_in_place() {
    let dir = scratch("fail");
    let file = dir.join("neurokaraoke");
    std::fs::write(&file, b"old").unwrap();
    assert!(swap(&staged_path(&file), &file).is_err(), "nothing was downloaded");
    assert_eq!(std::fs::read(&file).unwrap(), b"old");
}

#[test]
fn cleanup_removes_what_an_earlier_update_left() {
    let dir = scratch("clean");
    let file = dir.join("neurokaraoke");
    for name in ["neurokaraoke", "neurokaraoke.old", "neurokaraoke.download", "neurokaraoke.download.part", "other.old"] {
        std::fs::write(dir.join(name), b"x").unwrap();
    }
    cleanup(&file);
    let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    assert_eq!(left, ["neurokaraoke", "other.old"]);
}

#[test]
fn flatpak_and_nix_keep_their_own_link_handler() {
    use nk_logic::update::package_handles_links;
    assert!(package_handles_links(Path::new("/app/bin/neurokaraoke"), true));
    assert!(package_handles_links(Path::new("/nix/store/abc-neuro/bin/.neurokaraoke-wrapped"), false));
    assert!(!package_handles_links(Path::new("/usr/bin/neurokaraoke"), false));
    assert!(!package_handles_links(Path::new("/home/a/.local/bin/neurokaraoke"), false));
}
