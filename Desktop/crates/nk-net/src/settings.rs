//! Turns each system's way of writing the proxy setting into one form. Pure text parsing.
use crate::Proxy;
use std::collections::HashMap;

#[derive(Clone, Default)]
pub struct Settings {
    pub proxy: Option<Proxy>,
    /// Hosts that connect directly.
    pub bypass: Vec<String>,
}

/// What a system setting says: a proxy, or a script (PAC) that picks one.
#[derive(Default)]
pub struct Found {
    pub settings: Settings,
    pub script: Option<String>,
}

impl Settings {
    pub fn proxy_for(&self, host: &str) -> Option<Proxy> {
        if is_local(host) || self.bypass.iter().any(|p| bypasses(p, host)) {
            return None;
        }
        self.proxy.clone()
    }

    /// The usual `HTTPS_PROXY` family. They win over the system setting.
    pub fn from_env(var: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let get = |k: &str| var(k).or_else(|| var(&k.to_lowercase())).filter(|v| !v.trim().is_empty());
        let proxy = ["HTTPS_PROXY", "ALL_PROXY", "HTTP_PROXY"].iter().find_map(|k| parse(&get(k)?, "http"))?;
        Some(Self { proxy: Some(proxy), bypass: list(&get("NO_PROXY").unwrap_or_default()) })
    }
}

pub fn is_local(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']);
    host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn bypasses(pattern: &str, host: &str) -> bool {
    let pattern = pattern.trim().to_ascii_lowercase();
    let host = host.to_ascii_lowercase();
    if pattern == "<local>" {
        return !host.contains('.');
    }
    let pattern = pattern.rsplit("://").next().unwrap_or_default();
    let name = pattern.trim_start_matches("*.").trim_start_matches('.');
    if name.contains('*') {
        return glob(name, &host);
    }
    !name.is_empty() && (host == name || host.strip_suffix(name).is_some_and(|h| h.ends_with('.')))
}

fn glob(pattern: &str, host: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == host,
        Some((start, rest)) => host
            .strip_prefix(start)
            .is_some_and(|h| (0..=h.len()).any(|i| h.is_char_boundary(i) && glob(rest, &h[i..]))),
    }
}

fn list(s: &str) -> Vec<String> {
    s.split([',', ';', ' ']).map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned).collect()
}

/// `host:port` or a full address. SOCKS proxies always get the host name: a local lookup can be
/// wrong on the very networks people use a proxy for.
fn parse(addr: &str, scheme: &str) -> Option<Proxy> {
    let addr = addr.trim().trim_end_matches('/');
    let (scheme, rest) = addr.split_once("://").unwrap_or((scheme, addr));
    let scheme = match scheme.to_ascii_lowercase().as_str() {
        "socks" | "socks5" => "socks5h".to_owned(),
        "socks4" => "socks4a".to_owned(),
        s => s.to_owned(),
    };
    if rest.is_empty() || rest.starts_with(':') {
        return None;
    }
    Proxy::new(&format!("{scheme}://{rest}")).ok()
}

/// Windows: `host:port`, or `http=…;https=…;socks=…`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows(proxy: &str, bypass: &str, script: &str) -> Found {
    let proxy = if proxy.contains('=') {
        let by_kind: HashMap<String, &str> =
            proxy.split([';', ' ']).filter_map(|e| e.split_once('=')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v)).collect();
        by_kind
            .get("https")
            .and_then(|a| parse(a, "http"))
            .or_else(|| by_kind.get("socks").and_then(|a| parse(a, "socks5h")))
    } else {
        parse(proxy, "http")
    };
    Found { settings: Settings { proxy, bypass: list(bypass) }, script: filled(script) }
}

/// macOS: what `scutil --proxy` prints.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn macos(text: &str) -> Found {
    let mut values = HashMap::new();
    let mut bypass = Vec::new();
    for (k, v) in text.lines().filter_map(|l| l.trim().split_once(" : ")) {
        if k.parse::<u32>().is_ok() {
            bypass.push(v.to_owned()); // an ExceptionsList item
        } else {
            values.insert(k, v);
        }
    }
    let on = |k: &str| values.get(k) == Some(&"1");
    if on("ExcludeSimpleHostnames") {
        bypass.push("<local>".to_owned());
    }
    let addr = |kind: &str, scheme| {
        if !on(&format!("{kind}Enable")) {
            return None;
        }
        let host = values.get(format!("{kind}Proxy").as_str())?;
        let port = values.get(format!("{kind}Port").as_str())?;
        parse(&format!("{host}:{port}"), scheme)
    };
    let script = if on("ProxyAutoConfigEnable") { values.get("ProxyAutoConfigURLString").and_then(|s| filled(s)) } else { None };
    Found { settings: Settings { proxy: addr("HTTPS", "http").or_else(|| addr("SOCKS", "socks5h")), bypass }, script }
}

