use super::api::PWA_SESSION_COOKIE;
use super::html::{
    handle_html_injection_response, is_html_content_type, is_html_injection_eligible_request,
};
use super::{ProxyContext, is_cross_site_request, json_error};
use crate::state::AppState;
use axum::body::Body;
use axum::extract::ws::{Message as AxumWsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use std::collections::HashSet;
use std::time::Duration;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as TungMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tracing::warn;

const UPSTREAM_WS_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

const WS_FORWARD_HEADERS: &[&str] = &[
    "cookie",
    "authorization",
    "origin",
    "user-agent",
    "accept-language",
    "sec-websocket-protocol",
    "sec-fetch-site",
    "sec-fetch-mode",
    "sec-fetch-dest",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-forwarded-proto",
];

pub(super) async fn proxy_handler(State(ctx): State<ProxyContext>, req: Request) -> Response {
    if is_websocket_upgrade(req.headers()) {
        return handle_websocket_proxy(ctx, req).await;
    }
    handle_http_proxy(ctx, req).await
}

pub(super) fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    let upgrade_ws = headers
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    let conn_upgrade = headers.get_all(header::CONNECTION).iter().any(|val| {
        val.to_str().is_ok_and(|v| {
            v.split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("upgrade"))
        })
    });
    upgrade_ws && conn_upgrade
}

/// Static RFC 7230 hop-by-hop headers plus `host` (rewritten to upstream host).
fn is_static_hop_by_hop_header(name: &HeaderName) -> bool {
    matches!(
        name.as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "host"
    )
}

/// Collect additional hop-by-hop header names nominated via `Connection: ...` per RFC 7230 §6.1.
pub(super) fn connection_nominated_headers(headers: &HeaderMap) -> HashSet<String> {
    let mut nominated = HashSet::new();
    for val in headers.get_all(header::CONNECTION) {
        if let Ok(s) = val.to_str() {
            for token in s.split(',') {
                let name = token.trim().to_ascii_lowercase();
                if !name.is_empty() {
                    nominated.insert(name);
                }
            }
        }
    }
    nominated
}

pub(super) fn should_strip_hop_by_hop(name: &HeaderName, nominated: &HashSet<String>) -> bool {
    is_static_hop_by_hop_header(name) || nominated.contains(name.as_str())
}

/// Single source of truth for deciding whether to inject the shared `t3-pwa` Bearer token
/// onto upstream HTTP or WebSocket requests.
fn resolve_shared_upstream_token(state: &AppState, client_headers: &HeaderMap) -> Option<String> {
    if state.config.auto_login_t3_web
        && !client_headers.contains_key(header::AUTHORIZATION)
        && !is_cross_site_request(client_headers)
    {
        state.cached_t3_access_token()
    } else {
        None
    }
}

/// Apply shared auto-login Bearer auth (stripping stale `t3_session_*` / `t3pwa_session` cookies)
/// and forward the browser's `Host` as `X-Forwarded-Host` (required by T3 Code's origin check).
fn apply_shared_auth_and_forwarded_host(
    out_headers: &mut HeaderMap,
    client_headers: &HeaderMap,
    shared_token: Option<&str>,
) {
    if let Some(tok) = shared_token {
        out_headers.remove(header::COOKIE);
        if let Some(filtered_cookie) = strip_t3_session_cookies(client_headers)
            && let Ok(hv) = HeaderValue::from_str(&filtered_cookie)
        {
            out_headers.insert(header::COOKIE, hv);
        }
        if let Ok(hv) = HeaderValue::from_str(&format!("Bearer {tok}")) {
            out_headers.insert(header::AUTHORIZATION, hv);
        }
    }
    if !out_headers.contains_key("x-forwarded-host")
        && let Some(host) = client_headers.get(header::HOST)
    {
        out_headers.insert(HeaderName::from_static("x-forwarded-host"), host.clone());
    }
}

/// Strip stale `t3_session_*` and `t3pwa_session` cookies when forwarding requests with the
/// shared `t3-pwa` Bearer token so revoked/old browser cookies never interfere with upstream auth.
fn strip_t3_session_cookies(headers: &HeaderMap) -> Option<String> {
    let mut kept = Vec::new();
    for cookie_hdr in headers.get_all(header::COOKIE) {
        if let Ok(raw) = cookie_hdr.to_str() {
            for part in raw.split(';') {
                let trimmed = part.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let name = trimmed.split_once('=').map(|(k, _)| k.trim()).unwrap_or("");
                if name.starts_with("t3_session_") || name == PWA_SESSION_COOKIE {
                    continue;
                }
                kept.push(trimmed.to_string());
            }
        }
    }
    if kept.is_empty() {
        None
    } else {
        Some(kept.join("; "))
    }
}

