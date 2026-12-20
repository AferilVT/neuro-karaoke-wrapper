use crate::{proxy_for, Proxy};
use std::sync::{Arc, Mutex};
use ureq::Agent;

/// A direct HTTP agent, and one for the proxy in use. Both keep their own connection pool.
#[derive(Clone)]
pub struct Agents {
    build: fn(Option<Proxy>) -> Agent,
    direct: Agent,
    proxied: Arc<Mutex<Option<(Proxy, Agent)>>>,
}

impl Agents {
    /// `build` must pass its argument to ureq's `proxy()`, also when it is `None`.
    pub fn new(build: fn(Option<Proxy>) -> Agent) -> Self {
        Self { build, direct: build(None), proxied: Arc::default() }
    }

    pub fn for_url(&self, url: &str) -> Agent {
        let uri = url.parse::<ureq::http::Uri>().ok();
        let Some(proxy) = uri.as_ref().and_then(|u| u.host()).and_then(proxy_for) else {
            return self.direct.clone();
        };
        let mut slot = self.proxied.lock().unwrap_or_else(|p| p.into_inner());
        match slot.as_ref() {
            Some((p, agent)) if *p == proxy => agent.clone(),
            _ => {
                let agent = (self.build)(Some(proxy.clone()));
                *slot = Some((proxy, agent.clone()));
                agent
            }
        }
    }
}
