pub(crate) mod rpc;

use crate::config::http_to_ws_url;
use crate::domain::T3Token;
use crate::t3::rpc::{
    RpcControl, RpcFrame, RpcRequest, extract_stale_sessions_from_chunk, parse_rpc_frames,
};
use anyhow::{Context, Result};
use chrono::{Duration, Utc};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::process::Command;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use tracing::{info, warn};

const OAUTH_GRANT_TOKEN_EXCHANGE: &str = "urn:ietf:params:oauth:grant-type:token-exchange";
const OAUTH_TOKEN_TYPE_BOOTSTRAP: &str = "urn:t3:params:oauth:token-type:environment-bootstrap";
const OAUTH_TOKEN_TYPE_ACCESS: &str = "urn:ietf:params:oauth:token-type:access_token";

pub(crate) const T3_PWA_CLIENT_LABEL: &str = "t3-pwa";
const STALE_T3PWA_CLIENT_LABELS: &[&str] = &[T3_PWA_CLIENT_LABEL, "t3-pwa-web"];
const T3_ORCHESTRATION_WS_PATH: &str = "/ws?orchestrationProtocol=2";
const WS_CONNECT_TIMEOUT_SECS: u64 = 10;

/// Single source of truth for T3 Code OAuth scopes requested by `t3-pwa`.
pub const T3_FULL_SCOPES: &[&str] = &[
    "orchestration:read",
    "orchestration:operate",
    "settings:write",
    "providers:manage",
    "environment:maintain",
    "preview:operate",
    "diagnostics:read",
    "terminal:read",
    "terminal:operate",
    "filesystem:read",
    "filesystem:write",
    "source-control:write",
    "access:read",
    "access:write",
    "relay:read",
    "relay:write",
    "relay:configure",
];

