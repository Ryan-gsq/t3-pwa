# Architecture Governance Progress & Optimization Task Pool

- **Branch**: `main` (merged from `refactor/architecture-governance`)
- **Baseline Commit**: `9c1e9a2` (`chore: record initial baseline snapshot before architecture governance`)
- **Baseline Metrics**: 13 unit tests + 3 integration tests; 11 Clippy warnings; 1 circular module dependency (`state <-> webpush`); 3 unused Cargo dependencies; 2 god modules (`proxy.rs` 1,125 lines, `listener.rs` 909 lines).

---

## Completed Batches

- [x] **Batch 0 — Baseline Audit & Governance Setup** (`dce05a4`): Full codebase read (6,836 lines across 15 files), baseline commit `9c1e9a2`, isolated worktree setup, architecture map (`OVERVIEW.md`), ADRs (`ADR.md`), and task pool (`PROGRESS.md`).
- [x] **Batch 1 — Pure Domain Layer & Config SSOT (`T1`)** (`1712909`): Extracted `src/domain.rs` (`SubscriptionMode`, `T3Token` with redacted `Debug`, `PairingError`, `ThreadTracker` with `advance_sequence` fixing `project.updated` sequence overwrite, deleted dead `reset_for_resync`), centralized all `T3_PWA_*` env vars (including `T3_PWA_UPSTREAM_TOKEN`), path resolvers, URL helpers, and canonical HTTP client factories in `src/config.rs`, and migrated all callers in one closed loop.
- [x] **Batch 2 — Decouple `storage` & `webpush` (`T2`)** (`8f5c46f`): Eliminated the `state <-> webpush` circular dependency by making `webpush::deliver_to_subscriptions` pure & bounded-concurrent (`buffer_unordered(8)`), promoted `decrypt_aes128gcm` to delete duplicated crypto in `tests/integration.rs`, added in-memory secret caching + unique atomic temp files + single atomic `apply_push_results` in `storage.rs`, and unified `send_test_push` / `dispatch_push` on `AppState`.
- [x] **Batch 3 — Encapsulate `AppState` & Extract Deep `t3` Client (`T3`)** (`a79b619`): Made all `AppState` locks and `SecureStore` private behind invariant-preserving methods, shared pooled API HTTP client via `AppState`, extracted `src/t3/{mod,rpc}.rs` (`T3Client`, `T3_FULL_SCOPES` SSOT, typed `RpcFrame`/`ShellStreamItem`), slimmed `src/listener.rs` by >500 lines with instant reconnect and unified pairing.
- [x] **Batch 4 — Decompose `proxy` Monolith (`T4`)** (`4233bb1`): Replaced 1,100-line `src/proxy.rs` with cohesive `src/proxy/{mod,api,forward,html}.rs`, enforced authentication at compile time via Axum `AuthenticatedPwa` extractor, consolidated session cookie construction and typed DTOs, unified HTTP/WS upstream forwarding + auto-login Bearer + stale cookie stripping + RFC 7230 dynamic `Connection` hop-by-hop stripping, and switched `api_desktop_settings` to non-blocking `tokio::fs`.
- [x] **Batch 5 — Menubar, Cargo Lints/Deps & Frontend Hardening (`T5`)** (`5d79baa`): Extracted pure platform-independent tray/menu formatters & AppleScript escaping with unit tests in `src/menubar.rs`, pruned unused Cargo dependencies (`http`, `http-body-util`, `hyper`, unused `p256` `pkcs8`/`pem` features), enabled `[lints.rust] unsafe_code = "forbid"` and Clippy gates in `Cargo.toml`, and hardened `assets/pwa-push.js` (XSS HTML escaping, deduplicated `/auto-pair` & `hideFab`, wired up `runBusy` double-submit guard, centralized `ROUTES`).
- [x] **Batch 6 — Enforceable Architecture Guards, Contract & Regression Tests (`T6`)** (`87b244a`): Added `tests/architecture.rs`, expanded `proxy::api` (`tower::ServiceExt`) and `tests/integration.rs` regression tests, and added `scripts/verify.sh`.
- [x] **Batch 7 — Independent Adversarial Audit & Round-2 Remediation (`T7`)**: Ran an independent read-only audit against `9c1e9a2` (uncovering 7 P0 bugs/regressions, 5 P1 architecture/security improvements, and 3 P2 cleanups) and remediated every single finding:
  - Restored cross-process `t3-pwa pair` hot-reloading (`SecureStore::reload_t3_access_token` + `AppState::reload_t3_token_from_storage` off worker thread via `spawn_blocking`).
  - Fixed `T3_PWA_UPSTREAM_TOKEN` override precedence & strict `store -> cached_t3_token` lock ordering; secret persisted before `state.json` expiry.
  - Lifted `pair_with_token`/`pair_via_local_t3_cli` onto `AppState` (Layer 2), achieving **zero Layer 3 peer dependencies**.
  - Fixed `snapshot-required` resync (`request_id` filtering on `RpcFrame::Chunk` and `RpcFrame::Exit`), added WS keepalive pong timeout and hourly in-stream token renewal, and per-item fault-tolerant snapshot thread parsing.
  - Bounded `NotificationEvent::body()` on UTF-8 char boundaries (preventing >3993-byte RFC 8291 failures) and bounded HTML decompression to 4 MiB (preventing OOM bombs).
  - Made `SubscriptionMode` + `PersistedStateFile` forgiving on legacy `state.json`, atomically quarantined corrupt files via `fs::rename`, and keyed 410 pruning by `(id, p256dh)`.
  - Added CSRF guards (`Sec-Fetch-Site` + `Origin` fallback) to `api_pair` & `api_logout`, cryptographic `p256dh`/`auth` validation at registration, RFC 7230 hop-by-hop + CSP `default-src` fallback in `html.rs`, multi-header `Connection` upgrade detection, upstream-negotiated WS subprotocol propagation, and proxy connect timeouts.
  - Fixed `assets/pwa-push.js` concurrent double `/auto-pair` on `/_t3pwa/panel` via in-flight promise deduplication and surfaced non-401 status errors.
  - Reaped `pbcopy`/`open` children in `menubar.rs`, narrowed library visibility (`mod storage;`, `pub(crate)`), deleted remaining dead code (`revoke_all_pwa_sessions`, unused `thread_navigate_url` wrapper, unread fields), and replaced naive string matching in `tests/architecture.rs` with a tokenized Rust/JS guard suite.