/// GNOME and desktops that share its settings: `gsettings list-recursively org.gnome.system.proxy`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn gnome(text: &str) -> Found {
    let values: HashMap<String, &str> = text
        .lines()
        .filter_map(|l| {
            let (schema, rest) = l.trim().split_once(' ')?;
            let (key, value) = rest.split_once(' ')?;
            let kind = schema.strip_prefix("org.gnome.system.proxy")?.trim_start_matches('.');
            Some((format!("{kind}/{key}"), value.trim()))
        })
        .collect();
    let get = |k: &str| values.get(k).map(|v| v.trim_matches('\'')).unwrap_or_default();
    match get("/mode") {
        "manual" => {
            let addr = |kind: &str, scheme| {
                let (host, port) = (get(&format!("{kind}/host")), get(&format!("{kind}/port")));
                if host.is_empty() || port == "0" { None } else { parse(&format!("{host}:{port}"), scheme) }
            };
            let bypass = get("/ignore-hosts").replace(['[', ']', '\''], "");
            let proxy = addr("https", "http").or_else(|| addr("socks", "socks5h"));
            Found { settings: Settings { proxy, bypass: list(&bypass) }, script: None }
        }
        "auto" => Found { script: filled(get("/autoconfig-url")), ..Found::default() },
        _ => Found::default(),
    }
}

/// KDE: the `kioslaverc` file. Addresses look like `http://127.0.0.1 7890`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn kde(text: &str) -> Found {
    let mut values = HashMap::new();
    let mut ours = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            ours = line == "[Proxy Settings]";
        } else if let (true, Some((k, v))) = (ours, line.split_once('=')) {
            values.insert(k.trim(), v.trim());
        }
    }
    let get = |k: &str| values.get(k).copied().unwrap_or_default();
    match get("ProxyType") {
        "1" => {
            let addr = |k: &str, scheme| parse(&get(k).replace(' ', ":"), scheme);
            let proxy = addr("httpsProxy", "http").or_else(|| addr("socksProxy", "socks5h"));
            Found { settings: Settings { proxy, bypass: list(get("NoProxyFor")) }, script: None }
        }
        "2" => Found { script: filled(get("Proxy Config Script")), ..Found::default() },
        _ => Found::default(),
    }
}

/// The proxy a PAC script names, if it runs on this computer. Running the script would need a
/// JavaScript engine; a local proxy is a VPN app, which sorts out what goes where by itself.
pub fn from_script(script: &str) -> Option<Proxy> {
    let words: Vec<&str> =
        script.split(|c: char| c.is_whitespace() || "\"';,".contains(c)).filter(|w| !w.is_empty()).collect();
    words.windows(2).find_map(|w| {
        let scheme = match w[0] {
            "PROXY" | "HTTP" => "http",
            "SOCKS" | "SOCKS5" => "socks5h",
            _ => return None,
        };
        parse(w[1], scheme).filter(|p| is_local(p.host()))
    })
}