fn t3_scope_string() -> String {
    T3_FULL_SCOPES.join(" ")
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentDescriptor {
    pub environment_id: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub server_version: Option<String>,
    #[serde(default)]
    pub orchestration_protocol_version: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
struct TokenExchangeResponse {
    access_token: String,
    expires_in: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthSessionInfo {
    #[serde(default)]
    authenticated: bool,
    #[serde(default)]
    session_id: Option<String>,
}

/// Deep client encapsulating T3 Code's HTTP auth/environment APIs and authenticated WS transport.
#[derive(Clone)]
pub struct T3Client {
    upstream_url: String,
    http: reqwest::Client,
}

impl T3Client {
    pub fn new(upstream_url: impl Into<String>, http: reqwest::Client) -> Self {
        let cleaned = upstream_url.into().trim_end_matches('/').to_string();
        Self {
            upstream_url: cleaned,
            http,
        }
    }

    /// Connect an authenticated WebSocket stream to T3 Code `/ws?orchestrationProtocol=2`.
    pub(crate) async fn connect_orchestration_ws(
        &self,
        access_token: &str,
    ) -> Result<WebSocketStream<MaybeTlsStream<TcpStream>>> {
        let ws_url = http_to_ws_url(&self.upstream_url, T3_ORCHESTRATION_WS_PATH)?;
        let mut req = ws_url.into_client_request()?;
        req.headers_mut().insert(
            "Authorization",
            format!("Bearer {}", access_token.trim()).parse()?,
        );
        let (ws_stream, _) = tokio::time::timeout(
            std::time::Duration::from_secs(WS_CONNECT_TIMEOUT_SECS),
            connect_async(req),
        )
        .await
        .context("timed out connecting to T3 Code /ws")?
        .context("failed to connect to T3 Code /ws")?;
        Ok(ws_stream)
    }

    pub async fn fetch_environment_descriptor(&self) -> Result<EnvironmentDescriptor> {
        let url = format!("{}/.well-known/t3/environment", self.upstream_url);
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .with_context(|| format!("failed to reach T3 Code at {url}"))?;
        if !resp.status().is_success() {
            anyhow::bail!("T3 Code descriptor endpoint returned HTTP {}", resp.status());
        }
        resp.json::<EnvironmentDescriptor>()
            .await
            .context("failed to parse T3 Code environment descriptor")
    }

    async fn post_token_exchange(
        &self,
        form_fields: &[(&str, &str)],
        action: &str,
    ) -> Result<T3Token> {
        let url = format!("{}/oauth/token", self.upstream_url);
        let resp = self
            .http
            .post(&url)
            .form(form_fields)
            .send()
            .await
            .with_context(|| format!("POST /oauth/token ({action}) failed"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("T3 Code {action} failed (HTTP {status}): {body}");
        }

        let parsed: TokenExchangeResponse =
            resp.json().await.context("invalid /oauth/token JSON")?;
        let expires_at = Utc::now() + Duration::seconds(parsed.expires_in.max(60));
        Ok(T3Token::new(parsed.access_token, Some(expires_at)))
    }

    /// Exchange an official T3 Code one-time pairing token for a bearer access token via `POST /oauth/token`.
    pub(crate) async fn exchange_pairing_token(&self, pairing_token: &str) -> Result<T3Token> {
        let scope = t3_scope_string();
        self.post_token_exchange(
            &[
                ("grant_type", OAUTH_GRANT_TOKEN_EXCHANGE),
                ("subject_token", pairing_token.trim()),
                ("subject_token_type", OAUTH_TOKEN_TYPE_BOOTSTRAP),
                ("requested_token_type", OAUTH_TOKEN_TYPE_ACCESS),
                ("scope", scope.as_str()),
                ("client_label", T3_PWA_CLIENT_LABEL),
                ("client_device_type", "desktop"),
                ("client_os", "macos"),
            ],
            "token exchange",
        )
        .await
    }

    /// Renew an existing T3 Code bearer access token before expiry via `POST /oauth/token`.
    pub(crate) async fn renew_access_token(&self, current_token: &str) -> Result<T3Token> {
        let scope = t3_scope_string();
        self.post_token_exchange(
            &[
                ("grant_type", OAUTH_GRANT_TOKEN_EXCHANGE),
                ("subject_token", current_token.trim()),
                ("subject_token_type", OAUTH_TOKEN_TYPE_ACCESS),
                ("requested_token_type", OAUTH_TOKEN_TYPE_ACCESS),
                ("scope", scope.as_str()),
            ],
            "token renewal",
        )
        .await
    }

    pub(crate) async fn fetch_session_id(&self, access_token: &str) -> Option<String> {
        let url = format!("{}/api/auth/session", self.upstream_url);
        let resp = self
            .http
            .get(&url)
            .header("Authorization", format!("Bearer {}", access_token.trim()))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let info: AuthSessionInfo = resp.json().await.ok()?;
        if info.authenticated {
            info.session_id
        } else {
            None
        }
    }

    async fn revoke_client_session(&self, access_token: &str, session_id: &str) -> Result<bool> {
        let url = format!("{}/api/auth/clients/revoke", self.upstream_url);
        let resp = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {}", access_token.trim()))
            .json(&serde_json::json!({ "sessionId": session_id }))
            .send()
            .await
            .context("POST /api/auth/clients/revoke failed")?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("revoke client session {session_id} failed (HTTP {status}): {body}");
        }
        let val: serde_json::Value = resp.json().await.unwrap_or_default();
        Ok(val.get("revoked").and_then(|v| v.as_bool()).unwrap_or(true))
    }

    /// Query T3 Code's `subscribeAuthAccess` stream once to find all non-current client sessions
    /// labeled `t3-pwa` / `t3-pwa-web`, so refreshing pairing cleans up stale entries in T3 Code.
    async fn list_stale_t3pwa_session_ids(&self, access_token: &str) -> Result<Vec<String>> {
        let ws_stream = self.connect_orchestration_ws(access_token).await?;
        let (mut ws_tx, mut ws_rx) = ws_stream.split();
        let sub_req = RpcRequest::new("1", "subscribeAuthAccess", serde_json::json!({}))
            .to_json_string()?;
        ws_tx.send(Message::Text(sub_req.into())).await?;

        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let Ok(Some(Ok(msg))) = tokio::time::timeout(remaining, ws_rx.next()).await else {
                break;
            };
            let Message::Text(text) = msg else { continue };
            let Ok(frames) = parse_rpc_frames(&text) else {
                continue;
            };
            for frame in frames {
                match frame {
                    RpcFrame::Chunk { request_id, values } => {
                        if let Some(stale) =
                            extract_stale_sessions_from_chunk(&values, STALE_T3PWA_CLIENT_LABELS)
                        {
                            let _ = ws_tx.send(Message::Close(None)).await;
                            return Ok(stale);
                        }
                        let rid = request_id.as_deref().unwrap_or("1");
                        if let Ok(ack) = (RpcControl::Ack { request_id: rid }).to_json_string() {
                            let _ = ws_tx.send(Message::Text(ack.into())).await;
                        }
                    }
                    RpcFrame::Exit { exit, .. } => {
                        let _ = ws_tx.send(Message::Close(None)).await;
                        anyhow::bail!("subscribeAuthAccess exited before snapshot: {exit}");
                    }
                    RpcFrame::ProtocolError { raw } => {
                        let _ = ws_tx.send(Message::Close(None)).await;
                        anyhow::bail!("subscribeAuthAccess protocol error: {raw}");
                    }
                    _ => {}
                }
            }
        }
        let _ = ws_tx.send(Message::Close(None)).await;
        Ok(Vec::new())
    }

    /// Revoke all previous `t3-pwa` client sessions in T3 Code using the newly issued access token.
    pub async fn cleanup_stale_t3pwa_sessions(
        &self,
        new_access_token: &str,
        previous_session_id: Option<&str>,
    ) -> usize {
        let new_session_id = self.fetch_session_id(new_access_token).await;

        let mut targets: Vec<String> = Vec::new();
        if let Some(prev_id) = previous_session_id
            && new_session_id.as_deref() != Some(prev_id)
        {
            targets.push(prev_id.to_string());
        }

        match self.list_stale_t3pwa_session_ids(new_access_token).await {
            Ok(found) => {
                for sid in found {
                    if new_session_id.as_deref() != Some(sid.as_str()) && !targets.contains(&sid) {
                        targets.push(sid);
                    }
                }
            }
            Err(err) => {
                warn!(error = %err, "failed to enumerate stale t3-pwa sessions in T3 Code");
            }
        }

        let mut revoked_count = 0usize;
        for sid in targets {
            match self.revoke_client_session(new_access_token, &sid).await {
                Ok(true) => {
                    info!(session_id = %sid, "revoked previous t3-pwa pairing in T3 Code");
                    revoked_count += 1;
                }
                Ok(false) => {}
                Err(err) => {
                    warn!(session_id = %sid, error = %err, "failed to revoke previous t3-pwa session");
                }
            }
        }
        revoked_count
    }
}

/// Mint an official T3 Code one-time pairing token via the local `t3 pair` CLI with full scopes.
pub(crate) async fn mint_local_t3_pairing_token(
    cli_path: String,
    label: &str,
    ttl: &str,
) -> Result<String> {
    let label = label.to_string();
    let ttl = ttl.to_string();
    let output = tokio::task::spawn_blocking(move || {
        let mut args: Vec<String> = vec!["pair".to_string()];
        for scope in T3_FULL_SCOPES {
            args.push("--scope".to_string());
            args.push((*scope).to_string());
        }
        args.push("--label".to_string());
        args.push(label);
        args.push("--ttl".to_string());
        args.push(ttl);
        Command::new(&cli_path).args(&args).output()
    })
    .await
    .context("spawn_blocking failed")?
    .context("failed to execute t3 pair")?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.status.success() {
        anyhow::bail!("t3 pair exited with {}: {}", output.status, combined.trim());
    }

    extract_pairing_token_from_cli_output(&combined).with_context(|| {
        format!(
            "could not extract pairing token from `t3 pair` output (output length {} chars)",
            combined.len()
        )
    })
}

/// Extract a pairing token from `t3 pair` CLI output (URL query `?token=...`, `#token=...`, or `Token: ...`).
fn extract_pairing_token_from_cli_output(output: &str) -> Option<String> {
    let clean = strip_ansi(output);

    for line in clean.lines() {
        let trimmed = line.trim();
        if let Some(http_idx) = trimmed.find("http://").or_else(|| trimmed.find("https://")) {
            let url_candidate = trimmed[http_idx..]
                .split_whitespace()
                .next()
                .unwrap_or_default();
            if let Ok(parsed) = url::Url::parse(url_candidate) {
                for (k, v) in parsed.query_pairs() {
                    if (k == "token" || k == "pairingToken" || k == "code") && !v.is_empty() {
                        return Some(v.into_owned());
                    }
                }
                if let Some(frag) = parsed.fragment() {
                    for pair in frag.split('&') {
                        if let Some((k, v)) = pair.split_once('=')
                            && (k == "token" || k == "pairingToken" || k == "code")
                            && !v.is_empty()
                        {
                            return Some(v.to_string());
                        }
                    }
                }
            }
        }
        let lower = trimmed.to_ascii_lowercase();
        if (lower.starts_with("token:") || lower.starts_with("pairing token:"))
            && let Some((_, rest)) = trimmed.split_once(':')
        {
            let tok = rest.split_whitespace().next().unwrap_or_default();
            if tok.len() >= 12 {
                return Some(tok.to_string());
            }
        }
    }
    None
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_string_is_derived_from_t3_full_scopes() {
        let joined = t3_scope_string();
        let parts: Vec<&str> = joined.split_whitespace().collect();
        assert_eq!(parts, T3_FULL_SCOPES);
    }

    #[test]
    fn extract_token_from_cli_output_handles_url_and_ansi() {
        let sample = "\x1b[32mPair URL:\x1b[0m http://127.0.0.1:3773/pair?token=t3p_abc123XYZ789\n";
        assert_eq!(
            extract_pairing_token_from_cli_output(sample).as_deref(),
            Some("t3p_abc123XYZ789")
        );

        let sample2 = "https://pwa.example.com/pair#token=fragTok_99887766\n";
        assert_eq!(
            extract_pairing_token_from_cli_output(sample2).as_deref(),
            Some("fragTok_99887766")
        );

        let sample3 = "Pairing token: tok_plain_1234567890\n";
        assert_eq!(
            extract_pairing_token_from_cli_output(sample3).as_deref(),
            Some("tok_plain_1234567890")
        );
    }
}
