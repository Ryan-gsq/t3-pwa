use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use url::Url;

const DEFAULT_API_TIMEOUT: Duration = Duration::from_secs(15);
const DEFAULT_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_PROXY_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Canonical internal `/_t3pwa/*` asset & panel routes (Single Source of Truth across config and proxy).
pub const ROUTE_IOS_ADAPT: &str = "/_t3pwa/ios-adapt.js";
pub const ROUTE_PWA_PUSH: &str = "/_t3pwa/pwa-push.js";
pub const ROUTE_SW: &str = "/_t3pwa/sw.js";
pub const ROUTE_OVERVIEW_SW: &str = "/_t3pwa/overview/sw.js";
pub const ROUTE_PANEL: &str = "/_t3pwa/panel";

/// Default VAPID contact subject when neither `push_subject` nor a subscriber HTTPS origin is available.
pub const DEFAULT_PUSH_SUBJECT: &str = "https://github.com/Ryan-gsq/t3-pwa";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Local listen address for the reverse proxy (default: 0.0.0.0:3774).
    pub listen_addr: String,
    /// Upstream T3 Code HTTP server base URL (default: http://127.0.0.1:3773).
    pub upstream_url: String,
    /// Path to T3 Code CLI used for local pairing (`t3 pair`).
    pub t3_cli_path: Option<String>,
    /// Optional VAPID contact subject (`mailto:...` or `https://...`). When omitted, each
    /// subscription automatically uses its own detected HTTPS origin.
    pub push_subject: Option<String>,
    /// Data directory for config, subscriptions, and fallback 0600 secrets.
    pub data_dir: PathBuf,
    /// Whether to store sensitive secrets in macOS Keychain (true on macOS by default).
    pub use_keychain: bool,
    /// Notification triggers.
    pub notify_on_completion: bool,
    pub notify_on_failure: bool,
    pub notify_on_attention: bool,
    /// Send a silent, fixed-tag task count overview push (`tag: "t3-status-overview"`)
    /// whenever running/attention/failed counts change, keeping iOS/Android overview & badge live.
    pub notify_status_overview: bool,
    /// Debounce window (seconds) to coalesce rapid task count changes into a single silent overview push.
    pub status_overview_debounce_secs: u64,
    /// Require manual 8-char pairing code from macOS menu bar before PWA push setup (default: false => auto-pair on connect).
    pub require_pwa_pairing_code: bool,
    /// Automatically inject the shared `t3-pwa` Bearer token (and strip stale `t3_session_*` cookies)
    /// on same-origin HTTP/WS proxy requests to upstream T3 Code (default: true).
    pub auto_login_t3_web: bool,
    /// Optional explicit path to T3 Code userdata directory (defaults to ~/.t3/userdata) for desktop settings sync.
    pub t3_userdata_dir: Option<PathBuf>,
    /// UI & notification language preference (`auto`, `en`, `zh`; `auto` detects OS locale and falls back to `en`).
    pub language: String,
    /// Optional fixed pairing code for automated/testing environments (normally generated randomly).
    pub static_pairing_code: Option<String>,
    /// Optional upstream T3 access token supplied via `T3_PWA_UPSTREAM_TOKEN` (never persisted to config.toml).
    #[serde(skip)]
    pub upstream_token_override: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            listen_addr: "0.0.0.0:3774".to_string(),
            upstream_url: "http://127.0.0.1:3773".to_string(),
            t3_cli_path: default_t3_cli_path(),
            push_subject: None,
            data_dir: default_data_dir(),
            use_keychain: cfg!(target_os = "macos"),
            notify_on_completion: true,
            notify_on_failure: true,
            notify_on_attention: true,
            notify_status_overview: true,
            status_overview_debounce_secs: 3,
            require_pwa_pairing_code: false,
            auto_login_t3_web: true,
            t3_userdata_dir: default_t3_userdata_dir(),
            language: "auto".to_string(),
            static_pairing_code: None,
            upstream_token_override: None,
        }
    }
}

pub fn default_data_dir() -> PathBuf {
    if let Some(base) = dirs::data_dir() {
        base.join("t3-pwa")
    } else if let Some(home) = dirs::home_dir() {
        home.join(".t3-pwa")
    } else {
        PathBuf::from(".t3-pwa")
    }
}

