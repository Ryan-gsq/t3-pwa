use super::{ProxyContext, is_cross_site_request, json_error};
use crate::domain::{
    Language, LanguagePreference, ListenerPhase, PublicSubscriptionSummary, SubscriptionChannel,
    SubscriptionMode,
};
use crate::state::AppState;
use crate::webpush::validate_subscription_keys;
use axum::extract::{FromRequestParts, Path, State};
use axum::http::header::{self, HeaderValue};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub(super) const PWA_SESSION_COOKIE: &str = "t3pwa_session";
const PWA_SESSION_MAX_AGE_SECS: u64 = 30 * 24 * 3600;
const DESKTOP_SETTINGS_STORAGE_KEY: &str = "t3code:client-settings:v1";

pub(super) const ROUTE_SESSION: &str = "/_t3pwa/api/session";
pub(super) const ROUTE_AUTO_PAIR: &str = "/_t3pwa/api/auto-pair";
pub(super) const ROUTE_PAIR: &str = "/_t3pwa/api/pair";
pub(super) const ROUTE_LOGOUT: &str = "/_t3pwa/api/logout";
pub(super) const ROUTE_STATUS: &str = "/_t3pwa/api/status";
pub(super) const ROUTE_DESKTOP_SETTINGS: &str = "/_t3pwa/api/desktop-settings";
pub(super) const ROUTE_VAPID_PUBLIC_KEY: &str = "/_t3pwa/api/vapid-public-key";
pub(super) const ROUTE_SUBSCRIPTIONS: &str = "/_t3pwa/api/subscriptions";
pub(super) const ROUTE_SUBSCRIPTION_BY_ID: &str = "/_t3pwa/api/subscriptions/{id}";
pub(super) const ROUTE_TEST_PUSH: &str = "/_t3pwa/api/test-push";

/// Compile-time authentication guard for all protected `/_t3pwa/api/*` endpoints.
pub(super) struct AuthenticatedPwa;

impl FromRequestParts<ProxyContext> for AuthenticatedPwa {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        ctx: &ProxyContext,
    ) -> Result<Self, Self::Rejection> {
        if is_pwa_authenticated(&ctx.state, &parts.headers) {
            Ok(Self)
        } else {
            Err(json_error(StatusCode::UNAUTHORIZED, "unauthorized"))
        }
    }
}

