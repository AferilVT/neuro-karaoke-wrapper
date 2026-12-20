//! Builds the bug-report webhook into the app. Anyone with the address can post to the channel,
//! so it is not in the repository: it comes from `NK_BUG_WEBHOOK` (a secret in CI) or from the
//! git-ignored `Desktop/bug-webhook.txt`. It is scrambled so that tools searching files for webhook
//! addresses don't find it. That is not encryption: the app holds everything needed to undo it, so
//! someone determined can still get it. Without either, the app offers GitHub issues instead.
fn main() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../bug-webhook.txt");
    println!("cargo:rerun-if-env-changed=NK_BUG_WEBHOOK");
    println!("cargo:rerun-if-changed={file}");
    let url = std::env::var("NK_BUG_WEBHOOK")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .or_else(|| std::fs::read_to_string(file).ok())
        .unwrap_or_default();
    let url = url.lines().next().unwrap_or_default().trim();
    let scrambled: String = url.bytes().enumerate().map(|(i, b)| format!("{:02x}", b ^ mask(i))).collect();
    println!("cargo:rustc-env=NK_BUG_WEBHOOK_BUILT={scrambled}");
}

/// The same function is in src/api/bug_report.rs.
fn mask(i: usize) -> u8 {
    (i as u8).wrapping_mul(167).wrapping_add(91) ^ (i as u8).rotate_left(3)
}
