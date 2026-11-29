use std::sync::OnceLock;

pub const IDK: &str = "https://idk.neurokaraoke.com";
pub const STORAGE: &str = "https://storage.neurokaraoke.com";
pub const IMAGES: &str = "https://images.neurokaraoke.com";
/// Cloudflare Images account hash used in cover-art paths.
pub const CF_ACCOUNT_HASH: &str = "WxURxyML82UkE7gY-PiBKw";

const DEFAULT_API: &str = "https://api.neurokaraoke.com";

/// Base URL of the main REST API. `NK_API_BASE` overrides it (read once) for offline testing.
pub fn api() -> &'static str {
    static BASE: OnceLock<String> = OnceLock::new();
    BASE.get_or_init(|| {
        std::env::var("NK_API_BASE")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_API.to_owned())
    })
}