- [x] **Batch 8 — Reconcile Concurrent `main` Feature (Silent Status Overview Push)**: Ported concurrent additions detected in `main`'s working tree (`notify_status_overview`, `status_overview_debounce_secs`, `ThreadTracker::running_thread_titles`, `DeclarativePushPayload::status_overview` reusing `DeclarativePushPayload::build`, debounced silent overview push in `listener.rs` with resync cancellation, `renotify: !notif.silent` in `assets/sw.js`, and integration test assertions) cleanly onto the refactored architecture.

---

## Optimization Task Pool

| ID | Priority | Batch / Theme | Status | Summary |
| :--- | :--- | :--- | :--- | :--- |
| T1 | P0 | Domain & Config SSOT | Done | Extracted `src/domain.rs` and consolidated all env vars, routes, path resolvers, URL helpers, and HTTP client factories in `src/config.rs`. |
| T2 | P0 | Decouple `storage` & `webpush` | Done | Broke `state <-> webpush` cycle; bounded-concurrent delivery, atomic `apply_push_results`, secret caching + cross-process reload, quarantine backup, shared `decrypt_aes128gcm`. |
| T3 | P0 | Encapsulate `AppState` & Extract `t3` Client | Done | Private `AppState` locks + invariant methods + Layer 2 pairing workflows, `src/t3/{mod,rpc}.rs` deep client & typed RPC, resilient `listener.rs`. |
| T4 | P0 | Decompose `proxy` Monolith | Done | Split into `proxy/{mod,api,forward,html}.rs`, compile-time `AuthenticatedPwa` extractor, CSRF + key validation, unified HTTP/WS/HTML forwarding + RFC 7230 hop-by-hop, bounded decompression, async `tokio::fs`. |
| T5 | P1 | Clean `menubar`, `main`, `Cargo.toml` & JS Assets | Done | Extracted testable `menubar` formatters + reaped child processes, pruned unused crates/features, added `[lints]` (`unsafe_code = "forbid"`), hardened `assets/pwa-push.js`. |
| T6 | P0 | Enforceable Architecture Guards & Expanded Tests | Done | Tokenized `tests/architecture.rs`, expanded API/integration regression tests, and `scripts/verify.sh`. |
| T7 | P0 | Independent Audit & Round-2 Convergence | Done | Full adversarial audit completed; all 7 P0, 5 P1, and P2 findings fixed and verified with regression tests. |

---

## Product Decisions (All Confirmed & Resolved)

1. **README vs Runtime Auth/Scope Defaults** *(Confirmed & Resolved)*:
   - Updated `README.md` (English) and `README.zh-CN.md` (简体中文) to match current runtime defaults (full scopes, `auto_login_t3_web = true`, `require_pwa_pairing_code = false`, silent status overview push, `0.0.0.0:3774`) with high-DPI screenshots.
2. **Per-Subscription Automatic Origin Detection** *(Confirmed & Resolved)*:
   - Removed global `public_origin` config/CLI/env/menu-bar setting entirely; each subscription automatically records its browser origin (`Origin` / `X-Forwarded-Proto` + `X-Forwarded-Host`) at registration time and receives tailored `navigate`, `icon`, and VAPID `sub` (supporting multiple domains simultaneously with zero configuration).
3. **macOS Keychain CLI vs Native `Security.framework`** *(Confirmed)*:
   - Confirmed keeping the zero-extra-dep `/usr/bin/security` CLI wrapper with in-memory secret caching and off-worker cross-process reload.