async fn handle_websocket_proxy(ctx: ProxyContext, req: Request) -> Response {
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str().to_string())
        .unwrap_or_else(|| "/ws".to_string());
    let upstream_ws_url = match ctx.state.config.upstream_ws_url(&path_and_query) {
        Ok(u) => u,
        Err(e) => return json_error(StatusCode::BAD_GATEWAY, e.to_string()),
    };

    let (mut parts, _body) = req.into_parts();
    let client_headers = parts.headers.clone();

    let mut ws_upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &ctx).await {
        Ok(u) => u,
        Err(err) => return err.into_response(),
    };

    let mut upstream_req = match upstream_ws_url.into_client_request() {
        Ok(r) => r,
        Err(e) => return json_error(StatusCode::BAD_GATEWAY, e.to_string()),
    };

    let shared_token = resolve_shared_upstream_token(&ctx.state, &client_headers);
    for raw_name in WS_FORWARD_HEADERS {
        let name = HeaderName::from_static(raw_name);
        if shared_token.is_some() && name == header::COOKIE {
            continue;
        }
        for val in client_headers.get_all(&name) {
            upstream_req.headers_mut().append(name.clone(), val.clone());
        }
    }
    apply_shared_auth_and_forwarded_host(
        upstream_req.headers_mut(),
        &client_headers,
        shared_token.as_deref(),
    );

    // Connect upstream BEFORE completing client upgrade so upstream auth/426/401 errors
    // propagate accurately and the negotiated Sec-WebSocket-Protocol matches upstream verbatim.
    let (upstream_ws, upstream_resp) = match tokio::time::timeout(
        UPSTREAM_WS_CONNECT_TIMEOUT,
        connect_async(upstream_req),
    )
    .await
    {
        Ok(Ok(pair)) => pair,
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(resp))) => {
            let status = StatusCode::from_u16(resp.status().as_u16())
                .unwrap_or(StatusCode::BAD_GATEWAY);
            let body = resp.into_body().unwrap_or_default();
            return (status, body).into_response();
        }
        Ok(Err(err)) => {
            warn!(error = %err, path = %path_and_query, "upstream WebSocket connect failed");
            return json_error(StatusCode::BAD_GATEWAY, format!("upstream ws error: {err}"));
        }
        Err(_) => {
            warn!(path = %path_and_query, "upstream WebSocket connect timed out");
            return json_error(StatusCode::GATEWAY_TIMEOUT, "upstream ws connect timeout");
        }
    };

    if let Some(negotiated_proto) = upstream_resp
        .headers()
        .get(header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        ws_upgrade = ws_upgrade.protocols([negotiated_proto.to_string()]);
    }

    ws_upgrade.on_upgrade(move |client_ws| async move {
        pipe_websockets(client_ws, upstream_ws).await;
    })
}

async fn pipe_websockets(
    client_ws: WebSocket,
    upstream_ws: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
) {
    let (mut client_tx, mut client_rx) = client_ws.split();
    let (mut upstream_tx, mut upstream_rx) = upstream_ws.split();

    let c_to_u = async {
        while let Some(Ok(msg)) = client_rx.next().await {
            let mapped = match msg {
                AxumWsMessage::Text(t) => TungMessage::Text(t.as_str().into()),
                AxumWsMessage::Binary(b) => TungMessage::Binary(b),
                AxumWsMessage::Ping(p) => TungMessage::Ping(p),
                AxumWsMessage::Pong(p) => TungMessage::Pong(p),
                AxumWsMessage::Close(c) => {
                    let frame = c.map(|cf| {
                        tokio_tungstenite::tungstenite::protocol::CloseFrame {
                            code: cf.code.into(),
                            reason: cf.reason.as_str().into(),
                        }
                    });
                    let _ = upstream_tx.send(TungMessage::Close(frame)).await;
                    break;
                }
            };
            if upstream_tx.send(mapped).await.is_err() {
                break;
            }
        }
    };

    let u_to_c = async {
        while let Some(Ok(msg)) = upstream_rx.next().await {
            let mapped = match msg {
                TungMessage::Text(t) => AxumWsMessage::Text(t.as_str().into()),
                TungMessage::Binary(b) => AxumWsMessage::Binary(b),
                TungMessage::Ping(p) => AxumWsMessage::Ping(p),
                TungMessage::Pong(p) => AxumWsMessage::Pong(p),
                TungMessage::Close(c) => {
                    let frame = c.map(|cf| axum::extract::ws::CloseFrame {
                        code: cf.code.into(),
                        reason: cf.reason.as_str().into(),
                    });
                    let _ = client_tx.send(AxumWsMessage::Close(frame)).await;
                    break;
                }
                TungMessage::Frame(_) => continue,
            };
            if client_tx.send(mapped).await.is_err() {
                break;
            }
        }
    };

    tokio::select! {
        _ = c_to_u => {},
        _ = u_to_c => {},
    }
}

