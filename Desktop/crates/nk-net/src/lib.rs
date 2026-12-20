//! Which proxy to use, if any. Browsers follow the computer's proxy setting on their own; our
//! HTTP and WebSocket clients don't, so every connection asks here first. VPN apps often work
//! by setting that proxy, so without this the app skips them.
mod agents;
mod settings;
mod system;
mod tunnel;

pub use agents::Agents;
pub use settings::Settings;
pub use tunnel::connect;
pub use ureq::Proxy;

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long one reading of the setting is used, so turning a VPN on or off works without a restart.
const REFRESH: Duration = Duration::from_secs(10);

/// The proxy for a connection to `host`; `None` connects directly.
pub fn proxy_for(host: &str) -> Option<Proxy> {
    static CACHE: OnceLock<Mutex<Option<(Instant, Settings)>>> = OnceLock::new();
    if settings::is_local(host) {
        return None;
    }
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|p| p.into_inner());
    if !cache.as_ref().is_some_and(|(at, _)| at.elapsed() < REFRESH) {
        let now = Settings::from_env(|k| std::env::var(k).ok()).unwrap_or_else(system::read);
        *cache = Some((Instant::now(), now));
    }
    cache.as_ref().and_then(|(_, s)| s.proxy_for(host))
}
