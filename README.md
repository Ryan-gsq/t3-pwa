<p align="center">
  <img src="assets/AppIcon-1024.png" width="120" height="120" alt="t3-pwa App Icon" />
</p>

<h1 align="center">t3-pwa</h1>

<p align="center">
  <strong>macOS Menu Bar Companion, Reverse Proxy, T3 Code WS Monitor &amp; Declarative Web Push Bridge for T3 Code PWA</strong>
</p>

<p align="center">
  <b>English</b> | <a href="README.zh-CN.md">简体中文</a>
</p>

---

## Screenshots

<table>
  <tr>
    <td align="center" width="58%">
      <img src="docs/screenshots/menubar-preview.png" alt="macOS Menu Bar Companion" /><br />
      <sub><b>macOS Menu Bar Companion</b> — Live status counts (<code>T3 !1·2</code>), WS sequence diagnostics, one-click pairing &amp; test push</sub>
    </td>
    <td align="center" width="42%">
      <img src="docs/screenshots/pwa-panel.png" alt="iOS Home Screen PWA Control Panel" /><br />
      <sub><b>iOS / Mobile PWA Panel (<code>/_t3pwa/panel</code>)</b> — Declarative Web Push subscription, desktop settings sync &amp; edge-docking status pill</sub>
    </td>
  </tr>
</table>

---

## Features

1. **Configurable Local Reverse Proxy** (default `0.0.0.0:3774` → upstream `http://127.0.0.1:3773`)
   - Injects same-origin `/_t3pwa/ios-adapt.js` and `/_t3pwa/pwa-push.js` strictly into genuine `200 OK text/html` documents (`/` and `/<environmentId>/<threadId>`).
   - Handles compressed upstream HTML (`gzip` / `br` / `deflate`) with a 4 MiB decompression limit, while surgically preserving upstream `Content-Security-Policy` (e.g., `frame-ancestors 'none'`). Zero inline `<script>` injection.
   - Bidirectionally forwards `/ws` upgrades (`?orchestrationProtocol=2`) with upstream-negotiated `Sec-WebSocket-Protocol`, `X-Forwarded-Host`, and optional shared Bearer auto-login (`auto_login_t3_web = true`, stripping stale `t3_session_*` cookies on same-origin requests).
   - Streams `/api/*`, `/oauth/*`, static assets, SSE streams, and redirects/`Set-Cookie` untouched with RFC 7230 hop-by-hop header stripping.

2. **Built-in iOS Touch & Gesture Adaptation** (`/_t3pwa/ios-adapt.js`, no phone-side Clash/Shadowrocket script injection needed)
   - 500ms long-press Hover (`:hover` / `@media (hover: hover)` dynamic stylesheet patching)
   - Two-finger tap for context menu while preserving text selection
   - Synthetic mouse events on `selectionchange` for floating selection toolbars
   - Tap to dismiss Hover; left/right edge and body swipe gestures to toggle the sidebar

3. **Background T3 Code Orchestration Monitor**
   - Pairs with local T3 Code via official `t3 pair` + `POST /oauth/token` (RFC 8693 Token Exchange) with full scopes (`T3_FULL_SCOPES`), automatically revoking stale `t3-pwa` sessions and proactively renewing tokens before expiry.
   - Connects to `/ws?orchestrationProtocol=2` speaking typed Effect RPC JSON (`orchestration.subscribeShell`), with flow-control `Ack`, keepalive `Ping/Pong` timeout detection, `snapshot-required` resync, cross-process `t3-pwa pair` hot-reload, and exponential backoff reconnect.
   - Silently hydrates initial snapshots and emits deduplicated notifications for **Task Completed**, **Approval / Input Needed**, **Guest Request**, **Task Failed / Usage Limit**, plus optional debounced **Silent Status Overview** pushes (`tag: "t3-status-overview"`) to keep the Home Screen badge & overview fresh.

4. **Declarative Web Push + Service Worker Fallback**
   - Pure Rust **RFC 8292 (VAPID ES256)** and **RFC 8291 (`aes128gcm`)** end-to-end encryption with bounded-concurrent delivery and automatic HTTP 404/410 subscription pruning.
   - Builds WebKit `NotificationJSONParser.cpp`-compatible Declarative Web Push JSON (`web_push: 8030`, `app_badge`, `mutable: false`, `notification.navigate` deep links).
   - **Zero-config Multi-Domain Origin Detection**: Automatically records each device's HTTPS origin (`Origin` / `X-Forwarded-Proto` + `X-Forwarded-Host`) at subscription time, so devices accessing via different domains (e.g. Tailscale + custom domain) each receive matching `navigate`, `icon`, and VAPID `sub`.
   - **iOS 18.4+ / Safari 18.5+**: Uses `window.pushManager.subscribe(...)` directly — OS renders notifications, deep-links to the thread, and updates the Home Screen badge without a Service Worker.
   - **iOS 16.4–18.3 / Desktop Browsers**: Falls back automatically to `/_t3pwa/sw.js` (`Service-Worker-Allowed: /`) using the exact same `web_push: 8030` payload.