fn extract_pwa_token(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        && let Some(token) = auth.strip_prefix("Bearer ")
    {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    if let Some(tok) = headers
        .get("x-t3pwa-token")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(tok.to_string());
    }
    for cookie_hdr in headers.get_all(header::COOKIE) {
        if let Ok(raw) = cookie_hdr.to_str() {
            for part in raw.split(';') {
                if let Some((k, v)) = part.trim().split_once('=')
                    && k.trim() == PWA_SESSION_COOKIE
                    && !v.trim().is_empty()
                {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

fn is_pwa_authenticated(state: &AppState, headers: &HeaderMap) -> bool {
    let Some(token) = extract_pwa_token(headers) else {
        return false;
    };
    state.verify_pwa_session(&token)
}

fn request_is_https(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|p| {
            p.split(',')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("https")
        })
}

fn build_session_cookie(value: &str, max_age_secs: u64, headers: &HeaderMap) -> String {
    let secure_attr = if request_is_https(headers) {
        "; Secure"
    } else {
        ""
    };
    format!(
        "{PWA_SESSION_COOKIE}={value}; Path=/_t3pwa/api; HttpOnly; SameSite=Strict; Max-Age={max_age_secs}{secure_attr}"
    )
}

fn ok_with_session_cookie(value: &str, max_age_secs: u64, headers: &HeaderMap) -> Response {
    let cookie = build_session_cookie(value, max_age_secs, headers);
    let mut resp = axum::Json(OkResponse { ok: true }).into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().append(header::SET_COOKIE, val);
    }
    resp
}

fn issue_session_cookie_response(ctx: &ProxyContext, headers: &HeaderMap) -> Response {
    let token = match ctx.state.issue_pwa_session() {
        Ok(t) => t,
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    ok_with_session_cookie(&token, PWA_SESSION_MAX_AGE_SECS, headers)
}

// --- Typed API DTOs ---

#[derive(Serialize)]
struct OkResponse {
    ok: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionResponse {
    authenticated: bool,
    auto_pair: bool,
    language: Language,
    language_preference: LanguagePreference,
}

#[derive(Deserialize)]
pub(super) struct PairRequest {
    code: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusResponse {
    listener_connected: bool,
    listener_state: ListenerPhase,
    environment_label: Option<String>,
    last_sequence: Option<u64>,
    running_count: usize,
    pending_attention_count: usize,
    failed_count: usize,
    active_thread_count: usize,
    subscription_count: usize,
    last_push_summary: Option<String>,
    language: Language,
    language_preference: LanguagePreference,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopSettingsResponse {
    storage_key: &'static str,
    client_settings: serde_json::Value,
    updated_at: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VapidPublicKeyResponse {
    public_key: String,
}

#[derive(Serialize)]
struct SubscriptionsListResponse {
    subscriptions: Vec<PublicSubscriptionSummary>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UpsertSubscriptionRequest {
    subscription: WebPushSubscriptionJson,
    #[serde(default = "default_mode")]
    mode: String,
    #[serde(default = "default_channel")]
    channel: String,
    #[serde(default = "default_device_label")]
    device_label: String,
}

fn default_mode() -> String {
    SubscriptionMode::Declarative.as_str().to_string()
}

fn default_channel() -> String {
    SubscriptionChannel::All.as_str().to_string()
}

fn default_device_label() -> String {
    "iOS PWA".to_string()
}

#[derive(Deserialize)]
struct WebPushSubscriptionJson {
    endpoint: String,
    keys: WebPushKeysJson,
}

#[derive(Deserialize)]
struct WebPushKeysJson {
    p256dh: String,
    auth: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UpsertSubscriptionResponse {
    id: String,
    mode: SubscriptionMode,
    channel: SubscriptionChannel,
    device_label: String,
}

#[derive(Serialize)]
struct DeleteSubscriptionResponse {
    removed: bool,
}

// --- Route Handlers ---

pub(super) async fn api_session(
    State(ctx): State<ProxyContext>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let language_preference = ctx.state.language_preference();
    axum::Json(SessionResponse {
        authenticated: is_pwa_authenticated(&ctx.state, &headers),
        auto_pair: !ctx.state.config.require_pwa_pairing_code,
        language: ctx.state.effective_language(),
        language_preference,
    })
}

pub(super) async fn api_auto_pair(
    State(ctx): State<ProxyContext>,
    headers: HeaderMap,
) -> Response {
    if ctx.state.config.require_pwa_pairing_code {
        return json_error(StatusCode::FORBIDDEN, "manual pairing code required");
    }
    if is_cross_site_request(&headers) {
        return json_error(StatusCode::FORBIDDEN, "cross-site auto-pair rejected");
    }
    if is_pwa_authenticated(&ctx.state, &headers) {
        return axum::Json(OkResponse { ok: true }).into_response();
    }
    issue_session_cookie_response(&ctx, &headers)
}

pub(super) async fn api_pair(
    State(ctx): State<ProxyContext>,
    headers: HeaderMap,
    axum::Json(body): axum::Json<PairRequest>,
) -> Response {
    if is_cross_site_request(&headers) {
        return json_error(StatusCode::FORBIDDEN, "cross-site pair rejected");
    }
    if !ctx.state.config.require_pwa_pairing_code {
        return issue_session_cookie_response(&ctx, &headers);
    }
    if let Err(err) = ctx.state.verify_pairing_code(&body.code) {
        return json_error(StatusCode::UNAUTHORIZED, err.to_string());
    }
    issue_session_cookie_response(&ctx, &headers)
}

pub(super) async fn api_logout(State(ctx): State<ProxyContext>, headers: HeaderMap) -> Response {
    if is_cross_site_request(&headers) {
        return json_error(StatusCode::FORBIDDEN, "cross-site logout rejected");
    }
    if let Some(tok) = extract_pwa_token(&headers) {
        let _ = ctx.state.revoke_pwa_session(&tok);
    }
    ok_with_session_cookie("", 0, &headers)
}

pub(super) async fn api_status(
    _auth: AuthenticatedPwa,
    State(ctx): State<ProxyContext>,
) -> impl IntoResponse {
    let snap = ctx.state.ui_snapshot();
    axum::Json(StatusResponse {
        listener_connected: snap.listener.connected,
        listener_state: snap.listener.phase,
        environment_label: snap.listener.environment_label,
        last_sequence: snap.listener.last_sequence,
        running_count: snap.counts.running_count,
        pending_attention_count: snap.counts.pending_attention_count,
        failed_count: snap.counts.failed_count,
        active_thread_count: snap.counts.active_thread_count,
        subscription_count: snap.subscription_count,
        last_push_summary: snap.last_push_summary,
        language: snap.language,
        language_preference: snap.language_preference,
    })
}

pub(super) async fn api_desktop_settings(
    _auth: AuthenticatedPwa,
    State(ctx): State<ProxyContext>,
) -> Response {
    let Some(dir) = ctx.state.config.resolve_t3_userdata_dir() else {
        return json_error(StatusCode::NOT_FOUND, "T3 userdata directory not configured");
    };
    let path = dir.join("client-settings.json");
    let raw = match tokio::fs::read_to_string(&path).await {
        Ok(s) => s,
        Err(err) => {
            return json_error(
                StatusCode::NOT_FOUND,
                format!("无法读取桌面端配置 client-settings.json: {err}"),
            );
        }
    };
    let parsed: serde_json::Value = match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(v) if v.is_object() => v,
        _ => return json_error(StatusCode::INTERNAL_SERVER_ERROR, "桌面端配置 JSON 格式无效"),
    };
    let updated_at = tokio::fs::metadata(&path)
        .await
        .ok()
        .and_then(|m| m.modified().ok())
        .map(DateTime::<Utc>::from);

    axum::Json(DesktopSettingsResponse {
        storage_key: DESKTOP_SETTINGS_STORAGE_KEY,
        client_settings: parsed,
        updated_at,
    })
    .into_response()
}

pub(super) async fn api_vapid_public_key(
    _auth: AuthenticatedPwa,
    State(ctx): State<ProxyContext>,
) -> impl IntoResponse {
    axum::Json(VapidPublicKeyResponse {
        public_key: ctx.state.vapid_public_key_b64(),
    })
}

pub(super) async fn api_list_subscriptions(
    _auth: AuthenticatedPwa,
    State(ctx): State<ProxyContext>,
) -> impl IntoResponse {
    axum::Json(SubscriptionsListResponse {
        subscriptions: ctx.state.public_subscriptions(),
    })
}

/// Detect the browser's canonical origin (`scheme://host[:port]`) from `Origin` or
/// `X-Forwarded-Proto` + `X-Forwarded-Host` / `Host` headers so each subscription binds
/// to the exact domain it was subscribed from (supporting multiple domains simultaneously).
fn extract_request_origin(headers: &HeaderMap) -> Option<String> {
    if let Some(raw_origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let trimmed = raw_origin.trim();
        if let Ok(parsed) = url::Url::parse(trimmed)
            && matches!(parsed.scheme(), "http" | "https")
            && parsed.host_str().is_some()
        {
            return Some(parsed.origin().ascii_serialization());
        }
    }

    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.split(',').next())
        .map(str::trim)
        .filter(|h| !h.is_empty())?;
    let proto = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|p| p.split(',').next())
        .map(|p| p.trim().to_ascii_lowercase())
        .filter(|p| p == "http" || p == "https")
        .unwrap_or_else(|| "http".to_string());
    let candidate = format!("{proto}://{host}");
    let parsed = url::Url::parse(&candidate).ok()?;
    if parsed.host_str().is_some() {
        Some(parsed.origin().ascii_serialization())
    } else {
        None
    }
}

pub(super) async fn api_upsert_subscription(
    _auth: AuthenticatedPwa,
    State(ctx): State<ProxyContext>,
    headers: HeaderMap,
    axum::Json(body): axum::Json<UpsertSubscriptionRequest>,
) -> Response {
    let endpoint_url = match url::Url::parse(&body.subscription.endpoint) {
        Ok(u) if u.scheme() == "https" => u,
        _ => return json_error(StatusCode::BAD_REQUEST, "subscription endpoint must be https"),
    };
    if endpoint_url.host_str().is_none() {
        return json_error(StatusCode::BAD_REQUEST, "subscription endpoint missing host");
    }
    if body.subscription.keys.p256dh.trim().is_empty()
        || body.subscription.keys.auth.trim().is_empty()
    {
        return json_error(
            StatusCode::BAD_REQUEST,
            "subscription keys p256dh/auth required",
        );
    }
    if let Err(err) =
        validate_subscription_keys(&body.subscription.keys.p256dh, &body.subscription.keys.auth)
    {
        return json_error(StatusCode::BAD_REQUEST, format!("invalid subscription keys: {err}"));
    }
    let mode = SubscriptionMode::parse_or_default(&body.mode);
    let channel = SubscriptionChannel::parse_or_default(&body.channel);
    let label = body.device_label.chars().take(64).collect::<String>();
    let origin = extract_request_origin(&headers);

    let saved = match ctx.state.upsert_subscription_with_channel(
        body.subscription.endpoint,
        body.subscription.keys.p256dh,
        body.subscription.keys.auth,
        mode,
        channel,
        label,
        origin,
    ) {
        Ok(s) => s,
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    axum::Json(UpsertSubscriptionResponse {
        id: saved.id,
        mode: saved.mode,
        channel: saved.channel,
        device_label: saved.device_label,
    })
    .into_response()
}

pub(super) async fn api_delete_subscription(
    _auth: AuthenticatedPwa,
    State(ctx): State<ProxyContext>,
    Path(id): Path<String>,
) -> Response {
    let removed = match ctx.state.remove_subscription(&id) {
        Ok(r) => r,
        Err(e) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    axum::Json(DeleteSubscriptionResponse { removed }).into_response()
}

pub(super) async fn api_test_push(
    _auth: AuthenticatedPwa,
    State(ctx): State<ProxyContext>,
) -> Response {
    match ctx.state.send_test_push().await {
        Ok(report) => axum::Json(report).into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::proxy::build_router;
    use axum::body::Body;
    use axum::http::{Method, Request};
    use tower::ServiceExt;
    use uuid::Uuid;

    fn test_router(require_pairing_code: bool) -> (axum::Router, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("t3pwa-api-{}", Uuid::new_v4()));
        let cfg = AppConfig {
            data_dir: dir.clone(),
            use_keychain: false,
            require_pwa_pairing_code: require_pairing_code,
            static_pairing_code: Some("TEST-1234".to_string()),
            ..Default::default()
        };
        let state = AppState::new(cfg).unwrap();
        (build_router(state), dir)
    }

    #[tokio::test]
    async fn all_protected_api_routes_reject_unauthenticated_requests() {
        let (router, dir) = test_router(true);
        let protected = [
            (Method::GET, ROUTE_STATUS),
            (Method::GET, ROUTE_DESKTOP_SETTINGS),
            (Method::GET, ROUTE_VAPID_PUBLIC_KEY),
            (Method::GET, ROUTE_SUBSCRIPTIONS),
            (Method::POST, ROUTE_SUBSCRIPTIONS),
            (Method::DELETE, "/_t3pwa/api/subscriptions/sub-1"),
            (Method::POST, ROUTE_TEST_PUSH),
        ];

        for (method, path) in protected {
            let req = Request::builder()
                .method(method.clone())
                .uri(path)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap();
            let resp = router.clone().oneshot(req).await.unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::UNAUTHORIZED,
                "expected 401 for unauthenticated {method} {path}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn cross_site_pair_and_logout_are_rejected_without_lockout_or_revocation() {
        let (router, dir) = test_router(true);

        // Cross-site pair attempts must be rejected before reaching pairing lockout logic
        for _ in 0..6 {
            let resp = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri(ROUTE_PAIR)
                        .header(header::CONTENT_TYPE, "application/json")
                        .header("sec-fetch-site", "cross-site")
                        .body(Body::from(r#"{"code":"WRONG"}"#))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        }

        // Legitimate same-origin pair still succeeds (was NOT locked out by cross-site attempts)
        let ok = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(ROUTE_PAIR)
                    .header(header::CONTENT_TYPE, "application/json")
                    .header("sec-fetch-site", "same-origin")
                    .body(Body::from(r#"{"code":"TEST-1234"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        let cookie_kv = ok
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        // Cross-site logout is rejected and does NOT revoke session
        let bad_logout = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(ROUTE_LOGOUT)
                    .header(header::COOKIE, &cookie_kv)
                    .header(header::HOST, "t3.example.com")
                    .header(header::ORIGIN, "https://attacker.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_logout.status(), StatusCode::FORBIDDEN);

        let still_ok = router
            .oneshot(
                Request::builder()
                    .uri(ROUTE_STATUS)
                    .header(header::COOKIE, &cookie_kv)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(still_ok.status(), StatusCode::OK);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn logout_revokes_session_and_sets_secure_cookie_under_https() {
        let (router, dir) = test_router(true);

        let pair_req = Request::builder()
            .method(Method::POST)
            .uri(ROUTE_PAIR)
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-forwarded-proto", "https")
            .body(Body::from(r#"{"code":"TEST-1234"}"#))
            .unwrap();
        let pair_resp = router.clone().oneshot(pair_req).await.unwrap();
        assert_eq!(pair_resp.status(), StatusCode::OK);
        let set_cookie = pair_resp
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(set_cookie.contains("Secure"));
        assert!(set_cookie.contains("HttpOnly"));
        let cookie_kv = set_cookie.split(';').next().unwrap().to_string();

        let status_ok = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(ROUTE_STATUS)
                    .header(header::COOKIE, &cookie_kv)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(status_ok.status(), StatusCode::OK);

        let logout_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(ROUTE_LOGOUT)
                    .header(header::COOKIE, &cookie_kv)
                    .header("x-forwarded-proto", "https")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(logout_resp.status(), StatusCode::OK);
        let cleared = logout_resp
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(cleared.contains("Max-Age=0"));
        assert!(cleared.contains("Secure"));

        let status_after = router
            .oneshot(
                Request::builder()
                    .uri(ROUTE_STATUS)
                    .header(header::COOKIE, &cookie_kv)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(status_after.status(), StatusCode::UNAUTHORIZED);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn subscription_validation_and_static_asset_headers_enforced() {
        let (router, dir) = test_router(false);

        let auto = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(ROUTE_AUTO_PAIR)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let cookie_kv = auto
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string();

        // Non-HTTPS endpoint rejected
        let bad_scheme = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(ROUTE_SUBSCRIPTIONS)
                    .header(header::COOKIE, &cookie_kv)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"subscription":{"endpoint":"http://insecure.example/push","keys":{"p256dh":"a","auth":"b"}}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_scheme.status(), StatusCode::BAD_REQUEST);

        // Cryptographically invalid p256dh/auth keys rejected at registration time
        let bad_keys = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(ROUTE_SUBSCRIPTIONS)
                    .header(header::COOKIE, &cookie_kv)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"subscription":{"endpoint":"https://web.push.apple.com/ok","keys":{"p256dh":"not-a-valid-key","auth":"short"}}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_keys.status(), StatusCode::BAD_REQUEST);

        // Service Worker header & Panel CSP
        let sw_resp = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/_t3pwa/sw.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sw_resp.status(), StatusCode::OK);
        assert_eq!(sw_resp.headers().get("service-worker-allowed").unwrap(), "/");

        let panel_resp = router
            .oneshot(
                Request::builder()
                    .uri("/_t3pwa/panel")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(panel_resp.status(), StatusCode::OK);
        assert!(
            panel_resp
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("frame-ancestors 'none'")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_request_origin_supports_origin_and_forwarded_headers() {
        let mut h1 = HeaderMap::new();
        h1.insert(
            header::ORIGIN,
            axum::http::header::HeaderValue::from_static("https://a.example.com/"),
        );
        assert_eq!(
            extract_request_origin(&h1).as_deref(),
            Some("https://a.example.com")
        );

        let mut h2 = HeaderMap::new();
        h2.insert(
            "x-forwarded-proto",
            axum::http::header::HeaderValue::from_static("https"),
        );
        h2.insert(
            "x-forwarded-host",
            axum::http::header::HeaderValue::from_static("b.example.net:8443"),
        );
        assert_eq!(
            extract_request_origin(&h2).as_deref(),
            Some("https://b.example.net:8443")
        );

        let mut h3 = HeaderMap::new();
        h3.insert(
            header::HOST,
            axum::http::header::HeaderValue::from_static("127.0.0.1:3774"),
        );
        assert_eq!(
            extract_request_origin(&h3).as_deref(),
            Some("http://127.0.0.1:3774")
        );
    }
}
