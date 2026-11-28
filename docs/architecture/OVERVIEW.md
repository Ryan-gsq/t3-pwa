# t3-pwa Architecture Overview & Governance Map

> **Single Source of Truth** for module boundaries, dependency direction, state ownership, and external contracts.
> Enforced automatically by `tests/architecture.rs` and `scripts/verify.sh`.

---

## 1. System Purpose & External Contracts

`t3-pwa` is a macOS menu-bar companion and local reverse proxy for the **T3 Code** Home Screen PWA:

1. **HTTP / WebSocket Reverse Proxy** (`0.0.0.0:3774` -> `http://127.0.0.1:3773`)
   - Injects same-origin scripts (`/_t3pwa/ios-adapt.js`, `/_t3pwa/pwa-push.js`) exclusively into genuine `200 OK text/html` document responses (supporting `gzip`, `br`, `deflate` with decompression-bomb protection) while surgically preserving upstream CSP (`frame-ancestors 'none'`, `default-src` fallbacks, etc.).
   - Transparently streams non-HTML responses (API JSON, SSE, static assets, auth redirects/`Set-Cookie`) with full RFC 7230 dynamic `Connection` hop-by-hop stripping, and bidirectionally forwards WebSocket upgrades (`/ws?orchestrationProtocol=2`, propagating upstream-negotiated `Sec-WebSocket-Protocol`, `X-Forwarded-Host`, and optional shared Bearer auth).
2. **T3 Code Orchestration Listener**
   - Connects to upstream T3 Code `/ws?orchestrationProtocol=2` using typed Effect RPC JSON (`orchestration.subscribeShell`), with request-ID scoped `snapshot-required` resync, keepalive pong-timeout detection, cross-process token hot-reload, and in-stream proactive token renewal.
   - Maintains an in-memory `ThreadTracker` state machine; suppresses initial-snapshot notifications and emits bounded, deduplicated state-transition events (completion, approval/input needed, guest request, failure, usage limit).
3. **Declarative Web Push Bridge (RFC 8030 / 8291 / 8292)**
   - Pure Rust VAPID ES256 JWT signing and RFC 8291 `aes128gcm` encryption/decryption with bounded-concurrent delivery (`buffer_unordered(8)`).
   - Constructs WebKit-compatible `web_push: 8030` declarative payloads (with `app_badge`, `mutable: false`, deep-link `navigate`), with Service Worker fallback (`/_t3pwa/sw.js`) for older browsers.
4. **Control Plane & macOS Menu Bar UI**
   - Same-origin `/_t3pwa/panel` and `/_t3pwa/api/*` endpoints secured by compile-time `AuthenticatedPwa` extraction, `t3pwa_session` (`HttpOnly; SameSite=Strict`), CSRF guards (`Sec-Fetch-Site` + `Origin` fallback), and optional 8-char pairing code with brute-force lockout.
   - macOS accessory menu bar status indicator (`T3`, `T3 ●N`, `T3 !A·R`, `T3 ○`, `T3 ?`).

### Preserved External Contracts

| Surface | Contract |
| :--- | :--- |
| CLI | `t3-pwa [--config <path>] [run \| pair \| status \| test-push \| init-config]` |
| Config File | TOML `AppConfig` (`#[serde(default)]`) at `~/Library/Application Support/t3-pwa/config.toml` |
| Env Overrides | `T3_PWA_LISTEN_ADDR`, `T3_PWA_UPSTREAM_URL`, `T3_PWA_DATA_DIR`, `T3_PWA_USE_KEYCHAIN`, `T3_PWA_PAIRING_CODE`, `T3_PWA_UPSTREAM_TOKEN`, `T3_PWA_LANGUAGE` |
| Persistence | `data_dir/state.json`, `data_dir/secrets.json` (0600), macOS Keychain `com.t3pwa.secrets` (`vapid_private_key`, `t3_access_token`) |
| HTTP Assets | `/_t3pwa/ios-adapt.js`, `/_t3pwa/pwa-push.js`, `/_t3pwa/sw.js` (`Service-Worker-Allowed: /`), `/_t3pwa/panel` |
| HTTP API | `/_t3pwa/api/{session,auto-pair,pair,logout,status,desktop-settings,vapid-public-key,subscriptions,subscriptions/{id},test-push}` |