5. **Bilingual UI & Notifications (`en` / `zh`) + Cross-Platform Builds**
   - Automatically detects OS locale (Chinese locales use `zh`, all others default to English `en`).
   - Host language can be switched anytime from the macOS menu bar (**Language / 语言**), `--language`, `T3_PWA_LANGUAGE`, or `config.toml`; the Web PWA panel follows the host language by default and also supports per-device manual override (`Auto / EN / 中`).
   - Runs as a native system tray / menu bar companion on **macOS, Windows, and Linux desktop** (automatically falling back to headless mode on servers without a display or when `--headless` is passed), with automated GitHub Actions builds and releases for **macOS (arm64 + x86_64)**, **Linux (x86_64)**, and **Windows (x86_64)**.

6. **Security & Secrets**
   - Stores VAPID private key and T3 access token in **macOS Keychain** (`com.t3pwa.secrets`), falling back to `0600` local files on non-Keychain environments.
   - Secures `/_t3pwa/api/*` with `HttpOnly; SameSite=Strict` (`Secure` under HTTPS) `t3pwa_session` cookies, CSRF checks (`Sec-Fetch-Site` + `Origin` fallback), same-origin auto-pair by default (or optional 8-char manual pairing code with 5-attempt brute-force lockout via `require_pwa_pairing_code = true`), and compile-time `AuthenticatedPwa` extraction.

---

## Quick Start

### 1. Build Release Binary (or macOS `.app` Bundle)

```bash
git clone https://github.com/Ryan-gsq/t3-pwa.git
cd t3-pwa
cargo build --release
# Optional: package into dist/T3 PWA.app
./scripts/package-app.sh
```

### 2. Pair with Local T3 Code

Ensure T3 Code is running on `127.0.0.1:3773`, then run:

```bash
./target/release/t3-pwa pair
# Or supply a one-time pairing token manually:
./target/release/t3-pwa pair --token "<one-time-pairing-token>"
```

### 3. Run

```bash
# macOS Menu Bar app (default)
./target/release/t3-pwa

# Headless CLI mode (with optional auto-pair on startup)
./target/release/t3-pwa run --headless --auto-pair
```

Menu bar status indicators: `T3` (idle), `T3 ●2` (2 running), `T3 !1·2` (1 needs approval/input, 2 running), `T3 ○` (reconnecting), `T3 ?` (unpaired).

---

## Configuration

Default config path: `~/Library/Application Support/t3-pwa/config.toml`

```toml
listen_addr = "0.0.0.0:3774"
upstream_url = "http://127.0.0.1:3773"
language = "auto" # "auto" | "en" | "zh"
use_keychain = true
notify_on_completion = true
notify_on_failure = true
notify_on_attention = true
notify_status_overview = true
status_overview_debounce_secs = 3
require_pwa_pairing_code = false
auto_login_t3_web = true
```

Environment variable overrides (all centralized in `src/config.rs`):
`T3_PWA_LISTEN_ADDR`, `T3_PWA_UPSTREAM_URL`, `T3_PWA_DATA_DIR`, `T3_PWA_USE_KEYCHAIN`, `T3_PWA_PAIRING_CODE`, `T3_PWA_UPSTREAM_TOKEN`, `T3_PWA_LANGUAGE`.

---

## Switching Tailscale Serve & Rollback

Before switching your live HTTPS endpoint, verify `http://127.0.0.1:3774/` and `http://127.0.0.1:3774/_t3pwa/panel` locally.

```bash
# Check existing Tailscale Serve config
tailscale serve status

# Switch HTTPS ingress to t3-pwa
tailscale serve --bg http://127.0.0.1:3774

# Instant rollback to T3 Code directly
tailscale serve --bg http://127.0.0.1:3773
```

---

## iPhone Home Screen PWA Setup

1. Open your HTTPS T3 Code URL in Safari and tap **Share → Add to Home Screen** (if not already added).
2. Launch the PWA from your Home Screen.
3. Tap the floating status pill on the screen edge (or visit `/_t3pwa/panel`).
4. Tap **开启通知并订阅本机** (Enable Notifications & Subscribe) and grant notification permission (iOS 18.4+ uses Declarative Web Push).
5. Tap **发送测试推送** (Send Test Push) to confirm lock-screen delivery, deep-link navigation, and Home Screen badge updates.

---

## macOS Auto-Start (LaunchAgent)

Save to `~/Library/LaunchAgents/com.t3pwa.agent.plist` and load with `launchctl load ~/Library/LaunchAgents/com.t3pwa.agent.plist`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.t3pwa.agent</string>
  <key>ProgramArguments</key>
  <array>
    <string>/path/to/t3-pwa/target/release/t3-pwa</string>
    <string>run</string>
    <string>--auto-pair</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>StandardOutPath</key>
  <string>/tmp/t3-pwa.out.log</string>
  <key>StandardErrorPath</key>
  <string>/tmp/t3-pwa.err.log</string>
</dict>
</plist>
```

---

## Architecture & Quality Gates

See [docs/architecture/OVERVIEW.md](docs/architecture/OVERVIEW.md) and [docs/architecture/ADR.md](docs/architecture/ADR.md) for the strict downward-layered DAG architecture and design decisions.

Run all checks (Clippy `-D warnings`, unit/integration/architecture-guard tests, JS & shell syntax checks):

```bash
./scripts/verify.sh
```
