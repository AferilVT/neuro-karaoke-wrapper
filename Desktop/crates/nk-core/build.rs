//! Builds the bug-report webhook into the app. Anyone with the address can post to the channel,
//! so it is not in the repository: it comes from `NK_BUG_WEBHOOK` (a secret in CI) or from the
//! git-ignored `Desktop/bug-webhook.txt`. Without either, the app offers GitHub issues instead.
fn main() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../bug-webhook.txt");
    println!("cargo:rerun-if-env-changed=NK_BUG_WEBHOOK");
    println!("cargo:rerun-if-changed={file}");
    let url = std::env::var("NK_BUG_WEBHOOK")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .or_else(|| std::fs::read_to_string(file).ok())
        .unwrap_or_default();
    println!("cargo:rustc-env=NK_BUG_WEBHOOK_BUILT={}", url.lines().next().unwrap_or_default().trim());
}