---

## 2. Layered Architecture (Strict Downward DAG — Zero Peer Edges)

Every module in Layers 0–3 may import **only** strictly lower layers (`dst_layer < src_layer`). Zero circular dependencies and zero peer imports exist, enforced automatically by `tests/architecture.rs`.

```
Layer 3 — Adapters & Entrypoints (zero peer imports)
  ├── main.rs        Thin CLI composition root
  ├── menubar.rs     macOS menu bar adapter + pure unit-testable tray/menu formatters
  ├── listener.rs    Background WS worker loop (pong keepalive, in-stream renewal, resync)
  └── proxy/
        ├── mod.rs     Router wiring, ProxyContext, embedded assets, CSRF origin/metadata guard
        ├── api.rs     AuthenticatedPwa extractor, session cookies, /_t3pwa/api/* handlers
        ├── forward.rs Shared HTTP/WS forwarding policy, cookie stripping, RFC 7230 hop-by-hop, WS pipe
        └── html.rs    HTML eligibility, bounded gzip/br/deflate decompression, script injection, CSP rewriting

Layer 2 — Runtime State & Use-Case Coordination
  └── state.rs       Encapsulated AppState (single owner of private locks, SecureStore, token cache,
                     T3 pairing workflows, Web Push orchestration, and UI watch notifications)

Layer 1 — Pure Protocols, Crypto & Persistence (zero dependency on AppState)
  ├── storage.rs     Private SecureStore (state.json, secrets.json, macOS Keychain, atomic 0600 writes,
  │                  corrupt-file quarantine, cross-process token reload, session hashing)
  ├── webpush.rs     RFC 8030/8291/8292 Declarative Web Push crypto, key validation, VAPID,
  │                  bounded-concurrent delivery
  └── t3/
        ├── mod.rs     T3Client deep facade (HTTP API, WS connect, scope SSOT, local `t3 pair` CLI)
        └── rpc.rs     Typed Effect RPC JSON wire protocol (Request, Control, Frame, ShellStreamItem)

Layer 0 — Pure Foundation (zero internal crate dependencies)
  ├── config.rs      AppConfig SSOT, ALL env vars, canonical route constants, path resolvers,
  │                  URL helpers, and canonical HTTP client factories (`build_*_http_client`)
  └── domain.rs      Pure domain models & deterministic state machine (ThreadTracker, TaskCounts,
                     NotificationEvent with bounded UTF-8 body, ListenerDiagnostics,
                     forgiving SubscriptionMode, StoredSubscription, T3Token, PairingOutcome,
                     PairingError, UiSnapshot)
```

---

## 3. State Ownership Map

| State | Authoritative Owner | Persistence | Synchronization / Invariant |
| :--- | :--- | :--- | :--- |
| Effective `AppConfig`, routes & env overrides | `config::AppConfig` (immutable after startup) | `config.toml` | Loaded once at startup; ALL env vars parsed exclusively in `config.rs` |
| `t3_access_token` + expiry | `AppState` (backed by private `SecureStore`) | Keychain `t3_access_token` / `secrets.json` + `state.json` | Strict `store -> cached_t3_token` lock ordering; `upstream_token_override` honored uniformly; supports cross-process reload via `reload_t3_token_from_storage` |
| `VapidKeyPair` | `AppState` (loaded/generated at boot) | Keychain `vapid_private_key` / `secrets.json` | Immutable for process lifetime |
| Push subscriptions, PWA session hashes, dedupe keys | `AppState` -> `SecureStore` | `state.json` (atomic 0600, unique tmp file) | Single atomic persist per operation; dead 404/410 pruning matches `(id, p256dh)` |
| `ThreadTracker` (live thread map & `last_sequence`) | `listener::run_listener_loop` | In-memory (re-hydrated from WS) | Pure deterministic state machine; monotonic `last_sequence` (reset on `begin_full_resync`) |
| `ListenerDiagnostics`, `TaskCounts`, `last_push_summary` | `AppState` | In-memory | Every mutator automatically triggers `notify_ui()` |
| PWA Pairing Code + brute-force lockout | `AppState` | In-memory | Constant-time verification; 5 same-origin failures -> 60s lockout (CSRF rejected prior) |
| Frontend UI state (FAB position, hidden flag, sub ID) | `assets/pwa-push.js` | `localStorage` | Single in-flight deduplicated `refreshStatus()` promise + `runBusy()` action guard |

