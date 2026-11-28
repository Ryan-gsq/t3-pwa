<p align="center">
  <img src="assets/AppIcon-1024.png" width="120" height="120" alt="t3-pwa App Icon" />
</p>

<h1 align="center">t3-pwa</h1>

<p align="center">
  <strong>macOS 菜单栏伴侣应用、本地反向代理、T3 Code WS 监听与声明式 Web Push 桥接器</strong>
</p>

<p align="center">
  <a href="README.md">English</a> | <b>简体中文</b>
</p>

---

## 界面预览

<table>
  <tr>
    <td align="center" width="58%">
      <img src="docs/screenshots/menubar-preview.png" alt="macOS 菜单栏伴侣" /><br />
      <sub><b>macOS 菜单栏伴侣</b> — 实时任务计数（<code>T3 !1·2</code>）、WS 监听序号诊断、一键配对与测试推送</sub>
    </td>
    <td align="center" width="42%">
      <img src="docs/screenshots/pwa-panel.png" alt="iOS 主屏幕 PWA 控制面板" /><br />
      <sub><b>iOS / 移动端 PWA 面板（<code>/_t3pwa/panel</code>）</b> — 声明式 Web Push 订阅、桌面端配置同步与贴边悬浮胶囊</sub>
    </td>
  </tr>
</table>

---

## 核心特性

1. **可配置的本机反向代理**（默认监听 `0.0.0.0:3774`，转发至上游 `http://127.0.0.1:3773`）
   - 仅对真正的 `200 OK text/html` 文档响应（首页 `/` 及深链 `/<environmentId>/<threadId>`）服务端注入同源脚本 `/_t3pwa/ios-adapt.js` 与 `/_t3pwa/pwa-push.js`。
   - 自动处理上游 HTML 压缩（`gzip` / `br` / `deflate`，内置 4 MiB 解压防炸弹保护），精准保留原上游 `Content-Security-Policy`（如 `frame-ancestors 'none'`，并兼容 `default-src` 回退），无内联 `<script>`。
   - 严格按 HTTP `Upgrade: websocket` 双向转发 `/ws`（透传 `?orchestrationProtocol=2`、上游协商的 `Sec-WebSocket-Protocol`、`X-Forwarded-Host`），支持同源自动登录透传共享 Bearer 令牌（`auto_login_t3_web = true`，自动剥离过期 `t3_session_*` Cookie）。
   - `/api/*`、`/oauth/*`、静态资源、SSE 流式响应与重定向/`Set-Cookie` 零修改流式透传，完整遵循 RFC 7230 动态 `Connection` 逐跳头清理。

2. **内置 iOS 交互手势适配**（`/_t3pwa/ios-adapt.js`，无需手机端 Clash/Shadowrocket 注入脚本）
   - 500ms 长按触发 Hover（动态适配 `:hover` / `@media (hover: hover)` 样式表）
   - 双指轻点触发右键菜单（完整保留文本选区）
   - 正文选区浮条触发（`selectionchange` 合成鼠标事件）
   - 轻点收起 Hover；左右边缘及正文滑动手势开关侧栏

3. **Mac 后台实时监听 T3 Code 任务状态**
   - 通过官方 `t3 pair` + `POST /oauth/token`（RFC 8693 Token Exchange）建立完整权限配对（`T3_FULL_SCOPES`），刷新配对时自动清理 T3 Code 中的旧 `t3-pwa` 会话，并在运行期间自动续期与热重载外部 `t3-pwa pair` 令牌。
   - 连接 `/ws?orchestrationProtocol=2`，基于强类型 Effect RPC JSON（`orchestration.subscribeShell`）接收初始快照、增量 `thread.updated` / `thread.removed`、流控 `Ack`、`Ping/Pong` 心跳失联检测、`snapshot-required` 无断连重同步与指数退避重连。
   - 初始快照静默建表，仅对真实状态跃迁发送去重通知：**任务完成**、**待审批/待输入**、**访客请求**、**任务失败 / 用量限制**，并支持可配置防抖的**静默状态总览推送**（`tag: "t3-status-overview"`），实时同步运行任务数与主屏幕角标。

4. **Web Push（声明式优先 + Service Worker 兼容后备）与主屏幕角标**
   - 纯 Rust 实现 **RFC 8292 (VAPID ES256)** 与 **RFC 8291 (`aes128gcm`)** 端到端加密，支持有界并发投递与 HTTP 404/410 失效订阅自动清理。
   - 严格按 WebKit `NotificationJSONParser.cpp` 构造声明式 Web Push JSON（顶层 `web_push: 8030`、`app_badge`、`mutable: false` 及深链 `notification.navigate`）。
   - **零配置多域名自动识别**：订阅时按设备自动提取当前访问的 HTTPS 域名（`Origin` / `X-Forwarded-Proto` + `X-Forwarded-Host`）并持久化；同时使用多个域名（如 Tailscale 域名 + 自定义域名）时，每台设备收到的推送 `navigate`、图标与 VAPID `sub` 均精准匹配各自域名。
   - **iOS 18.4+ / Safari 18.5+**：直接通过 `window.pushManager.subscribe(...)` 订阅，系统原生渲染通知、点击直达对应会话并更新主屏幕角标，无需 Service Worker。
   - **旧版 iOS (16.4–18.3) / 桌面浏览器**：自动回退注册同源 `/_t3pwa/sw.js`（带 `Service-Worker-Allowed: /`），解析同一套 `web_push: 8030` 载荷。