fn filled(s: &str) -> Option<String> {
    Some(s.trim()).filter(|s| !s.is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ureq::ProxyProtocol::{Http, Socks5h};

    fn shown(s: &Settings) -> Option<(ureq::ProxyProtocol, String, u16)> {
        s.proxy.as_ref().map(|p| (p.protocol(), p.host().to_owned(), p.port()))
    }

    fn local(kind: ureq::ProxyProtocol, port: u16) -> Option<(ureq::ProxyProtocol, String, u16)> {
        Some((kind, "127.0.0.1".to_owned(), port))
    }

    #[test]
    fn windows_forms() {
        let at = |s: &str| shown(&windows(s, "", "").settings);
        assert_eq!(at("127.0.0.1:7890"), local(Http, 7890));
        assert_eq!(at("http://127.0.0.1:7890"), local(Http, 7890));
        assert_eq!(at("http=127.0.0.1:1;https=127.0.0.1:2;socks=127.0.0.1:3"), local(Http, 2));
        assert_eq!(at("socks=127.0.0.1:10808"), local(Socks5h, 10808));
        assert_eq!(at("http=127.0.0.1:1"), None); // everything we open is https
        assert_eq!(at(""), None);
        assert_eq!(windows("", "", "http://127.0.0.1:1/pac").script.as_deref(), Some("http://127.0.0.1:1/pac"));
    }

    #[test]
    fn bypass_lists() {
        let s = windows("127.0.0.1:7890", "localhost;127.*;10.*;*.lan;example.com;<local>", "").settings;
        for direct in ["127.0.0.1", "10.1.2.3", "nas.lan", "example.com", "printer", "localhost", "[::1]"] {
            assert!(s.proxy_for(direct).is_none(), "{direct}");
        }
        for proxied in ["api.neurokaraoke.com", "notexample.com", "110.1.2.3"] {
            assert!(s.proxy_for(proxied).is_some(), "{proxied}");
        }
    }

    #[test]
    fn environment() {
        let env = |pairs: &'static [(&str, &str)]| {
            Settings::from_env(move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| (*v).to_owned()))
        };
        assert!(env(&[]).is_none());
        assert!(env(&[("HTTPS_PROXY", "")]).is_none());
        assert_eq!(shown(&env(&[("all_proxy", "socks5://127.0.0.1:1080")]).unwrap()), local(Socks5h, 1080));
        let s = env(&[("HTTPS_PROXY", "http://127.0.0.1:8080"), ("NO_PROXY", ".example.com,other.org")]).unwrap();
        assert!(s.proxy_for("a.example.com").is_none() && s.proxy_for("other.org").is_none());
        assert_eq!(shown(&s), local(Http, 8080));
    }

    #[test]
    fn macos_manual_socks_script_and_off() {
        let on = "<dictionary> {\n  ExceptionsList : <array> {\n    0 : 192.168.0.0/16\n    1 : *.local\n  }\n  ExcludeSimpleHostnames : 1\n  HTTPEnable : 1\n  HTTPPort : 7890\n  HTTPProxy : 127.0.0.1\n  HTTPSEnable : 1\n  HTTPSPort : 7891\n  HTTPSProxy : 127.0.0.1\n  SOCKSEnable : 1\n  SOCKSPort : 7892\n  SOCKSProxy : 127.0.0.1\n}";
        let f = macos(on);
        assert_eq!(shown(&f.settings), local(Http, 7891));
        assert!(f.settings.proxy_for("mac.local").is_none() && f.settings.proxy_for("mac").is_none());
        assert!(f.settings.proxy_for("api.neurokaraoke.com").is_some());
        assert_eq!(shown(&macos(&on.replace("HTTPSEnable : 1", "HTTPSEnable : 0")).settings), local(Socks5h, 7892));
        let pac = "<dictionary> {\n  ProxyAutoConfigEnable : 1\n  ProxyAutoConfigURLString : http://127.0.0.1:1089/proxy.pac\n}";
        assert_eq!(macos(pac).script.as_deref(), Some("http://127.0.0.1:1089/proxy.pac"));
        let off = macos("<dictionary> {\n  HTTPEnable : 0\n  HTTPSEnable : 0\n  ProxyAutoConfigEnable : 0\n  SOCKSEnable : 0\n}");
        assert!(off.settings.proxy.is_none() && off.script.is_none());
    }

    #[test]
    fn gnome_modes() {
        let text = "org.gnome.system.proxy autoconfig-url 'http://127.0.0.1/pac'\norg.gnome.system.proxy ignore-hosts ['localhost', '127.0.0.0/8', 'nas.home']\norg.gnome.system.proxy mode 'manual'\norg.gnome.system.proxy.https host '127.0.0.1'\norg.gnome.system.proxy.https port 7890\norg.gnome.system.proxy.socks host ''\norg.gnome.system.proxy.socks port 0";
        let f = gnome(text);
        assert_eq!(shown(&f.settings), local(Http, 7890));
        assert!(f.settings.proxy_for("nas.home").is_none());
        assert!(gnome(&text.replace("'manual'", "'none'")).settings.proxy.is_none());
        assert_eq!(gnome(&text.replace("'manual'", "'auto'")).script.as_deref(), Some("http://127.0.0.1/pac"));
    }

    #[test]
    fn kde_modes() {
        let text = "[Other]\nProxyType=0\n[Proxy Settings]\nNoProxyFor=nas.home\nProxy Config Script=file:///x.pac\nProxyType=1\nhttpsProxy=http://127.0.0.1 7890\nsocksProxy=socks://127.0.0.1 1080\n";
        let f = kde(text);
        assert_eq!(shown(&f.settings), local(Http, 7890));
        assert!(f.settings.proxy_for("nas.home").is_none());
        let socks = text.replace("httpsProxy=http://127.0.0.1 7890", "httpsProxy=");
        assert_eq!(shown(&kde(&socks).settings), local(Socks5h, 1080));
        assert!(kde(&text.replace("ProxyType=1", "ProxyType=0")).settings.proxy.is_none());
        assert_eq!(kde(&text.replace("ProxyType=1", "ProxyType=2")).script.as_deref(), Some("file:///x.pac"));
    }

    #[test]
    fn scripts_only_count_for_a_proxy_on_this_computer() {
        let at = |s| from_script(s).map(|p| (p.protocol(), p.port()));
        assert_eq!(at("function FindProxyForURL(u,h){return \"PROXY 127.0.0.1:7890; DIRECT\";}"), Some((Http, 7890)));
        assert_eq!(at("var proxy = 'SOCKS5 127.0.0.1:1086; SOCKS 127.0.0.1:1086; DIRECT';"), Some((Socks5h, 1086)));
        assert_eq!(at("return \"PROXY proxy.corp.example:8080\";"), None);
        assert_eq!(at("return \"DIRECT\";"), None);
    }
}