---

## 4. Resolved Entropy & Norm Deviations (Baseline `9c1e9a2` -> Current)

| # | Category | Finding in Baseline (`9c1e9a2`) | Resolution & Enforcement |
| :--- | :--- | :--- | :--- |
| E1 | Circular Dependency | `state.rs` <-> `webpush.rs` circular module dependency | Eliminated via Layer 0 `domain.rs` & state-free `webpush.rs`; enforced by `tests/architecture.rs` |
| E2 | State Encapsulation | Raw `pub store: Mutex`, `pub listener_diag`, `pub counts`, `pub last_push_summary`, split-brain `cached_t3_token` | Private fields + invariant methods + strict lock order in `src/state.rs`; enforced by `tests/architecture.rs` |
| E3 | Env Var SSOT | `T3_PWA_UPSTREAM_TOKEN` hidden in `storage.rs` | Centralized in `src/config.rs` (`load_with_env`); enforced by `tests/architecture.rs` |
| E4 | Duplicated Logic | `T3_FULL_SCOPES` vs hand-duplicated `T3_PAIR_SCOPE_STRING` | Derived via `t3_scope_string()` |
| E5 | Duplicated Logic | `thread_navigate_url` unused; duplicated in `webpush.rs` | Single `config::format_thread_navigate_url` used everywhere |
| E6 | Duplicated Logic | `~/.t3/bin/t3`, `~/.t3/userdata`, `/_t3pwa/*` paths duplicated | Canonical resolvers & `ROUTE_*` constants in `src/config.rs` |
| E7 | Duplicated Logic | Auto-login Bearer, stale cookie strip, `X-Forwarded-Host` duplicated in HTTP & WS | Single forwarding policy + RFC 7230 hop-by-hop in `src/proxy/forward.rs` (reused by `html.rs`) |
| E8 | Duplicated Logic | T3 pairing workflow duplicated in `main.rs` & `listener.rs`; `menubar -> listener` peer edge | Unified `AppState::pair_with_token` & `pair_via_local_t3_cli` in Layer 2 |
| E9 | Duplicated Logic | 7x manual auth checks & 2x cookie builders in `proxy.rs` | Compile-time `AuthenticatedPwa` extractor & single cookie builder in `src/proxy/api.rs`; enforced by `tests/architecture.rs` |
| E10 | Duplicated Logic | 5 scattered `reqwest::Client` builders (1 timeout-less!) | Canonical `build_*_http_client` in `src/config.rs` + pooled client on `AppState`; enforced by `tests/architecture.rs` |
| E11 | Duplicated Logic | Test push duplicated in `main.rs`, `menubar.rs`, `proxy.rs` | Single `AppState::send_test_push()` |
| E12 | Duplicated Logic | 40-line RFC 8291 decryption copy-pasted in `tests/integration.rs` | Single `webpush::decrypt_aes128gcm` |
| E13 | God Modules | `proxy.rs` (1,125 lines) & `listener.rs` (909 lines) | Decomposed into `proxy/{mod,api,forward,html}.rs`, `t3/{mod,rpc}.rs`, and slim `listener.rs` |
| E14 | Bugs & Hardening | `project.updated` sequence overwrite, stale `Exit` killing resync, unbounded `last_error` breaking RFC 8291, HTML decompression bomb, blocking `std::fs` in async handler, CSRF on `pair`/`logout`, unvalidated push keys, `pwa-push.js` XSS & double `/auto-pair`, `pbcopy`/`open` zombies, keepalive pong timeout, in-stream renewal, cross-process `t3-pwa pair` reload | All fixed with dedicated unit & integration regression tests |
| E15 | Dependencies & Lints | Unused `http`, `http-body-util`, `hyper`, `p256` `pkcs8`/`pem`; 11 Clippy warnings | Pruned unused crates/features, used `thiserror` & `tower::ServiceExt`, added `unsafe_code = "forbid"` + zero-warning Clippy gate in `scripts/verify.sh` |