pub fn default_config_path() -> PathBuf {
    default_data_dir().join("config.toml")
}

fn default_t3_cli_path() -> Option<String> {
    let home = dirs::home_dir()?;
    #[cfg(windows)]
    let candidates = [".t3/bin/t3.exe", ".t3/bin/t3.cmd", ".t3/bin/t3"];
    #[cfg(not(windows))]
    let candidates = [".t3/bin/t3"];

    candidates
        .into_iter()
        .map(|rel| home.join(rel))
        .find(|p| p.exists())
        .map(|p| p.to_string_lossy().into_owned())
}

/// Returns whether a desktop GUI display session is available for showing the native system tray.
/// On macOS and Windows this is `true`; on Linux/Unix it checks `DISPLAY` / `WAYLAND_DISPLAY`.
pub fn has_desktop_display() -> bool {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        true
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    }
}

/// Detect raw OS UI locale tag (e.g. `zh_CN.UTF-8`, `zh-Hans-CN`, `en-US`) once per process.
/// Returns `None` when no locale could be determined (callers fall back to English).
pub fn detect_system_locale() -> Option<&'static str> {
    static DETECTED: OnceLock<Option<String>> = OnceLock::new();
    DETECTED
        .get_or_init(detect_system_locale_uncached)
        .as_deref()
}

fn detect_system_locale_uncached() -> Option<String> {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty()
                && !trimmed.eq_ignore_ascii_case("C")
                && !trimmed.eq_ignore_ascii_case("POSIX")
            {
                return Some(trimmed.to_string());
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleLanguages"])
            .output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let cleaned = line
                    .trim()
                    .trim_matches(|c| matches!(c, '(' | ')' | ',' | '"'));
                if !cleaned.is_empty() {
                    return Some(cleaned.to_string());
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(out) = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "(Get-UICulture).Name",
            ])
            .output()
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }

    None
}

fn normalize_language_str(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "en" | "en-us" | "en-gb" | "english" => "en".to_string(),
        "zh" | "zh-cn" | "zh-tw" | "zh-hk" | "zh-hans" | "zh-hant" | "chinese" => "zh".to_string(),
        _ => "auto".to_string(),
    }
}

fn default_t3_userdata_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".t3/userdata"))
}

fn parse_env_bool(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Canonical HTTP -> WebSocket URL conversion shared by proxy and upstream T3 client.
pub fn http_to_ws_url(base_http_url: &str, path_and_query: &str) -> Result<String> {
    let mut url = Url::parse(base_http_url)?;
    match url.scheme() {
        "http" => url
            .set_scheme("ws")
            .map_err(|_| anyhow::anyhow!("failed to set ws scheme"))?,
        "https" => url
            .set_scheme("wss")
            .map_err(|_| anyhow::anyhow!("failed to set wss scheme"))?,
        other => anyhow::bail!("unsupported upstream scheme: {other}"),
    }
    let base = url.as_str().trim_end_matches('/');
    if path_and_query.starts_with('/') {
        Ok(format!("{base}{path_and_query}"))
    } else {
        Ok(format!("{base}/{path_and_query}"))
    }
}

/// Canonical deep-link URL formatter for T3 Code threads (used across config and Web Push payloads).
pub fn format_thread_navigate_url(
    public_origin: &str,
    environment_id: Option<&str>,
    thread_id: &str,
) -> String {
    let base = public_origin.trim_end_matches('/');
    match environment_id {
        Some(env_id) if !env_id.is_empty() => format!("{base}/{env_id}/{thread_id}"),
        _ => format!("{base}/"),
    }
}

/// Canonical root URL for the public PWA origin.
pub fn format_root_navigate_url(public_origin: &str) -> String {
    format!("{}/", public_origin.trim_end_matches('/'))
}

/// Canonical HTTP client for upstream T3 API calls and Web Push delivery (15s timeout).
pub fn build_api_http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(DEFAULT_API_TIMEOUT)
        .build()
        .context("failed to build API HTTP client")
}

/// Canonical HTTP client for short reachability probes such as `t3-pwa status` (5s timeout).
pub fn build_probe_http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(DEFAULT_PROBE_TIMEOUT)
        .build()
        .context("failed to build probe HTTP client")
}

