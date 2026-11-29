//! Process-wide proxy configuration.
//!
//! Every HTTP client in the workspace is built by [`crate::Http::new`], so one
//! global setting covers installs, Modrinth, runtimes and pack downloads.

use std::sync::{OnceLock, RwLock};

use crate::http::SourceError;

/// How outgoing requests pick a proxy.
///
/// There is no "follow the system" mode: the Windows environment carries no
/// proxy variables, and the desktop shell has no terminal, so that mode would
/// silently behave like a direct connection. Users pick a direct connection,
/// HTTP or SOCKS5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProxyMode {
    /// Never use a proxy, even when the environment asks for one.
    #[default]
    None,
    /// Explicit HTTP proxy, e.g. `http://127.0.0.1:7890`.
    Http,
    /// Explicit SOCKS5 proxy, e.g. `socks5://127.0.0.1:7890`.
    Socks5,
}

impl ProxyMode {
    pub fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Http => "http",
            Self::Socks5 => "socks5",
        }
    }

    /// `system` and `env` are old settings files; they fall back to a direct
    /// connection because the launcher no longer reads proxy variables.
    pub fn from_key(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "system" | "env" | "none" | "off" | "direct" => Some(Self::None),
            "http" | "https" => Some(Self::Http),
            "socks5" | "socks" => Some(Self::Socks5),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct NetworkConfig {
    pub mode: ProxyMode,
    /// Proxy URL; ignored unless the mode is `http` or `socks5`.
    pub url: Option<String>,
    /// Optional proxy account. Credentials live beside the URL instead of
    /// inside it so error messages can print the URL safely.
    pub username: Option<String>,
    pub password: Option<String>,
}

impl NetworkConfig {
    pub fn from_parts(mode: &str, url: Option<&str>) -> Self {
        Self::from_parts_auth(mode, url, None, None)
    }

    pub fn from_parts_auth(mode: &str, url: Option<&str>, username: Option<&str>, password: Option<&str>) -> Self {
        let mode = ProxyMode::from_key(mode).unwrap_or_default();
        let url = url.map(str::trim).filter(|url| !url.is_empty());
        let username = username.map(str::trim).filter(|name| !name.is_empty());
        Self {
            mode,
            url: url.map(|url| with_scheme(mode, url)),
            // A password without a name cannot be sent by any of the schemes.
            username: username.map(str::to_string),
            password: username.and_then(|_| password.map(str::to_string).filter(|value| !value.is_empty())),
        }
    }
}

/// Accept `127.0.0.1:7890` and other scheme-less input.
fn with_scheme(mode: ProxyMode, url: &str) -> String {
    if url.contains("://") {
        return url.to_string();
    }
    match mode {
        ProxyMode::Socks5 => format!("socks5://{url}"),
        _ => format!("http://{url}"),
    }
}

/// A proxy must name a scheme matching the selected mode and a host. The port
/// may be omitted: reqwest uses the scheme's default (80/443/1080), and V10
/// accepted such URLs. Credentials are kept in the separate fields, so userinfo
/// in the URL is refused rather than silently becoming the proxy identity.
fn valid_proxy_url(url: &str, mode: ProxyMode) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let scheme_ok = match mode {
        ProxyMode::Http => matches!(parsed.scheme(), "http" | "https"),
        ProxyMode::Socks5 => parsed.scheme() == "socks5",
        ProxyMode::None => false,
    };
    scheme_ok
        && parsed.host_str().is_some_and(|host| !host.is_empty())
        && parsed.username().is_empty()
        && parsed.password().is_none()
}

static CONFIG: OnceLock<RwLock<NetworkConfig>> = OnceLock::new();

fn config() -> &'static RwLock<NetworkConfig> {
    CONFIG.get_or_init(|| RwLock::new(NetworkConfig::default()))
}

pub fn set_network_config(next: NetworkConfig) {
    if let Ok(mut slot) = config().write() {
        *slot = next;
    }
}

pub fn network_config() -> NetworkConfig {
    config().read().map(|slot| slot.clone()).unwrap_or_default()
}

/// Apply the global proxy to a client builder.
pub fn apply_proxy(builder: reqwest::blocking::ClientBuilder) -> Result<reqwest::blocking::ClientBuilder, SourceError> {
    apply_proxy_with(builder, &network_config())
}