5. **中英双语（`zh` / `en`）与全平台构建发布**
   - 默认自动检测系统语言（中文环境使用中文，其他环境默认回退英语 `en`）。
   - 主机端可通过 macOS 菜单栏 **「语言 / Language」**、`--language`、`T3_PWA_LANGUAGE` 或 `config.toml` 随时切换并持久化；Web PWA 面板默认跟随主机端语言，并支持在面板顶部手动切换（`自动 / EN / 中`）。
   - **macOS、Windows 与 Linux 桌面端**均支持原生系统托盘/菜单栏应用（无桌面显示环境或传入 `--headless` 时自动降级为无头后台模式）；内置 GitHub Actions 自动化 CI 与跨平台 Release 工作流（**macOS arm64/x86_64 + Linux x86_64 + Windows x86_64**）。

6. **安全与认证**
   - VAPID 私钥与 T3 访问令牌默认存入 **macOS Keychain**（`com.t3pwa.secrets`），无 Keychain 环境回退至 `0600` 权限本地文件。
   - `/_t3pwa/api/*` 使用 `HttpOnly; SameSite=Strict`（HTTPS 下自动附带 `Secure`）Cookie `t3pwa_session`、CSRF 防护（`Sec-Fetch-Site` + `Origin` 回退）与编译期 `AuthenticatedPwa` 提取器；默认同源自动配对（可设 `require_pwa_pairing_code = true` 开启 8 位手工配对码与 5 次失败锁定）。

---

## 快速开始

### 1. 构建 Release 二进制（或打包 macOS `.app`）

```bash
git clone https://github.com/Ryan-gsq/t3-pwa.git
cd t3-pwa
cargo build --release
# 可选：打包为 dist/T3 PWA.app
./scripts/package-app.sh
```

### 2. 与本地 T3 Code 配对

确认 T3 Code 已在 `127.0.0.1:3773` 运行后执行：

```bash
./target/release/t3-pwa pair
# 或手动传入一次性配对码：
./target/release/t3-pwa pair --token "<one-time-pairing-token>"
```

### 3. 启动应用

```bash
# macOS 菜单栏模式（默认）
./target/release/t3-pwa

# 无头终端模式（支持启动时自动配对）
./target/release/t3-pwa run --headless --auto-pair
```

菜单栏状态指示：`T3`（空闲）、`T3 ●2`（2 个运行中）、`T3 !1·2`（1 个待审批/输入、2 个运行中）、`T3 ○`（重连中）、`T3 ?`（未配对）。

---

## 配置文件与环境变量

默认配置文件位于 `~/Library/Application Support/t3-pwa/config.toml`：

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

环境变量覆盖（统一收口于 `src/config.rs`）：
`T3_PWA_LISTEN_ADDR`、`T3_PWA_UPSTREAM_URL`、`T3_PWA_DATA_DIR`、`T3_PWA_USE_KEYCHAIN`、`T3_PWA_PAIRING_CODE`、`T3_PWA_UPSTREAM_TOKEN`、`T3_PWA_LANGUAGE`。

---

## Tailscale Serve 切换与一键回滚

切换在线 HTTPS 入口前，建议先在本地验证 `http://127.0.0.1:3774/` 与 `http://127.0.0.1:3774/_t3pwa/panel`：

```bash
# 查看现有转发配置
tailscale serve status

# 切换到 t3-pwa 反向代理
tailscale serve --bg http://127.0.0.1:3774

# 异常时一键回滚至 T3 Code 3773 端口
tailscale serve --bg http://127.0.0.1:3773
```

---

## iPhone 主屏幕 PWA 配置步骤

1. 在 Safari 打开你的 HTTPS T3 Code 地址，点击 **「分享 → 添加到主屏幕」**（若已添加可直接打开）。
2. 从主屏幕图标启动 PWA。
3. 点击屏幕边缘的悬浮胶囊（或直接访问 `/_t3pwa/panel`）。
4. 点击 **「开启通知并订阅本机」** 并允许通知权限（iOS 18.4+ 自动启用声明式 Web Push）。
5. 点击 **「发送测试推送」**，验证锁屏通知、点击跳转会话及主屏幕角标同步。

---

## macOS 开机自启（LaunchAgent）

将以下内容保存为 `~/Library/LaunchAgents/com.t3pwa.agent.plist` 并执行 `launchctl load ~/Library/LaunchAgents/com.t3pwa.agent.plist`：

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

## 架构与质量门禁

详细模块分层、状态所有权与架构决策记录请参见 [docs/architecture/OVERVIEW.md](docs/architecture/OVERVIEW.md) 与 [docs/architecture/ADR.md](docs/architecture/ADR.md)。

运行完整验证门禁（Clippy `-D warnings`、单元/集成/架构守护测试、JS 与 Shell 语法检查）：

```bash
./scripts/verify.sh
```
