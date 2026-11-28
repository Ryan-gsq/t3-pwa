use axum::Router;
use axum::body::Body;
use axum::extract::ws::{Message as AxumWsMessage, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flate2::Compression;
use flate2::write::GzEncoder;
use futures_util::{SinkExt, StreamExt};
use p256::SecretKey;
use p256::elliptic_curve::sec1::ToEncodedPoint;
use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use t3_pwa::config::{AppConfig, build_api_http_client};
use t3_pwa::domain::SubscriptionMode;
use t3_pwa::listener::run_listener_loop;
use t3_pwa::proxy::build_router;
use t3_pwa::state::AppState;
use t3_pwa::t3::T3Client;
use t3_pwa::webpush::decrypt_aes128gcm;
use tokio::net::TcpListener;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as TungMessage;
use uuid::Uuid;

async fn spawn_axum(router: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    addr
}

#[tokio::test]
async fn end_to_end_proxy_html_only_injection_ws_forwarding_and_auth() {
    // 1. Mock upstream T3 Code server
    let upstream = Router::new()
        .route(
            "/",
            get(|| async {
                let html = "<!doctype html><html><head><title>T3</title></head><body><div id=\"root\">home</div></body></html>";
                let mut enc = GzEncoder::new(Vec::new(), Compression::default());
                enc.write_all(html.as_bytes()).unwrap();
                let gz = enc.finish().unwrap();
                Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                    .header(header::CONTENT_ENCODING, "gzip")
                    .header(header::CONTENT_SECURITY_POLICY, "frame-ancestors 'none'")
                    .body(Body::from(gz))
                    .unwrap()
            }),
        )
        .route(
            "/env-123/thread-456",
            get(|| async {
                Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                    .header(header::CONTENT_SECURITY_POLICY, "frame-ancestors 'none'; script-src https://cdn.example.com")
                    .body(Body::from("<!doctype html><html><body>deep link</body></html>"))
                    .unwrap()
            }),
        )
        .route(
            "/api/auth/session",
            get(|| async {
                Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "application/json")
                    .header(header::SET_COOKIE, "t3_session_3773=abc; HttpOnly; Path=/")
                    .body(Body::from(r#"{"authenticated":true}"#))
                    .unwrap()
            }),
        )
        .route(
            "/api/stream",
            get(|| async {
                let stream = futures_util::stream::iter(vec![
                    Ok::<_, std::io::Error>(axum::body::Bytes::from("data: first\n\n")),
                    Ok(axum::body::Bytes::from("data: second\n\n")),
                ]);
                Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "text/event-stream")
                    .body(Body::from_stream(stream))
                    .unwrap()
            }),
        )
        .route(
            "/assets/app.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "application/javascript")],
                    "console.log('<html><body>not html</body></html>');",
                )
            }),
        )
        .route(
            "/ws",
            get(|headers: HeaderMap, ws: WebSocketUpgrade| async move {
                // Mirror T3 Code's `isBrowserOriginAllowed` check: when Origin is present,
                // either Host or X-Forwarded-Host must match the Origin host.
                if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
                    let origin_host = url::Url::parse(origin)
                        .ok()
                        .and_then(|u| {
                            let h = u.host_str()?;
                            Some(match u.port() {
                                Some(p) => format!("{h}:{p}"),
                                None => h.to_string(),
                            })
                        })
                        .unwrap_or_default();
                    let fwd_host = headers
                        .get("x-forwarded-host")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    if !origin_host.eq_ignore_ascii_case(fwd_host) {
                        return StatusCode::UNAUTHORIZED.into_response();
                    }
                }
                ws.on_upgrade(|mut socket| async move {
                    while let Some(Ok(msg)) = socket.next().await {
                        if let AxumWsMessage::Text(t) = msg {
                            let _ = socket
                                .send(AxumWsMessage::Text(format!("echo:{t}").into()))
                                .await;
                        }
                    }
                })
            }),
        );

    let upstream_addr = spawn_axum(upstream).await;

    let tmp_dir = std::env::temp_dir().join(format!("t3pwa-int-{}", Uuid::new_v4()));
    let cfg = AppConfig {
        upstream_url: format!("http://{upstream_addr}"),
        data_dir: tmp_dir.clone(),
        use_keychain: false,
        auto_login_t3_web: false,
        require_pwa_pairing_code: true,
        static_pairing_code: Some("TEST-9999".to_string()),
        ..Default::default()
    };
    let state = AppState::new(cfg).unwrap();
    let proxy_addr = spawn_axum(build_router(Arc::clone(&state))).await;

    let client = reqwest::Client::new();

    // A. Homepage gzip HTML gets decompressed, injected, and preserves CSP
    let resp = client
        .get(format!("http://{proxy_addr}/"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .unwrap()
            .to_str()
            .unwrap(),
        "frame-ancestors 'none'"
    );
    let body = resp.text().await.unwrap();
    assert!(body.contains("/_t3pwa/ios-adapt.js"));
    assert!(body.contains("/_t3pwa/pwa-push.js"));
    assert!(body.contains("home"));

    // B. Deep link HTML gets injected and surgically allows 'self' while preserving frame-ancestors
    let resp = client
        .get(format!("http://{proxy_addr}/env-123/thread-456"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        resp.headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .unwrap()
            .to_str()
            .unwrap(),
        "frame-ancestors 'none'; script-src 'self' https://cdn.example.com"
    );
    let body = resp.text().await.unwrap();
    assert!(body.contains("/_t3pwa/ios-adapt.js"));
    assert!(body.contains("deep link"));

    // C. Non-HTML endpoints (JSON API, JS asset, SSE stream) are NEVER injected and preserve Set-Cookie
    let api_resp = client
        .get(format!("http://{proxy_addr}/api/auth/session"))
        .send()
        .await
        .unwrap();
    assert!(api_resp.headers().get(header::SET_COOKIE).is_some());
    let api_body = api_resp.text().await.unwrap();
    assert_eq!(api_body, r#"{"authenticated":true}"#);

    let js_body = client
        .get(format!("http://{proxy_addr}/assets/app.js"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!js_body.contains("/_t3pwa/ios-adapt.js"));

    let sse_body = client
        .get(format!("http://{proxy_addr}/api/stream"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(sse_body, "data: first\n\ndata: second\n\n");

    // D. Sec-Fetch-Dest: empty is NOT injected even on `/`
    let non_doc = client
        .get(format!("http://{proxy_addr}/"))
        .header("Sec-Fetch-Dest", "empty")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(!non_doc.contains("/_t3pwa/ios-adapt.js"));

    // E. WebSocket /ws upgrades cleanly with browser Origin header (X-Forwarded-Host forwarded)
    let mut ws_req = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(
        format!("ws://{proxy_addr}/ws?orchestrationProtocol=2"),
    )
    .unwrap();
    ws_req.headers_mut().insert(
        header::ORIGIN,
        format!("http://{proxy_addr}").parse().unwrap(),
    );
    let (mut ws, _) = connect_async(ws_req).await.unwrap();
    ws.send(TungMessage::Text("hello-t3".into())).await.unwrap();
    let reply = ws.next().await.unwrap().unwrap();
    assert_eq!(reply, TungMessage::Text("echo:hello-t3".into()));
    let _ = ws.close(None).await;

    // F. Push API requires pairing auth and never leaks secrets
    let unauth = client
        .get(format!("http://{proxy_addr}/_t3pwa/api/status"))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let bad_pair = client
        .post(format!("http://{proxy_addr}/_t3pwa/api/pair"))
        .json(&serde_json::json!({ "code": "WRONG-0000" }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_pair.status(), StatusCode::UNAUTHORIZED);

    let ok_pair = client
        .post(format!("http://{proxy_addr}/_t3pwa/api/pair"))
        .json(&serde_json::json!({ "code": "TEST-9999" }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_pair.status(), StatusCode::OK);
    let cookie_hdr = ok_pair
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(cookie_hdr.contains("HttpOnly"));
    assert!(cookie_hdr.contains("SameSite=Strict"));
    let cookie_kv = cookie_hdr.split(';').next().unwrap().to_string();

    let status_json: serde_json::Value = client
        .get(format!("http://{proxy_addr}/_t3pwa/api/status"))
        .header(header::COOKIE, &cookie_kv)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status_json["runningCount"], 0);

    // Subscriptions endpoint returns masked summary without leaking endpoint/keys
    let sub_resp = client
        .post(format!("http://{proxy_addr}/_t3pwa/api/subscriptions"))
        .header(header::COOKIE, &cookie_kv)
        .json(&serde_json::json!({
            "subscription": {
                "endpoint": "https://web.push.apple.com/QSecretPath123",
                "keys": {
                    "p256dh": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
                    "auth": "BTBZMqHH6r4Tts7J_aSIgg"
                }
            },
            "mode": "declarative",
            "deviceLabel": "My iPhone"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(sub_resp.status(), StatusCode::OK);
    let subs_text = client
        .get(format!("http://{proxy_addr}/_t3pwa/api/subscriptions"))
        .header(header::COOKIE, &cookie_kv)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(subs_text.contains("web.push.apple.com"));
    assert!(!subs_text.contains("QSecretPath123"));
    assert!(!subs_text.contains("BTBZMqHH6r4Tts7J_aSIgg"));

    // G. Default auto-pair mode pairs seamlessly on same-origin connect and blocks cross-site
    let auto_dir = std::env::temp_dir().join(format!("t3pwa-auto-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&auto_dir).unwrap();
    std::fs::write(
        auto_dir.join("client-settings.json"),
        r#"{"language":"zh-CN","fontSizeInterface":15,"chatWidth":"wide"}"#,
    )
    .unwrap();
    let auto_cfg = AppConfig {
        upstream_url: format!("http://{upstream_addr}"),
        data_dir: auto_dir.clone(),
        use_keychain: false,
        auto_login_t3_web: false,
        t3_userdata_dir: Some(auto_dir.clone()),
        ..Default::default()
    };
    assert!(!auto_cfg.require_pwa_pairing_code);
    let auto_state = AppState::new(auto_cfg).unwrap();
    let auto_proxy = spawn_axum(build_router(auto_state)).await;

    let cross_site = client
        .post(format!("http://{auto_proxy}/_t3pwa/api/auto-pair"))
        .header("Sec-Fetch-Site", "cross-site")
        .send()
        .await
        .unwrap();
    assert_eq!(cross_site.status(), StatusCode::FORBIDDEN);

    let auto_ok = client
        .post(format!("http://{auto_proxy}/_t3pwa/api/auto-pair"))
        .header("Sec-Fetch-Site", "same-origin")
        .send()
        .await
        .unwrap();
    assert_eq!(auto_ok.status(), StatusCode::OK);
    let auto_cookie = auto_ok
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let auto_status = client
        .get(format!("http://{auto_proxy}/_t3pwa/api/status"))
        .header(header::COOKIE, &auto_cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(auto_status.status(), StatusCode::OK);

    // Desktop client-settings sync endpoint returns exact t3code:client-settings:v1 payload
    let desk_unauth = client
        .get(format!("http://{auto_proxy}/_t3pwa/api/desktop-settings"))
        .send()
        .await
        .unwrap();
    assert_eq!(desk_unauth.status(), StatusCode::UNAUTHORIZED);

    let desk_json: serde_json::Value = client
        .get(format!("http://{auto_proxy}/_t3pwa/api/desktop-settings"))
        .header(header::COOKIE, &auto_cookie)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(desk_json["storageKey"], "t3code:client-settings:v1");
    assert_eq!(desk_json["clientSettings"]["language"], "zh-CN");
    assert_eq!(desk_json["clientSettings"]["fontSizeInterface"], 15);
    let _ = std::fs::remove_dir_all(&auto_dir);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
async fn end_to_end_ws_listener_dedupe_and_declarative_web_push() {
    #[derive(Clone)]
    struct ReceivedPush {
        auth: String,
        encoding: String,
        body: Vec<u8>,
    }

    let received: Arc<Mutex<Vec<ReceivedPush>>> = Arc::new(Mutex::new(Vec::new()));
    let recv_clone = Arc::clone(&received);

    // 1. Mock Push Service receiving encrypted RFC 8291 pushes
    let push_service = Router::new().route(
        "/push/device1",
        post(move |headers: HeaderMap, body: axum::body::Bytes| {
            let recv = Arc::clone(&recv_clone);
            async move {
                recv.lock().unwrap().push(ReceivedPush {
                    auth: headers
                        .get(header::AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string(),
                    encoding: headers
                        .get(header::CONTENT_ENCODING)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string(),
                    body: body.to_vec(),
                });
                StatusCode::CREATED
            }
        }),
    );
    let push_addr = spawn_axum(push_service).await;

    // 2. Mock T3 Code server speaking exact Effect RPC JSON `orchestration.subscribeShell`
    let t3_server = Router::new()
        .route(
            "/.well-known/t3/environment",
            get(|| async {
                axum::Json(serde_json::json!({
                    "environmentId": "env-mock-1",
                    "label": "Mock Mac",
                    "serverVersion": "0.1.13-test",
                    "orchestrationProtocolVersion": 2
                }))
            }),
        )
        .route(
            "/ws",
            get(|headers: HeaderMap, ws: WebSocketUpgrade| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if auth != "Bearer test-read-token" {
                    return StatusCode::UNAUTHORIZED.into_response();
                }
                ws.on_upgrade(|mut socket| async move {
                    // Wait for orchestration.subscribeShell Request
                    if let Some(Ok(AxumWsMessage::Text(req_text))) = socket.next().await {
                        let req: serde_json::Value = serde_json::from_str(&req_text).unwrap();
                        assert_eq!(req["_tag"], "Request");
                        assert_eq!(req["tag"], "orchestration.subscribeShell");
                        let rid = req["id"].as_str().unwrap().to_string();

                        // Chunk 1: initial snapshot (1 running, 1 already completed -> must NOT notify!) + synchronized
                        let chunk1 = serde_json::json!({
                            "_tag": "Chunk",
                            "requestId": rid,
                            "values": [
                                {
                                    "kind": "snapshot",
                                    "snapshot": {
                                        "snapshotSequence": 100,
                                        "threads": [
                                            { "id": "thr-1", "title": "Build proxy", "status": "running", "latestRunId": "run-1" },
                                            { "id": "thr-old", "title": "Old done task", "status": "completed", "latestRunId": "run-0" }
                                        ]
                                    }
                                },
                                { "kind": "synchronized" }
                            ]
                        });
                        let _ = socket.send(AxumWsMessage::Text(chunk1.to_string().into())).await;

                        // Expect Ack before sending Chunk 2
                        if let Some(Ok(AxumWsMessage::Text(ack_text))) = socket.next().await {
                            let ack: serde_json::Value = serde_json::from_str(&ack_text).unwrap();
                            assert_eq!(ack["_tag"], "Ack");
                        }

                        // Chunk 2: thr-1 completes, plus duplicate completion update (must dedupe to 1 push!)
                        let chunk2 = serde_json::json!({
                            "_tag": "Chunk",
                            "requestId": rid,
                            "values": [
                                {
                                    "kind": "thread.updated",
                                    "sequence": 101,
                                    "location": "active",
                                    "thread": {
                                        "id": "thr-1",
                                        "title": "Build proxy",
                                        "status": "completed",
                                        "latestRunId": "run-1",
                                        "latestRunCompletedAt": "2026-11-28T04:10:00Z"
                                    }
                                },
                                {
                                    "kind": "thread.updated",
                                    "sequence": 102,
                                    "location": "active",
                                    "thread": {
                                        "id": "thr-1",
                                        "title": "Build proxy",
                                        "status": "completed",
                                        "latestRunId": "run-1",
                                        "latestRunCompletedAt": "2026-11-28T04:10:00Z"
                                    }
                                },
                                {
                                    "kind": "project.updated",
                                    "sequence": 105
                                }
                            ]
                        });
                        let _ = socket.send(AxumWsMessage::Text(chunk2.to_string().into())).await;

                        // Keep socket open briefly
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    }
                })
            }),
        );
    let t3_addr = spawn_axum(t3_server).await;

    // 3. Configure AppState with mock subscription & mock read-only token
    let tmp_dir = std::env::temp_dir().join(format!("t3pwa-ws-{}", Uuid::new_v4()));
    let cfg = AppConfig {
        upstream_url: format!("http://{t3_addr}"),
        data_dir: tmp_dir.clone(),
        use_keychain: false,
        language: "zh".to_string(),
        status_overview_debounce_secs: 0,
        ..Default::default()
    };
    let state = AppState::new(cfg).unwrap();

    let ua_secret = SecretKey::random(&mut rand::thread_rng());
    let ua_pub_b64 = URL_SAFE_NO_PAD.encode(ua_secret.public_key().to_encoded_point(false).as_bytes());
    let auth_bytes = [42u8; 16];
    let auth_b64 = URL_SAFE_NO_PAD.encode(auth_bytes);

    state
        .set_t3_access_token("test-read-token".to_string(), None)
        .unwrap();
    state
        .upsert_subscription(
            format!("http://{push_addr}/push/device1"),
            ua_pub_b64,
            auth_b64,
            SubscriptionMode::Declarative,
            "Test iPhone".to_string(),
            Some("https://pwa-a.example.com".to_string()),
        )
        .unwrap();

    let listener_task = tokio::spawn(run_listener_loop(Arc::clone(&state)));

    // Wait up to 3s for both completion push and silent status overview push to arrive
    for _ in 0..30 {
        if received.lock().unwrap().len() >= 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    listener_task.abort();

    let pushes = received.lock().unwrap();
    assert_eq!(
        pushes.len(),
        2,
        "expected 1 deduplicated completion push + 1 silent status overview push"
    );

    let parsed_pushes: Vec<serde_json::Value> = pushes
        .iter()
        .map(|p| {
            assert_eq!(p.encoding, "aes128gcm");
            assert!(p.auth.starts_with("vapid t="));
            let decrypted = decrypt_aes128gcm(&ua_secret, &auth_bytes, &p.body).unwrap();
            serde_json::from_slice(&decrypted).unwrap()
        })
        .collect();

    let completion = parsed_pushes
        .iter()
        .find(|j| j["notification"]["title"] == "任务已完成")
        .expect("missing completion push");
    assert_eq!(completion["web_push"], 8030);
    assert_eq!(completion["app_badge"], 0);
    assert_eq!(completion["mutable"], false);
    assert_eq!(completion["notification"]["silent"], false);
    assert_eq!(completion["notification"]["body"], "Build proxy");
    assert_eq!(
        completion["notification"]["navigate"],
        "https://pwa-a.example.com/env-mock-1/thr-1"
    );
    assert_eq!(
        completion["notification"]["data"]["navigate"],
        completion["notification"]["navigate"]
    );

    let overview = parsed_pushes
        .iter()
        .find(|j| j["notification"]["tag"] == "t3-status-overview")
        .expect("missing silent status overview push");
    assert_eq!(overview["web_push"], 8030);
    assert_eq!(overview["app_badge"], 0);
    assert_eq!(overview["mutable"], true);
    assert_eq!(overview["notification"]["silent"], true);
    assert_eq!(overview["notification"]["title"], "当前无运行任务");
    assert!(
        overview["notification"]["body"]
            .as_str()
            .unwrap()
            .contains("运行中 0")
    );
    // Verify `project.updated` advanced sequence to 105 without being overwritten by stale thread sequence
    assert_eq!(state.ui_snapshot().listener.last_sequence, Some(105));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
async fn cleanup_previous_t3pwa_sessions_revokes_only_stale_t3pwa_entries() {
    let revoked_ids: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let revoked_clone = Arc::clone(&revoked_ids);

    let t3_server = Router::new()
        .route(
            "/api/auth/session",
            get(|| async {
                axum::Json(serde_json::json!({
                    "authenticated": true,
                    "sessionId": "sess-new"
                }))
            }),
        )
        .route(
            "/api/auth/clients/revoke",
            post(move |axum::Json(body): axum::Json<serde_json::Value>| {
                let revoked = Arc::clone(&revoked_clone);
                async move {
                    if let Some(sid) = body.get("sessionId").and_then(|v| v.as_str()) {
                        revoked.lock().unwrap().push(sid.to_string());
                    }
                    axum::Json(serde_json::json!({ "revoked": true }))
                }
            }),
        )
        .route(
            "/ws",
            get(|ws: WebSocketUpgrade| async move {
                ws.on_upgrade(|mut socket| async move {
                    if let Some(Ok(AxumWsMessage::Text(req_text))) = socket.next().await {
                        let req: serde_json::Value = serde_json::from_str(&req_text).unwrap();
                        assert_eq!(req["tag"], "subscribeAuthAccess");
                        let rid = req["id"].as_str().unwrap().to_string();
                        let snap = serde_json::json!({
                            "_tag": "Chunk",
                            "requestId": rid,
                            "values": [{
                                "version": 1,
                                "revision": 1,
                                "type": "snapshot",
                                "payload": {
                                    "pairingLinks": [],
                                    "clientSessions": [
                                        { "sessionId": "sess-new", "current": true, "client": { "label": "t3-pwa" } },
                                        { "sessionId": "sess-old-1", "current": false, "client": { "label": "t3-pwa" } },
                                        { "sessionId": "sess-old-2", "current": false, "client": { "label": "t3-pwa" } },
                                        { "sessionId": "sess-iphone", "current": false, "client": { "label": "iPhone Safari" } }
                                    ]
                                }
                            }]
                        });
                        let _ = socket
                            .send(AxumWsMessage::Text(snap.to_string().into()))
                            .await;
                    }
                })
            }),
        );

    let addr = spawn_axum(t3_server).await;
    let t3 = T3Client::new(format!("http://{addr}"), build_api_http_client().unwrap());

    let count = t3
        .cleanup_stale_t3pwa_sessions("new-token", Some("sess-old-1"))
        .await;

    assert_eq!(count, 2);
    let ids = revoked_ids.lock().unwrap().clone();
    assert!(ids.iter().any(|i| i == "sess-old-1"));
    assert!(ids.iter().any(|i| i == "sess-old-2"));
    assert!(!ids.iter().any(|i| i == "sess-new"));
    assert!(!ids.iter().any(|i| i == "sess-iphone"));
}

#[tokio::test]
async fn proxy_auto_login_injects_bearer_and_strips_stale_cookies_for_http_and_ws() {
    let upstream = Router::new()
        .route(
            "/api/whoami",
            get(|headers: HeaderMap| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                let cookie = headers
                    .get(header::COOKIE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                axum::Json(serde_json::json!({ "auth": auth, "cookie": cookie }))
            }),
        )
        .route(
            "/ws",
            get(|headers: HeaderMap, ws: WebSocketUpgrade| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                let cookie = headers
                    .get(header::COOKIE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                ws.on_upgrade(move |mut socket| async move {
                    let _ = socket
                        .send(AxumWsMessage::Text(format!("{auth}|{cookie}").into()))
                        .await;
                })
            }),
        );
    let upstream_addr = spawn_axum(upstream).await;

    let tmp_dir = std::env::temp_dir().join(format!("t3pwa-autologin-{}", Uuid::new_v4()));
    let cfg = AppConfig {
        upstream_url: format!("http://{upstream_addr}"),
        data_dir: tmp_dir.clone(),
        use_keychain: false,
        auto_login_t3_web: true,
        ..Default::default()
    };
    let state = AppState::new(cfg).unwrap();
    state
        .set_t3_access_token("shared-bearer-xyz".to_string(), None)
        .unwrap();
    let proxy_addr = spawn_axum(build_router(state)).await;
    let client = reqwest::Client::new();

    // Same-origin HTTP request gets Bearer token and strips stale t3_session_* / t3pwa_session
    let http_res: serde_json::Value = client
        .get(format!("http://{proxy_addr}/api/whoami"))
        .header(
            header::COOKIE,
            "t3_session_3773=stale; t3pwa_session=pwa; theme=dark",
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(http_res["auth"], "Bearer shared-bearer-xyz");
    assert_eq!(http_res["cookie"], "theme=dark");

    // Cross-site HTTP request does NOT receive shared Bearer token
    let cross_res: serde_json::Value = client
        .get(format!("http://{proxy_addr}/api/whoami"))
        .header("Sec-Fetch-Site", "cross-site")
        .header(header::COOKIE, "t3_session_3773=orig")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(cross_res["auth"], "");
    assert_eq!(cross_res["cookie"], "t3_session_3773=orig");

    // Same-origin WS upgrade applies the exact same auth & cookie-stripping policy
    let mut ws_req = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(
        format!("ws://{proxy_addr}/ws"),
    )
    .unwrap();
    ws_req.headers_mut().insert(
        header::COOKIE,
        "t3_session_3773=stale; t3pwa_session=pwa; lang=zh"
            .parse()
            .unwrap(),
    );
    let (mut ws, _) = connect_async(ws_req).await.unwrap();
    let msg = ws.next().await.unwrap().unwrap();
    assert_eq!(msg, TungMessage::Text("Bearer shared-bearer-xyz|lang=zh".into()));
    let _ = ws.close(None).await;

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
async fn concurrent_push_dispatch_prunes_expired_410_and_records_success() {
    let push_service = Router::new()
        .route("/push/live", post(|| async { StatusCode::CREATED }))
        .route("/push/dead", post(|| async { StatusCode::GONE }));
    let push_addr = spawn_axum(push_service).await;

    let tmp_dir = std::env::temp_dir().join(format!("t3pwa-prune-{}", Uuid::new_v4()));
    let cfg = AppConfig {
        data_dir: tmp_dir.clone(),
        use_keychain: false,
        ..Default::default()
    };
    let state = AppState::new(cfg).unwrap();

    let ua_secret = SecretKey::random(&mut rand::thread_rng());
    let ua_pub_b64 =
        URL_SAFE_NO_PAD.encode(ua_secret.public_key().to_encoded_point(false).as_bytes());
    let auth_b64 = URL_SAFE_NO_PAD.encode([9u8; 16]);

    let live = state
        .upsert_subscription(
            format!("http://{push_addr}/push/live"),
            ua_pub_b64.clone(),
            auth_b64.clone(),
            SubscriptionMode::Declarative,
            "Live iPhone".into(),
            Some("https://pwa-a.example.com".into()),
        )
        .unwrap();
    state
        .upsert_subscription(
            format!("http://{push_addr}/push/dead"),
            ua_pub_b64,
            auth_b64,
            SubscriptionMode::ServiceWorker,
            "Expired iPad".into(),
            Some("https://pwa-b.example.net".into()),
        )
        .unwrap();

    let report = state.send_test_push().await.unwrap();
    assert_eq!(report.sent, 1);
    assert_eq!(report.failed, 1);
    assert_eq!(report.pruned, 1);

    let remaining = state.public_subscriptions();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, live.id);
    assert!(remaining[0].last_success_at.is_some());
    assert!(remaining[0].last_error.is_none());

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
async fn snapshot_required_resync_ignores_stale_exit_from_superseded_request() {
    let t3_server = Router::new()
        .route(
            "/.well-known/t3/environment",
            get(|| async {
                axum::Json(serde_json::json!({
                    "environmentId": "env-resync",
                    "label": "Resync Mac",
                    "serverVersion": "0.1.13-test",
                    "orchestrationProtocolVersion": 2
                }))
            }),
        )
        .route(
            "/ws",
            get(|ws: WebSocketUpgrade| async move {
                ws.on_upgrade(|mut socket| async move {
                    // Request 1: emit snapshot-required
                    let req1: serde_json::Value = match socket.next().await {
                        Some(Ok(AxumWsMessage::Text(t))) => serde_json::from_str(&t).unwrap(),
                        _ => return,
                    };
                    let rid1 = req1["id"].as_str().unwrap().to_string();
                    let need_resync = serde_json::json!({
                        "_tag": "Chunk",
                        "requestId": rid1,
                        "values": [{ "kind": "snapshot-required" }]
                    });
                    let _ = socket
                        .send(AxumWsMessage::Text(need_resync.to_string().into()))
                        .await;

                    // Wait for Ack(rid1) and Request 2
                    let mut rid2 = None;
                    for _ in 0..3 {
                        if let Some(Ok(AxumWsMessage::Text(t))) = socket.next().await {
                            let msg: serde_json::Value = serde_json::from_str(&t).unwrap();
                            if msg["_tag"] == "Request" {
                                rid2 = Some(msg["id"].as_str().unwrap().to_string());
                                break;
                            }
                        }
                    }
                    let rid2 = rid2.expect("expected second subscribeShell request after snapshot-required");

                    // Send stale Exit for rid1 — MUST NOT tear down the connection!
                    let stale_exit = serde_json::json!({
                        "_tag": "Exit",
                        "requestId": rid1,
                        "exit": { "_tag": "Success" }
                    });
                    let _ = socket
                        .send(AxumWsMessage::Text(stale_exit.to_string().into()))
                        .await;

                    // Now deliver fresh snapshot + synchronized on rid2
                    let fresh = serde_json::json!({
                        "_tag": "Chunk",
                        "requestId": rid2,
                        "values": [
                            {
                                "kind": "snapshot",
                                "snapshot": {
                                    "snapshotSequence": 200,
                                    "threads": [
                                        { "id": "thr-resynced", "title": "After resync", "status": "running" }
                                    ]
                                }
                            },
                            { "kind": "synchronized" }
                        ]
                    });
                    let _ = socket
                        .send(AxumWsMessage::Text(fresh.to_string().into()))
                        .await;

                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                })
            }),
        );
    let t3_addr = spawn_axum(t3_server).await;

    let tmp_dir = std::env::temp_dir().join(format!("t3pwa-resync-{}", Uuid::new_v4()));
    let state = AppState::new(AppConfig {
        upstream_url: format!("http://{t3_addr}"),
        data_dir: tmp_dir.clone(),
        use_keychain: false,
        ..Default::default()
    })
    .unwrap();
    state
        .set_t3_access_token("resync-token".into(), None)
        .unwrap();

    let task = tokio::spawn(run_listener_loop(Arc::clone(&state)));

    for _ in 0..30 {
        let snap = state.ui_snapshot();
        if snap.listener.last_sequence == Some(200) && snap.counts.running_count == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    task.abort();

    let snap = state.ui_snapshot();
    assert_eq!(snap.listener.last_sequence, Some(200));
    assert_eq!(snap.counts.running_count, 1);
    assert_eq!(
        snap.listener.reconnect_count, 0,
        "stale Exit from superseded request must not force a reconnect"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[tokio::test]
async fn multi_origin_subscriptions_receive_tailored_navigate_icon_and_vapid_sub() {
    struct CapturedPush {
        auth: String,
        body: Vec<u8>,
    }

    let rec_a: Arc<Mutex<Vec<CapturedPush>>> = Arc::new(Mutex::new(Vec::new()));
    let rec_b: Arc<Mutex<Vec<CapturedPush>>> = Arc::new(Mutex::new(Vec::new()));
    let rec_a_c = Arc::clone(&rec_a);
    let rec_b_c = Arc::clone(&rec_b);

    let push_service = Router::new()
        .route(
            "/push/dev-a",
            post(move |headers: HeaderMap, body: axum::body::Bytes| {
                let rec = Arc::clone(&rec_a_c);
                async move {
                    rec.lock().unwrap().push(CapturedPush {
                        auth: headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string(),
                        body: body.to_vec(),
                    });
                    StatusCode::CREATED
                }
            }),
        )
        .route(
            "/push/dev-b",
            post(move |headers: HeaderMap, body: axum::body::Bytes| {
                let rec = Arc::clone(&rec_b_c);
                async move {
                    rec.lock().unwrap().push(CapturedPush {
                        auth: headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string(),
                        body: body.to_vec(),
                    });
                    StatusCode::CREATED
                }
            }),
        );
    let push_addr = spawn_axum(push_service).await;

    let tmp_dir = std::env::temp_dir().join(format!("t3pwa-multiorigin-{}", Uuid::new_v4()));
    let state = AppState::new(AppConfig {
        data_dir: tmp_dir.clone(),
        use_keychain: false,
        ..Default::default()
    })
    .unwrap();

    let ua_secret = SecretKey::random(&mut rand::thread_rng());
    let ua_pub_b64 =
        URL_SAFE_NO_PAD.encode(ua_secret.public_key().to_encoded_point(false).as_bytes());
    let auth_bytes = [11u8; 16];
    let auth_b64 = URL_SAFE_NO_PAD.encode(auth_bytes);

    state
        .upsert_subscription(
            format!("http://{push_addr}/push/dev-a"),
            ua_pub_b64.clone(),
            auth_b64.clone(),
            SubscriptionMode::Declarative,
            "iPhone Domain A".into(),
            Some("https://domain-a.example.com".into()),
        )
        .unwrap();
    state
        .upsert_subscription(
            format!("http://{push_addr}/push/dev-b"),
            ua_pub_b64,
            auth_b64,
            SubscriptionMode::Declarative,
            "iPad Domain B".into(),
            Some("https://domain-b.example.net".into()),
        )
        .unwrap();

    let report = state.send_test_push().await.unwrap();
    assert_eq!(report.sent, 2);
    assert_eq!(report.failed, 0);

    let parse_push = |p: &CapturedPush| -> (serde_json::Value, serde_json::Value) {
        let jwt = p
            .auth
            .strip_prefix("vapid t=")
            .unwrap()
            .split(',')
            .next()
            .unwrap();
        let claims: serde_json::Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(jwt.split('.').nth(1).unwrap()).unwrap())
                .unwrap();
        let dec = decrypt_aes128gcm(&ua_secret, &auth_bytes, &p.body).unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&dec).unwrap();
        (claims, payload)
    };

    let (claims_a, payload_a) = parse_push(&rec_a.lock().unwrap()[0]);
    assert_eq!(claims_a["sub"], "https://domain-a.example.com");
    assert_eq!(payload_a["notification"]["navigate"], "https://domain-a.example.com/");
    assert_eq!(
        payload_a["notification"]["icon"],
        "https://domain-a.example.com/apple-touch-icon.png"
    );

    let (claims_b, payload_b) = parse_push(&rec_b.lock().unwrap()[0]);
    assert_eq!(claims_b["sub"], "https://domain-b.example.net");
    assert_eq!(payload_b["notification"]["navigate"], "https://domain-b.example.net/");
    assert_eq!(
        payload_b["notification"]["icon"],
        "https://domain-b.example.net/apple-touch-icon.png"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