/// Same, for one explicit configuration. Tests use this so they do not have to
/// mutate the process-wide setting while other tests build clients.
fn apply_proxy_with(
    builder: reqwest::blocking::ClientBuilder,
    config: &NetworkConfig,
) -> Result<reqwest::blocking::ClientBuilder, SourceError> {
    match config.mode {
        ProxyMode::None => Ok(builder.no_proxy()),
        ProxyMode::Http | ProxyMode::Socks5 => {
            // A proxy mode without an address must not fall back to reqwest's
            // environment detection: this launcher has no "follow the system"
            // mode, so no address means a direct connection.
            let Some(url) = config.url.as_deref() else {
                return Ok(builder.no_proxy());
            };
            if !valid_proxy_url(url, config.mode) {
                return Err(SourceError::Proxy {
                    url: url.to_string(),
                    message: "expected http(s) or socks5 with an explicit host and no URL credentials"
                        .to_string(),
                });
            }
            let mut proxy = reqwest::Proxy::all(url).map_err(|error| SourceError::Proxy {
                url: url.to_string(),
                message: error.to_string(),
            })?;
            // `basic_auth` writes the account into the proxy URL, which is
            // what both the HTTP tunnel and the SOCKS5 handshake read.
            if let Some(username) = config.username.as_deref() {
                proxy = proxy.basic_auth(username, config.password.as_deref().unwrap_or_default());
            }
            Ok(builder.proxy(proxy))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_modes() {
        assert_eq!(ProxyMode::from_key("SOCKS5"), Some(ProxyMode::Socks5));
        assert_eq!(ProxyMode::from_key("off"), Some(ProxyMode::None));
        assert_eq!(ProxyMode::from_key("bogus"), None);
    }

    #[test]
    fn old_system_settings_become_a_direct_connection() {
        assert_eq!(ProxyMode::from_key("system"), Some(ProxyMode::None));
        assert_eq!(ProxyMode::from_key("env"), Some(ProxyMode::None));
        assert_eq!(ProxyMode::default(), ProxyMode::None);
        assert_eq!(ProxyMode::default().key(), "none");
    }

    #[test]
    fn adds_missing_scheme() {
        let config = NetworkConfig::from_parts("socks5", Some(" 127.0.0.1:1080 "));
        assert_eq!(config.url.as_deref(), Some("socks5://127.0.0.1:1080"));
        let config = NetworkConfig::from_parts("http", Some("http://proxy.example:8080"));
        assert_eq!(config.url.as_deref(), Some("http://proxy.example:8080"));
        let config = NetworkConfig::from_parts("none", Some("  "));
        assert!(config.url.is_none());
    }

    #[test]
    fn keeps_credentials_out_of_the_url() {
        let config = NetworkConfig::from_parts_auth("socks5", Some("127.0.0.1:1080"), Some("  user  "), Some("secret"));
        assert_eq!(config.url.as_deref(), Some("socks5://127.0.0.1:1080"));
        assert_eq!(config.username.as_deref(), Some("user"));
        assert_eq!(config.password.as_deref(), Some("secret"));

        // A password without a user name is never sent.
        let config = NetworkConfig::from_parts_auth("http", Some("127.0.0.1:7890"), Some(" "), Some("secret"));
        assert!(config.username.is_none());
        assert!(config.password.is_none());
    }

    #[test]
    fn builds_a_client_with_proxy_credentials() {
        // No global setting here: mutating it raced with other tests that build
        // clients against a local server.
        let config = NetworkConfig::from_parts_auth("http", Some("127.0.0.1:7890"), Some("user"), Some("pa:ss@word"));
        let builder = apply_proxy_with(reqwest::blocking::Client::builder(), &config).expect("proxy setup");
        assert!(builder.build().is_ok());
    }

    #[test]
    fn a_proxy_mode_without_an_address_stays_direct() {
        let config = NetworkConfig::from_parts("http", Some("  "));
        assert!(config.url.is_none());
        assert!(apply_proxy_with(reqwest::blocking::Client::builder(), &config).is_ok());
    }

    #[test]
    fn invalid_proxy_urls_are_refused() {
        assert!(valid_proxy_url("http://127.0.0.1:7890", ProxyMode::Http));
        assert!(valid_proxy_url("socks5://proxy.example:1080", ProxyMode::Socks5));
        assert!(!valid_proxy_url("http://127.0.0.1:7890", ProxyMode::Socks5));
        assert!(!valid_proxy_url("socks5://proxy.example:1080", ProxyMode::Http));
        assert!(!valid_proxy_url("http://user:pw@proxy.example:8080", ProxyMode::Http));
        // A missing port uses the scheme default and is accepted.
        assert!(valid_proxy_url("http://proxy.example", ProxyMode::Http));
        assert!(!valid_proxy_url("ftp://proxy.example:21", ProxyMode::Http));
        let config = NetworkConfig::from_parts("http", Some("http://user:pw@proxy.example:8080"));
        assert!(apply_proxy_with(reqwest::blocking::Client::builder(), &config).is_err());
    }
}