/// Canonical HTTP client for transparent reverse proxying (no redirects, no automatic decompression,
/// bounded connect timeout while allowing long-lived SSE response streams).
pub fn build_proxy_http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(DEFAULT_PROXY_CONNECT_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .build()
        .context("failed to build reverse proxy HTTP client")
}

impl AppConfig {
    pub fn load(path: Option<&Path>) -> Result<Self> {
        Self::load_with_env(path, |key| std::env::var(key).ok())
    }

    pub fn load_with_env<F>(path: Option<&Path>, env_get: F) -> Result<Self>
    where
        F: Fn(&str) -> Option<String>,
    {
        let mut cfg = Self::default();
        let config_path = path.map(PathBuf::from).unwrap_or_else(default_config_path);

        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)
                .with_context(|| format!("failed to read config file {}", config_path.display()))?;
            cfg = toml::from_str(&content)
                .with_context(|| format!("failed to parse TOML config {}", config_path.display()))?;
        }

        // Single source of truth for all `T3_PWA_*` environment overrides.
        if let Some(v) = env_get("T3_PWA_LISTEN_ADDR").filter(|s| !s.trim().is_empty()) {
            cfg.listen_addr = v;
        }
        if let Some(v) = env_get("T3_PWA_UPSTREAM_URL").filter(|s| !s.trim().is_empty()) {
            cfg.upstream_url = v;
        }
        if let Some(v) = env_get("T3_PWA_DATA_DIR").filter(|s| !s.trim().is_empty()) {
            cfg.data_dir = PathBuf::from(v);
        }
        if let Some(v) = env_get("T3_PWA_USE_KEYCHAIN") {
            match parse_env_bool(&v) {
                Some(flag) => cfg.use_keychain = flag,
                None => tracing::warn!(
                    value = %v,
                    "ignoring unrecognized boolean value for T3_PWA_USE_KEYCHAIN"
                ),
            }
        }
        if let Some(v) = env_get("T3_PWA_PAIRING_CODE").filter(|s| !s.trim().is_empty()) {
            cfg.static_pairing_code = Some(v);
        }
        if let Some(v) = env_get("T3_PWA_UPSTREAM_TOKEN") {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                cfg.upstream_token_override = Some(trimmed.to_string());
            }
        }
        if let Some(v) = env_get("T3_PWA_LANGUAGE").filter(|s| !s.trim().is_empty()) {
            cfg.language = normalize_language_str(&v);
        }

        cfg.normalize_and_validate()?;
        Ok(cfg)
    }

    pub fn save_default_if_missing(&self, path: Option<&Path>) -> Result<PathBuf> {
        let config_path = path
            .map(PathBuf::from)
            .unwrap_or_else(|| self.data_dir.join("config.toml"));
        if !config_path.exists() {
            return self.save(Some(&config_path));
        }
        Ok(config_path)
    }

    pub fn save(&self, path: Option<&Path>) -> Result<PathBuf> {
        let config_path = path
            .map(PathBuf::from)
            .unwrap_or_else(|| self.data_dir.join("config.toml"));
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let rendered = toml::to_string_pretty(self)?;
        std::fs::write(&config_path, rendered)?;
        Ok(config_path)
    }

    pub fn normalize_and_validate(&mut self) -> Result<()> {
        let _: SocketAddr = self
            .listen_addr
            .parse()
            .with_context(|| format!("invalid listen_addr: {}", self.listen_addr))?;
        let upstream = Url::parse(&self.upstream_url)
            .with_context(|| format!("invalid upstream_url: {}", self.upstream_url))?;
        if !matches!(upstream.scheme(), "http" | "https") {
            anyhow::bail!("upstream_url must use http or https");
        }
        self.upstream_url = self.upstream_url.trim_end_matches('/').to_string();
        if let Some(subject) = self.push_subject.as_mut() {
            let trimmed = subject.trim().trim_end_matches('/').to_string();
            if trimmed.is_empty() {
                self.push_subject = None;
            } else {
                *subject = trimmed;
            }
        }
        self.language = normalize_language_str(&self.language);
        Ok(())
    }

    pub fn upstream_ws_url(&self, path_and_query: &str) -> Result<String> {
        http_to_ws_url(&self.upstream_url, path_and_query)
    }

    pub fn resolve_t3_cli_path(&self) -> Result<String> {
        self.t3_cli_path
            .clone()
            .or_else(default_t3_cli_path)
            .context("T3 Code CLI not found (set t3_cli_path or install ~/.t3/bin/t3)")
    }

    pub fn resolve_t3_userdata_dir(&self) -> Option<PathBuf> {
        self.t3_userdata_dir
            .clone()
            .or_else(default_t3_userdata_dir)
    }

    pub fn local_origin_url(&self) -> String {
        let host_port = self
            .listen_addr
            .replace("0.0.0.0:", "127.0.0.1:")
            .replace("[::]:", "[::1]:");
        format!("http://{host_port}")
    }

    pub fn local_panel_url(&self) -> String {
        format!("{}{ROUTE_PANEL}", self.local_origin_url())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn upstream_ws_url_converts_schemes() {
        let http_cfg = AppConfig {
            upstream_url: "http://127.0.0.1:3773".to_string(),
            ..Default::default()
        };
        assert_eq!(
            http_cfg
                .upstream_ws_url("/ws?orchestrationProtocol=2")
                .unwrap(),
            "ws://127.0.0.1:3773/ws?orchestrationProtocol=2"
        );

        let https_cfg = AppConfig {
            upstream_url: "https://t3.example.com".to_string(),
            ..Default::default()
        };
        assert_eq!(
            https_cfg.upstream_ws_url("/ws").unwrap(),
            "wss://t3.example.com/ws"
        );
    }

    #[test]
    fn format_thread_navigate_url_formats_deep_link() {
        assert_eq!(
            format_thread_navigate_url(
                "https://pwa.example.com/",
                Some("env-1"),
                "thread-2"
            ),
            "https://pwa.example.com/env-1/thread-2"
        );
        assert_eq!(
            format_thread_navigate_url("https://pwa.example.com", None, "thread-2"),
            "https://pwa.example.com/"
        );
    }

    #[test]
    fn load_with_env_applies_all_overrides_and_normalizes() {
        let env: HashMap<&str, &str> = HashMap::from([
            ("T3_PWA_LISTEN_ADDR", "127.0.0.1:4000"),
            ("T3_PWA_UPSTREAM_URL", "http://127.0.0.1:3999/"),
            ("T3_PWA_DATA_DIR", "/tmp/t3pwa-custom"),
            ("T3_PWA_USE_KEYCHAIN", "False"),
            ("T3_PWA_PAIRING_CODE", "ABCD-1234"),
            ("T3_PWA_UPSTREAM_TOKEN", "  tok-env-123  "),
        ]);
        let missing_path = PathBuf::from("/nonexistent/t3-pwa-test-config.toml");
        let cfg = AppConfig::load_with_env(Some(&missing_path), |k| {
            env.get(k).map(|v| (*v).to_string())
        })
        .unwrap();

        assert_eq!(cfg.listen_addr, "127.0.0.1:4000");
        assert_eq!(cfg.upstream_url, "http://127.0.0.1:3999");
        assert_eq!(cfg.data_dir, PathBuf::from("/tmp/t3pwa-custom"));
        assert!(!cfg.use_keychain);
        assert_eq!(cfg.static_pairing_code.as_deref(), Some("ABCD-1234"));
        assert_eq!(cfg.upstream_token_override.as_deref(), Some("tok-env-123"));
        assert_eq!(cfg.local_panel_url(), "http://127.0.0.1:4000/_t3pwa/panel");
    }

    #[test]
    fn local_panel_url_maps_wildcard_bind_addresses_to_loopback() {
        let ipv4 = AppConfig {
            listen_addr: "0.0.0.0:3774".to_string(),
            ..Default::default()
        };
        assert_eq!(ipv4.local_panel_url(), "http://127.0.0.1:3774/_t3pwa/panel");

        let ipv6 = AppConfig {
            listen_addr: "[::]:3774".to_string(),
            ..Default::default()
        };
        assert_eq!(ipv6.local_panel_url(), "http://[::1]:3774/_t3pwa/panel");
    }
}
