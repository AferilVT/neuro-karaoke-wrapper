use nk_core::update::{expected_sha256, pick, Target, Version};
use nk_core::NkError;
use serde_json::{json, Value};

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

/// A GitHub release with these asset names.
fn release(tag: &str, assets: &[&str]) -> Value {
    json!({
        "tag_name": tag,
        "draft": false,
        "prerelease": false,
        "html_url": format!("https://example.invalid/releases/{tag}"),
        "assets": assets.iter().map(|a| json!({"name": a, "browser_download_url": format!("https://example.invalid/{tag}/{a}")})).collect::<Vec<_>>(),
    })
}

fn windows_release(version: &str) -> Value {
    release(&format!("v{version}"), &["Neuro.Karaoke.Setup.exe", "SHA256SUMS"])
}

#[test]
fn versions_parse_and_order_by_number() {
    assert!(v("v1.10.0") > v("1.9.9"));
    assert!(v("2.0.0") > v("1.99.99"));
    assert_eq!(v("v1.9.0"), v("1.9.0"));
    assert_eq!(v("v1.9.0").to_string(), "1.9.0");
    for bad in ["", "1.9", "1.9.0.1", "v2.0.0-beta", "android-1.2", "1.x.0", "+1.9.0"] {
        assert_eq!(Version::parse(bad), None, "{bad}");
    }
}

#[test]
fn asset_names_match_what_packaging_writes() {
    // Fixed names, without a version: the website links to them.
    assert_eq!(Target::Windows.asset_name("x86_64"), "Neuro.Karaoke.Setup.exe");
    assert_eq!(Target::Mac.asset_name("aarch64"), "Neuro.Karaoke.Player.Setup.dmg");
    assert_eq!(Target::AppImage.asset_name("x86_64"), "Neuro.Karaoke.Player-x86_64.AppImage");
    assert_eq!(Target::LinuxBinary.asset_name("x86_64"), "Neuro.Karaoke.Player-x86_64.bin");
    assert_eq!(Target::LinuxPackage.asset_name("x86_64"), "Neuro.Karaoke.Player-x86_64.deb");
    assert_eq!(Target::AppImage.asset_name("aarch64"), "Neuro.Karaoke.Player-arm64.AppImage");
    assert_eq!(Target::LinuxBinary.asset_name("aarch64"), "Neuro.Karaoke.Player-arm64.bin");
    assert_eq!(Target::LinuxPackage.asset_name("aarch64"), "Neuro.Karaoke.Player-arm64.deb");
}

#[test]
fn picks_the_highest_newer_release_with_its_links() {
    let feed = json!([windows_release("1.9.1"), windows_release("1.10.0"), windows_release("1.9.0")]);
    let got = pick(&feed, v("1.9.0"), Target::Windows).unwrap().unwrap();
    assert_eq!(got.version, v("1.10.0"));
    assert_eq!(got.asset_name, "Neuro.Karaoke.Setup.exe");
    assert_eq!(got.asset_url, "https://example.invalid/v1.10.0/Neuro.Karaoke.Setup.exe");
    assert_eq!(got.sums_url.as_deref(), Some("https://example.invalid/v1.10.0/SHA256SUMS"));
    assert_eq!(got.page_url, "https://example.invalid/releases/v1.10.0");
}

#[test]
fn nothing_newer_means_up_to_date() {
    let feed = json!([windows_release("1.9.0"), windows_release("1.8.5")]);
    assert_eq!(pick(&feed, v("1.9.0"), Target::Windows).unwrap(), None);
    assert_eq!(pick(&json!([]), v("1.9.0"), Target::Windows).unwrap(), None);
}

#[test]
fn drafts_prereleases_and_other_tags_are_never_offered() {
    let mut draft = windows_release("2.0.0");
    draft["draft"] = json!(true);
    let mut pre = windows_release("2.1.0");
    pre["prerelease"] = json!(true);
    let beta = release("v2.2.0-beta", &["Neuro.Karaoke.Setup.exe"]);
    let android = release("android-9.0", &["Neuro.Karaoke.Player.apk"]);
    let feed = json!([draft, pre, beta, android]);
    assert_eq!(pick(&feed, v("1.9.0"), Target::Windows).unwrap(), None);
}

#[test]
fn a_release_without_a_file_for_this_install_is_skipped() {
    // 1.11.0 is Android only; 1.10.0 has the Windows exe.
    let feed = json!([release("v1.11.0", &["Neuro.Karaoke.Player.apk"]), windows_release("1.10.0")]);
    assert_eq!(pick(&feed, v("1.9.0"), Target::Windows).unwrap().unwrap().version, v("1.10.0"));
    assert_eq!(pick(&feed, v("1.9.0"), Target::AppImage).unwrap(), None);
}

#[test]
fn a_rate_limit_body_is_an_error_not_up_to_date() {
    let body = json!({"message": "API rate limit exceeded"});
    assert!(matches!(pick(&body, v("1.9.0"), Target::Windows), Err(NkError::Parse(_))));
}

#[test]
fn finds_the_checksum_line_for_exactly_that_file() {
    let a = "a".repeat(64);
    let b = "B".repeat(64);
    let sums = format!("{a}  neurokaraoke-1.9.1-linux-x86_64.tar.gz\r\n{b} *neurokaraoke-1.9.1-linux-x86_64\n");
    assert_eq!(expected_sha256(&sums, "neurokaraoke-1.9.1-linux-x86_64"), Some("b".repeat(64)));
    assert_eq!(expected_sha256(&sums, "neurokaraoke-1.9.1-linux-x86_64.tar.gz"), Some(a));
    assert_eq!(expected_sha256(&sums, "missing"), None);
    assert_eq!(expected_sha256("not-a-hash  file", "file"), None);
}

mod download {
    use nk_core::api::http::Client;
    use nk_core::update::download_verified;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;

    /// Serves `body` once, claiming `claimed` bytes, and returns its URL.
    fn serve(body: &'static [u8], claimed: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = s.read(&mut request);
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {claimed}\r\nConnection: close\r\n\r\n");
            let _ = s.write_all(head.as_bytes()).and_then(|()| s.write_all(body));
        });
        url
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nk-update-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Some other file's checksum.
    const HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    fn hash() -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(b"new build").iter().map(|b| format!("{b:02x}")).collect()
    }

    fn leftovers(dir: &std::path::Path) -> usize {
        std::fs::read_dir(dir).unwrap().count()
    }

    #[test]
    fn a_matching_download_is_written_and_reports_progress() {
        let dir = scratch("ok");
        let dest = dir.join("app.download");
        let mut last = (0, None);
        download_verified(&Client::new(), &serve(b"new build", 9), &dest, &hash(), &mut |got, all| last = (got, all)).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"new build");
        assert_eq!(last, (9, Some(9)));
        assert_eq!(leftovers(&dir), 1);
    }

    #[test]
    fn a_wrong_checksum_leaves_nothing_behind() {
        let dir = scratch("wrong");
        let dest = dir.join("app.download");
        assert_ne!(hash(), HASH);
        let err = download_verified(&Client::new(), &serve(b"new build", 9), &dest, HASH, &mut |_, _| {}).unwrap_err();
        assert_eq!(err.to_string(), "the download's checksum doesn't match the release");
        assert_eq!(leftovers(&dir), 0);
    }

    #[test]
    fn a_cut_off_download_leaves_nothing_behind() {
        let dir = scratch("cut");
        let dest = dir.join("app.download");
        assert!(download_verified(&Client::new(), &serve(b"new", 9), &dest, &hash(), &mut |_, _| {}).is_err());
        assert_eq!(leftovers(&dir), 0);
    }
}
