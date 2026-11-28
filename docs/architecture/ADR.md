# Architecture Decision Records (ADRs)

## ADR-001: Layered Acyclic Module Architecture & Pure Domain Extraction

- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: In baseline commit `9c1e9a2`, `src/state.rs` and `src/webpush.rs` formed a circular dependency (`state -> webpush::VapidKeyPair`, `webpush -> state::{AppState, NotificationEvent}`). Meanwhile `src/state.rs` mixed pure deterministic state machines (`ThreadTracker`) with runtime concurrency/persistence (`AppState`), and `src/storage.rs` defined API summary DTOs (`PublicSubscriptionSummary`).
- **Decision**:
  1. Introduce `src/domain.rs` (Layer 0) containing all pure domain types, value objects (`SubscriptionMode`, `T3Token`, `PairingOutcome`, `PairingError`), and the deterministic `ThreadTracker` state machine with zero internal dependencies.
  2. Refactor `src/webpush.rs` (Layer 1) to operate on pure data (`&VapidKeyPair`, `&[StoredSubscription]`, `&DeclarativePushPayload`) returning `PushBatchOutcome`, eliminating its dependency on `AppState`.
  3. Enforce strict downward layer dependencies (`dst_layer < src_layer`, zero peer edges) via tokenized source analysis in `tests/architecture.rs`.
- **Consequences**: Zero module cycles and zero Layer 3 peer dependencies; pure domain logic, crypto, storage, and upstream protocol can be modified and tested independently by parallel agents.

---

## ADR-002: Encapsulated `AppState` as Single Owner of Runtime State, Persistence & Pairing

- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: Callers across `main.rs`, `menubar.rs`, `proxy.rs`, `listener.rs`, and `webpush.rs` directly locked `state.store`, `state.listener_diag`, `state.counts`, and `state.last_push_summary` with `.unwrap()`, manually invoking `state.notify_ui()` and risking split-brain between `store.set_t3_access_token()` and `cached_t3_token`. Additionally, placing pairing workflows in `listener.rs` forced a Layer 3 peer dependency from `menubar` -> `listener`.
- **Decision**:
  1. Make `storage` private (`mod storage;`) and keep all internal locks and `SecureStore` private inside `AppState`.
  2. Enforce strict `store -> cached_t3_token` lock ordering for token updates and cross-process reloads (`reload_t3_token_from_storage`), with `upstream_token_override` taking uniform precedence across both listener and proxy auto-login.
  3. Host the canonical `pair_with_token` and `pair_via_local_t3_cli` workflows directly on `AppState` (Layer 2 -> Layer 1 `T3Client`).
- **Consequences**: Eliminates token cache desynchronization, removes ~45 scattered lock `.unwrap()` sites, removes the `menubar -> listener` peer edge, and preserves seamless cross-process `t3-pwa pair` hot-reloading.

---

## ADR-003: Single Source of Truth for Configuration, Routes, Env Vars & HTTP Clients

- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: `T3_PWA_UPSTREAM_TOKEN` was read directly inside `storage.rs`; `~/.t3/bin/t3`, `~/.t3/userdata`, and `/_t3pwa/*` route literals were duplicated across modules; `thread_navigate_url` existed in `config.rs` but was re-implemented in `webpush.rs`; five call sites independently built `reqwest::Client` instances (one without any timeout).
- **Decision**:
  1. Centralize ALL `T3_PWA_*` environment variable parsing (`load_with_env`), canonical `/_t3pwa/*` route constants (`ROUTE_*`), default path resolvers, and deep-link URL formatters (`format_thread_navigate_url`, `format_root_navigate_url`) in `src/config.rs`.
  2. Provide canonical HTTP client factories (`build_api_http_client`, `build_probe_http_client`, `build_proxy_http_client`) with explicit timeouts and share the API `reqwest::Client` through `AppState`.
  3. Enforce `env::var*` and HTTP client construction boundaries in `tests/architecture.rs`.
- **Consequences**: Adding or auditing any env var, route path, path default, or HTTP timeout requires inspecting a single file.

---

## ADR-004: Deep `t3` Client Module & Typed Effect RPC Protocol

- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: `src/listener.rs` (909 lines) mixed T3 Code HTTP endpoints, CLI pairing, Effect RPC JSON frame parsing (duplicated across `subscribeAuthAccess` and `orchestration.subscribeShell` via ad-hoc `serde_json::Value` traversal), duplicated scope constants (`T3_FULL_SCOPES` vs `T3_PAIR_SCOPE_STRING`), and the WS reconnect loop.
- **Decision**: Extract `src/t3/` (`mod.rs` + `rpc.rs`) exposing a deep `T3Client` facade (HTTP API + authenticated WS connection) and strongly-typed Effect RPC structs/enums (`RpcRequest`, `RpcControl`, `RpcFrame` with request-ID on both `Chunk` and `Exit`, `ShellStreamItem` with per-thread fault-tolerant parsing). Derive scope strings dynamically from `T3_FULL_SCOPES`. Keep `src/listener.rs` focused solely on the long-running monitoring loop (with keepalive pong-timeout and in-stream token renewal).
- **Consequences**: Eliminates duplicated JSON parsing and scope drift; `snapshot-required` resync safely ignores superseded `Exit`/`Chunk` frames; `T3Client` is reusable and independently testable without `AppState`.

---

## ADR-005: Decomposed `proxy` Module with Compile-Time Auth & Unified Forwarding

- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: `src/proxy.rs` (1,125 lines) mixed asset serving, 11 JSON API routes (7 manually repeating `if !is_pwa_authenticated`), HTTP/WS reverse proxying (duplicating auto-login Bearer injection, cookie stripping, and `X-Forwarded-Host`), and HTML/CSP rewriting.
- **Decision**: Split into four cohesive sub-modules (`proxy/{mod,api,forward,html}.rs`). Introduce an Axum `AuthenticatedPwa` extractor verified by `tests/architecture.rs`. Enforce CSRF checks (`Sec-Fetch-Site` + `Origin` fallback) on all state-mutating auth endpoints (`auto-pair`, `pair`, `logout`), validate Web Push `p256dh`/`auth` keys at registration time, extract a single upstream forwarding & RFC 7230 dynamic `Connection` hop-by-hop policy shared across HTTP, WS, and HTML paths, bound HTML decompression to 4 MiB, handle CSP `default-src` fallback, propagate upstream-negotiated WS subprotocols, and use async `tokio::fs` for desktop settings reads.
- **Consequences**: Impossible to add an unauthenticated protected API route; eliminates decompression-bomb OOM and cross-site lockout DoS; HTTP, WS, and HTML paths share uniform protocol semantics.

---

## ADR-006: Bounded Concurrent Web Push Delivery & Atomic Outcome Persistence

- **Date**: 2026-11-28
- **Status**: Accepted
- **Context**: `dispatch_payload_to_all` sent HTTP requests sequentially (one slow endpoint blocked all devices for up to 15s) and executed two separate `state.json` writes (`record_push_outcome` + `prune_subscriptions`).
- **Decision**: Deliver encrypted pushes concurrently using `futures_util::stream::buffer_unordered(8)`, truncate notification bodies on safe UTF-8 boundaries to stay well under RFC 8291's 3993-byte limit, persist outcomes + 404/410 pruning (keyed by `(id, p256dh)` to avoid racing re-upserts) in a single atomic `SecureStore::apply_push_results` disk write using unique sibling temp files, and quarantine corrupt JSON files atomically via `fs::rename`.
- **Consequences**: Faster multi-device notification delivery, guaranteed encryption safety even on huge error messages, zero temp-file rename races, and lossless legacy `state.json` migration.