async fn handle_http_proxy(ctx: ProxyContext, req: Request) -> Response {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let req_headers = req.headers().clone();
    let eligible_for_html = is_html_injection_eligible_request(&method, &uri, &req_headers);

    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    let upstream_url = format!("{}{}", ctx.state.config.upstream_url, path_and_query);

    let shared_token = resolve_shared_upstream_token(&ctx.state, &req_headers);
    let req_nominated = connection_nominated_headers(&req_headers);

    let mut out_headers = HeaderMap::new();
    for (name, value) in &req_headers {
        if should_strip_hop_by_hop(name, &req_nominated) {
            continue;
        }
        if shared_token.is_some() && *name == header::COOKIE {
            continue;
        }
        if eligible_for_html
            && matches!(
                name.as_str(),
                "if-none-match" | "if-modified-since" | "accept-encoding"
            )
        {
            continue;
        }
        out_headers.append(name.clone(), value.clone());
    }
    apply_shared_auth_and_forwarded_host(&mut out_headers, &req_headers, shared_token.as_deref());
    if eligible_for_html {
        out_headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("identity"));
    }

    let reqwest_method = match reqwest::Method::from_bytes(method.as_str().as_bytes()) {
        Ok(m) => m,
        Err(_) => return json_error(StatusCode::BAD_REQUEST, "invalid HTTP method"),
    };

    let body_stream = req.into_body().into_data_stream();
    let reqwest_body = reqwest::Body::wrap_stream(body_stream);

    let upstream_resp = match ctx
        .proxy_http
        .request(reqwest_method, &upstream_url)
        .headers(out_headers)
        .body(reqwest_body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(err) => {
            warn!(error = %err, %upstream_url, "upstream HTTP proxy request failed");
            return json_error(StatusCode::BAD_GATEWAY, format!("upstream error: {err}"));
        }
    };

    let status = StatusCode::from_u16(upstream_resp.status().as_u16())
        .unwrap_or(StatusCode::BAD_GATEWAY);
    let resp_headers = upstream_resp.headers().clone();

    if eligible_for_html && status == StatusCode::OK && is_html_content_type(&resp_headers) {
        return handle_html_injection_response(status, resp_headers, upstream_resp).await;
    }

    // Stream all non-HTML responses untouched (API JSON, SSE, JS/CSS/fonts, auth redirects/Set-Cookie)
    let resp_nominated = connection_nominated_headers(&resp_headers);
    let mut builder = Response::builder().status(status);
    for (name, value) in &resp_headers {
        if should_strip_hop_by_hop(name, &resp_nominated) {
            continue;
        }
        builder = builder.header(name, value);
    }
    let stream = upstream_resp.bytes_stream();
    builder
        .body(Body::from_stream(stream))
        .unwrap_or_else(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_t3_and_pwa_session_cookies_while_preserving_others() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static(
                "theme=dark; t3_session_3773=old; t3pwa_session=abc; locale=zh-CN",
            ),
        );
        assert_eq!(
            strip_t3_session_cookies(&h).as_deref(),
            Some("theme=dark; locale=zh-CN")
        );

        let mut only_session = HeaderMap::new();
        only_session.insert(
            header::COOKIE,
            HeaderValue::from_static("t3_session_3773=old; t3pwa_session=abc"),
        );
        assert!(strip_t3_session_cookies(&only_session).is_none());
    }

    #[test]
    fn rfc7230_dynamic_connection_headers_and_multi_header_ws_upgrade_detected() {
        let mut h = HeaderMap::new();
        h.append(header::CONNECTION, HeaderValue::from_static("keep-alive"));
        h.append(
            header::CONNECTION,
            HeaderValue::from_static("Upgrade, X-Custom-Hop"),
        );
        h.insert(header::UPGRADE, HeaderValue::from_static("websocket"));

        assert!(is_websocket_upgrade(&h));

        let nominated = connection_nominated_headers(&h);
        assert!(should_strip_hop_by_hop(
            &HeaderName::from_static("x-custom-hop"),
            &nominated
        ));
        assert!(!should_strip_hop_by_hop(&header::CONTENT_TYPE, &nominated));
    }
}
