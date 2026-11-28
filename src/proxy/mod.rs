mod api;
mod forward;
mod html;

use crate::config::{
    ROUTE_IOS_ADAPT, ROUTE_OVERVIEW_SW, ROUTE_PANEL, ROUTE_PWA_PUSH, ROUTE_SW,
    build_proxy_http_client,
};
use crate::state::AppState;
use axum::Router;
use axum::http::header::{self, HeaderName};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use std::sync::{Arc, OnceLock};

const IOS_ADAPT_JS: &str = include_str!("../../assets/ios-adapt.js");
const PWA_PUSH_JS: &str = include_str!("../../assets/pwa-push.js");
const SW_JS: &str = include_str!("../../assets/sw.js");
const OVERVIEW_SW_JS: &str = include_str!("../../assets/overview-sw.js");

#[derive(Clone)]
pub(super) struct ProxyContext {
    pub(super) state: Arc<AppState>,
    pub(super) proxy_http: reqwest::Client,
}

impl ProxyContext {
    fn new(state: Arc<AppState>) -> Self {
        let proxy_http =
            build_proxy_http_client().expect("failed to construct proxy reqwest client");
        Self { state, proxy_http }
    }
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let ctx = ProxyContext::new(state);
    Router::new()
        .route(ROUTE_IOS_ADAPT, get(serve_ios_adapt))
        .route(ROUTE_PWA_PUSH, get(serve_pwa_push))
        .route(ROUTE_SW, get(serve_sw))
        .route(ROUTE_OVERVIEW_SW, get(serve_overview_sw))
        .route(ROUTE_PANEL, get(serve_panel_page))
        .route(api::ROUTE_SESSION, get(api::api_session))
        .route(api::ROUTE_AUTO_PAIR, post(api::api_auto_pair))
        .route(api::ROUTE_PAIR, post(api::api_pair))
        .route(api::ROUTE_LOGOUT, post(api::api_logout))
        .route(api::ROUTE_STATUS, get(api::api_status))
        .route(api::ROUTE_DESKTOP_SETTINGS, get(api::api_desktop_settings))
        .route(api::ROUTE_VAPID_PUBLIC_KEY, get(api::api_vapid_public_key))
        .route(
            api::ROUTE_SUBSCRIPTIONS,
            get(api::api_list_subscriptions).post(api::api_upsert_subscription),
        )
        .route(
            api::ROUTE_SUBSCRIPTION_BY_ID,
            delete(api::api_delete_subscription),
        )
        .route(api::ROUTE_TEST_PUSH, post(api::api_test_push))
        .fallback(forward::proxy_handler)
        .with_state(ctx)
}

async fn serve_ios_adapt() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        IOS_ADAPT_JS,
    )
}

async fn serve_pwa_push() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        PWA_PUSH_JS,
    )
}

async fn serve_sw() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
            (HeaderName::from_static("service-worker-allowed"), "/"),
        ],
        SW_JS,
    )
}

async fn serve_overview_sw() -> impl IntoResponse {
    // Intentionally omit `Service-Worker-Allowed: /` so this worker is strictly confined
    // to `/_t3pwa/overview/` and never controls `/` or root Declarative Web Push clicks.
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        OVERVIEW_SW_JS,
    )
}

async fn serve_panel_page() -> impl IntoResponse {
    static PANEL_HTML: OnceLock<String> = OnceLock::new();
    let html = PANEL_HTML
        .get_or_init(|| {
            format!(
                r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover" />
  <title>T3 Code PWA</title>
  <style>body{{margin:0;background:#09090b;color:#f4f4f5;font-family:-apple-system,system-ui,sans-serif;}}</style>
</head>
<body>
  <script defer src="{ROUTE_PWA_PUSH}"></script>
</body>
</html>"#
            )
        })
        .as_str();
    (
        [
            (header::CACHE_CONTROL, "no-cache"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'",
            ),
        ],
        Html(html),
    )
}

pub(super) fn json_error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, axum::Json(serde_json::json!({ "error": msg.into() }))).into_response()
}

/// Detect cross-site requests via `Sec-Fetch-Site` (Fetch Metadata) with an `Origin` vs
/// `X-Forwarded-Host`/`Host` fallback for browsers/clients omitting Fetch Metadata headers.
pub(super) fn is_cross_site_request(headers: &HeaderMap) -> bool {
    if let Some(sfs) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        let s = sfs.trim();
        return !(s.eq_ignore_ascii_case("same-origin") || s.eq_ignore_ascii_case("none"));
    }

    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let origin = origin.trim();
        if origin.eq_ignore_ascii_case("null") {
            return true;
        }
        let Some(parsed) = url::Url::parse(origin).ok() else {
            return true;
        };
        let Some(origin_host) = parsed.host_str() else {
            return true;
        };
        let origin_authority = match parsed.port() {
            Some(port) => format!("{origin_host}:{port}"),
            None => origin_host.to_string(),
        };
        let target_host = headers
            .get("x-forwarded-host")
            .or_else(|| headers.get(header::HOST))
            .and_then(|v| v.to_str().ok())
            .and_then(|h| h.split(',').next())
            .map(str::trim);

        if let Some(expected_host) = target_host
            && !expected_host.is_empty()
            && !origin_authority.eq_ignore_ascii_case(expected_host)
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::HeaderValue;

    #[test]
    fn cross_site_detection_checks_sec_fetch_site_and_origin_fallback() {
        let mut h = HeaderMap::new();
        h.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert!(is_cross_site_request(&h));

        h.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
        assert!(!is_cross_site_request(&h));

        // Origin fallback when Sec-Fetch-Site is absent
        let mut origin_mismatch = HeaderMap::new();
        origin_mismatch.insert(header::HOST, HeaderValue::from_static("t3.example.com"));
        origin_mismatch.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example.net"),
        );
        assert!(is_cross_site_request(&origin_mismatch));

        let mut origin_match = HeaderMap::new();
        origin_match.insert(header::HOST, HeaderValue::from_static("t3.example.com"));
        origin_match.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://t3.example.com"),
        );
        assert!(!is_cross_site_request(&origin_match));
    }
}
