use crate::NkError;
use std::io::{Read, Write};
use std::time::Duration;

const MAX_BODY: u64 = 64 * 1024 * 1024;
/// An update download: room for a slow line, and a cap far above any release file.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const MAX_DOWNLOAD: u64 = 200 * 1024 * 1024;

/// Shared blocking HTTP agents (connection pooling, the system proxy). Cheap to clone.
#[derive(Clone)]
pub struct Client {
    agents: nk_net::Agents,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Self {
        Self {
            agents: nk_net::Agents::new(|proxy| {
                ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(15)))
                    .user_agent(concat!("NeuroKaraoke-Desktop/", env!("CARGO_PKG_VERSION")))
                    .tls_config(tls_config())
                    .proxy(proxy)
                    .build()
                    .into()
            }),
        }
    }

    pub fn get_bytes(&self, url: &str) -> Result<Vec<u8>, NkError> {
        let mut resp = self.agents.for_url(url).get(url).call().map_err(map_err)?;
        resp.body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(map_err)
    }

    /// Streams a large file into `out` without holding it in memory. `progress` gets the bytes
    /// so far and the length the server announced.
    pub fn download(
        &self,
        url: &str,
        out: &mut dyn Write,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<(), NkError> {
        let mut resp = self.agents.for_url(url).get(url).config().timeout_global(Some(DOWNLOAD_TIMEOUT)).build().call().map_err(map_err)?;
        let total = resp.body().content_length();
        let mut body = resp.body_mut().with_config().limit(MAX_DOWNLOAD).reader();
        let mut buf = vec![0u8; 64 * 1024];
        let mut done = 0u64;
        loop {
            let n = body.read(&mut buf).map_err(|e| NkError::Network(e.to_string()))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| NkError::Io(e.to_string()))?;
            done += n as u64;
            progress(done, total);
        }
        match total {
            Some(t) if done != t => Err(NkError::Network("the download was cut off".into())),
            _ => Ok(()),
        }
    }

    pub fn get_json(&self, url: &str) -> Result<serde_json::Value, NkError> {
        let bytes = self.get_bytes(url)?;
        parse(&bytes)
    }

    /// `get_json` with its own time limit.
    pub fn get_json_within(&self, url: &str, timeout: Duration) -> Result<serde_json::Value, NkError> {
        let mut resp =
            self.agents.for_url(url).get(url).config().timeout_global(Some(timeout)).build().call().map_err(map_err)?;
        parse(&resp.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(map_err)?)
    }

    /// GET with `Authorization: Bearer {token}`. A 401 comes back as `NkError::Http(401)`.
    pub fn get_json_authed(&self, url: &str, token: &str) -> Result<serde_json::Value, NkError> {
        let mut resp = self.agents.for_url(url).get(url).header("Authorization", &bearer(token)).call().map_err(map_err)?;
        parse(&resp.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(map_err)?)
    }

    pub fn post_json(&self, url: &str, body: &serde_json::Value) -> Result<serde_json::Value, NkError> {
        let mut resp = self
            .agents
            .for_url(url)
            .post(url)
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(map_err)?;
        parse(&resp.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(map_err)?)
    }

    /// `application/x-www-form-urlencoded` POST with a JSON reply. Error bodies are not kept.
    pub fn post_form(&self, url: &str, fields: &[(&str, &str)]) -> Result<serde_json::Value, NkError> {
        let mut resp = self.agents.for_url(url).post(url).send_form(fields.iter().copied()).map_err(map_err)?;
        parse(&resp.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(map_err)?)
    }

    /// GET with extra headers (e.g. `X-Guest-Id`).
    pub fn get_json_with(&self, url: &str, headers: &[(&str, String)]) -> Result<serde_json::Value, NkError> {
        let mut req = self.agents.for_url(url).get(url);
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        let mut resp = req.call().map_err(map_err)?;
        parse(&resp.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(map_err)?)
    }

    /// A bodiless PUT with extra headers; only the status matters.
    pub fn put_empty_with(&self, url: &str, headers: &[(&str, String)]) -> Result<(), NkError> {
        let mut req = self.agents.for_url(url).put(url);
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        req.send_empty().map(drop).map_err(map_err)
    }

    /// JSON POST with extra headers; a non-2xx reply is `NkError::Http(status)`.
    pub fn post_json_with(
        &self,
        url: &str,
        headers: &[(&str, String)],
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, NkError> {
        let mut req = self.agents.for_url(url).post(url).header("Content-Type", "application/json");
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        let mut resp = req.send(body.to_string()).map_err(map_err)?;
        let bytes = resp.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(map_err)?;
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return Ok(serde_json::Value::Null);
        }
        parse(&bytes)
    }

    /// JSON POST whose reply is read as text (some endpoints answer with a bare token).
    pub fn post_json_text(&self, url: &str, body: &serde_json::Value) -> Result<String, NkError> {
        let mut resp = self
            .agents
            .for_url(url)
            .post(url)
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(map_err)?;
        let bytes = resp.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(map_err)?;
        String::from_utf8(bytes).map_err(|e| NkError::Parse(e.to_string()))
    }

    /// An authenticated PUT or POST with a JSON body; the reply is returned as text.
    pub fn send_json_authed(&self, method: Method, url: &str, token: &str, body: &serde_json::Value) -> Result<String, NkError> {
        let auth = bearer(token);
        let req = match method {
            Method::Put => self.agents.for_url(url).put(url),
            Method::Post => self.agents.for_url(url).post(url),
            Method::Delete => return Err(NkError::Network("DELETE takes no body".into())),
        };
        let mut resp = req
            .header("Authorization", &auth)
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(map_err)?;
        let bytes = resp.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(map_err)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// A bodiless authenticated PUT, POST or DELETE; only the status matters.
    pub fn send_authed(&self, method: Method, url: &str, token: &str) -> Result<(), NkError> {
        let auth = bearer(token);
        match method {
            Method::Put => self.agents.for_url(url).put(url).header("Authorization", &auth).send_empty(),
            Method::Delete => self.agents.for_url(url).delete(url).header("Authorization", &auth).call(),
            Method::Post => self.agents.for_url(url).post(url).header("Authorization", &auth).send_empty(),
        }
        .map(drop)
        .map_err(map_err)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Put,
    Post,
    Delete,
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

fn parse(bytes: &[u8]) -> Result<serde_json::Value, NkError> {
    serde_json::from_slice(bytes).map_err(|e| NkError::Parse(e.to_string()))
}

fn map_err(e: ureq::Error) -> NkError {
    match e {
        ureq::Error::StatusCode(code) => NkError::Http(code),
        other => NkError::Network(other.to_string()),
    }
}

fn tls_config() -> ureq::tls::TlsConfig {
    #[cfg(windows)]
    let provider = ureq::tls::TlsProvider::NativeTls;
    #[cfg(not(windows))]
    let provider = ureq::tls::TlsProvider::Rustls;
    ureq::tls::TlsConfig::builder()
        .provider(provider)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build()
}
