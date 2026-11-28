use crate::domain::{Language, LanguagePreference, ListenerPhase, UiSnapshot};
use crate::state::AppState;
use std::sync::Arc;

/// Pure, platform-independent tray title formatter for macOS menu bar indicator.
pub fn format_tray_title(snap: &UiSnapshot) -> String {
    if !snap.listener.connected {
        return match snap.listener.phase {
            ListenerPhase::Unpaired => "T3 ?".to_string(),
            _ => "T3 ○".to_string(),
        };
    }
    if snap.counts.pending_attention_count > 0 {
        format!(
            "T3 !{}·{}",
            snap.counts.pending_attention_count, snap.counts.running_count
        )
    } else if snap.counts.running_count > 0 {
        format!("T3 ●{}", snap.counts.running_count)
    } else {
        "T3".to_string()
    }
}

/// Pure formatted strings for the menu bar status & action items (unit-testable without GUI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuDisplayLabels {
    pub tray_title: String,
    pub tasks: String,
    pub proxy: String,
    pub listener: String,
    pub diag: String,
    pub push: String,
    pub pair_code: String,
    pub act_copy_pair: &'static str,
    pub act_rotate_pair: &'static str,
    pub act_pair_t3: &'static str,
    pub act_reconnect: &'static str,
    pub act_test_push: &'static str,
    pub act_open_panel: &'static str,
    pub act_language: &'static str,
    pub lang_auto: String,
    pub lang_en: String,
    pub lang_zh: String,
    pub act_quit: &'static str,
}

pub fn format_menu_labels(snap: &UiSnapshot, pair_code: &str) -> MenuDisplayLabels {
    let env_suffix = snap
        .listener
        .environment_label
        .as_deref()
        .map(|l| format!(" ({l})"))
        .unwrap_or_default();
    let seq_suffix = snap
        .listener
        .last_sequence
        .map(|s| format!(" seq={s}"))
        .unwrap_or_default();

    let mark = |pref: LanguagePreference, label: &str| -> String {
        if snap.language_preference == pref {
            format!("✓ {label}")
        } else {
            format!("   {label}")
        }
    };

    match snap.language {
        Language::Zh => {
            let phase_str = match snap.listener.phase {
                ListenerPhase::Unpaired => "未配对",
                ListenerPhase::Connecting => "连接中",
                ListenerPhase::Syncing => "同步快照中",
                ListenerPhase::Connected => "已连接",
                ListenerPhase::Reconnecting => "重连中",
                ListenerPhase::Error => "异常",
            };
            let diag = if let Some(err) = &snap.listener.last_error {
                let short: String = err.chars().take(68).collect();
                format!("诊断: {short}")
            } else if let Some(last_push) = &snap.last_push_summary {
                format!("最近推送: {last_push}")
            } else {
                format!(
                    "诊断: 重连 {} 次 · 活跃线程 {}",
                    snap.listener.reconnect_count, snap.counts.active_thread_count
                )
            };
            MenuDisplayLabels {
                tray_title: format_tray_title(snap),
                tasks: format!(
                    "运行中: {}  |  待审批/输入: {}  |  失败: {}",
                    snap.counts.running_count,
                    snap.counts.pending_attention_count,
                    snap.counts.failed_count
                ),
                proxy: format!(
                    "反代: http://{} → {}",
                    snap.proxy_listen_addr, snap.upstream_url
                ),
                listener: format!("WS 监听: {phase_str}{env_suffix}{seq_suffix}"),
                diag,
                push: format!("Web Push: {} 台已订阅设备", snap.subscription_count),
                pair_code: format!("PWA 配对码: {pair_code}"),
                act_copy_pair: "复制 PWA 配对码",
                act_rotate_pair: "刷新 PWA 配对码...",
                act_pair_t3: "刷新 T3 Code 配对 (完整权限·删旧建新)...",
                act_reconnect: "重连 T3 Code WS",
                act_test_push: "发送测试推送",
                act_open_panel: "在浏览器打开 PWA 面板",
                act_language: "语言 / Language",
                lang_auto: mark(LanguagePreference::Auto, "自动（跟随系统）"),
                lang_en: mark(LanguagePreference::En, "English"),
                lang_zh: mark(LanguagePreference::Zh, "简体中文"),
                act_quit: "退出 t3-pwa",
            }
        }
        Language::En => {
            let phase_str = match snap.listener.phase {
                ListenerPhase::Unpaired => "Unpaired",
                ListenerPhase::Connecting => "Connecting",
                ListenerPhase::Syncing => "Syncing",
                ListenerPhase::Connected => "Connected",
                ListenerPhase::Reconnecting => "Reconnecting",
                ListenerPhase::Error => "Error",
            };
            let diag = if let Some(err) = &snap.listener.last_error {
                let short: String = err.chars().take(68).collect();
                format!("Diagnostics: {short}")
            } else if let Some(last_push) = &snap.last_push_summary {
                format!("Last push: {last_push}")
            } else {
                format!(
                    "Diagnostics: {} reconnect(s) · {} active thread(s)",
                    snap.listener.reconnect_count, snap.counts.active_thread_count
                )
            };
            MenuDisplayLabels {
                tray_title: format_tray_title(snap),
                tasks: format!(
                    "Running: {}  |  Attention: {}  |  Failed: {}",
                    snap.counts.running_count,
                    snap.counts.pending_attention_count,
                    snap.counts.failed_count
                ),
                proxy: format!(
                    "Proxy: http://{} → {}",
                    snap.proxy_listen_addr, snap.upstream_url
                ),
                listener: format!("WS Monitor: {phase_str}{env_suffix}{seq_suffix}"),
                diag,
                push: format!("Web Push: {} subscribed device(s)", snap.subscription_count),
                pair_code: format!("PWA Pair Code: {pair_code}"),
                act_copy_pair: "Copy PWA Pair Code",
                act_rotate_pair: "Rotate PWA Pair Code...",
                act_pair_t3: "Re-pair with T3 Code (Full Scope)...",
                act_reconnect: "Reconnect T3 Code WS",
                act_test_push: "Send Test Push",
                act_open_panel: "Open PWA Panel in Browser",
                act_language: "Language / 语言",
                lang_auto: mark(LanguagePreference::Auto, "Auto (Follow System)"),
                lang_en: mark(LanguagePreference::En, "English"),
                lang_zh: mark(LanguagePreference::Zh, "简体中文"),
                act_quit: "Quit t3-pwa",
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
const TRAY_ICON_RGBA: &[u8] = include_bytes!("../assets/tray-icon-32x32.rgba");

#[cfg(any(target_os = "macos", test))]
fn escape_applescript_string(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

#[cfg(any(target_os = "windows", test))]
fn escape_powershell_single_quoted(s: &str) -> String {
    s.replace('\'', "''")
}

fn copy_to_clipboard(text: &str) {
    use std::io::Write;
    use std::process::{Command, Stdio};

    #[cfg(target_os = "macos")]
    {
        if let Ok(mut child) = Command::new("pbcopy").stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(mut child) = Command::new("clip").stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for (cmd, args) in [
            ("wl-copy", &[][..]),
            ("xclip", &["-selection", "clipboard"][..]),
            ("xsel", &["--clipboard", "--input"][..]),
        ] {
            if let Ok(mut child) = Command::new(cmd).args(args).stdin(Stdio::piped()).spawn() {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                if child.wait().is_ok_and(|s| s.success()) {
                    return;
                }
            }
        }
    }
}

fn open_url_in_browser(url: &str) {
    use std::process::Command;

    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).status();
    }

    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("cmd").args(["/C", "start", "", url]).status();
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(url).status();
    }
}

pub fn run_menubar(state: Arc<AppState>, rt_handle: tokio::runtime::Handle) -> anyhow::Result<()> {
    use tao::event::Event;
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    #[cfg(target_os = "macos")]
    use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
    use tray_icon::TrayIconBuilder;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

    #[derive(Debug)]
    enum UserEvent {
        RefreshUi,
        MenuAction(tray_icon::menu::MenuId),
    }

    #[cfg(target_os = "macos")]
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(not(target_os = "macos"))]
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();

    #[cfg(target_os = "macos")]
    event_loop.set_activation_policy(ActivationPolicy::Accessory);

    let proxy = event_loop.create_proxy();

    // Forward state change notifications onto the native UI main event loop
    let mut ui_rx = state.subscribe_ui_updates();
    let refresh_proxy = proxy.clone();
    rt_handle.spawn(async move {
        while ui_rx.changed().await.is_ok() {
            let _ = refresh_proxy.send_event(UserEvent::RefreshUi);
        }
    });

    // Forward menu clicks onto the native UI main event loop
    let menu_proxy = proxy.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let _ = menu_proxy.send_event(UserEvent::MenuAction(event.id));
    }));

    // Build menu items (initial labels are immediately replaced by `apply_snapshot`)
    let item_tasks = MenuItem::new("Tasks", false, None);
    let item_proxy = MenuItem::new("Proxy", false, None);
    let item_listener = MenuItem::new("WS Monitor", false, None);
    let item_diag = MenuItem::new("Diagnostics", false, None);
    let item_push = MenuItem::new("Web Push", false, None);
    let item_pair_code = MenuItem::new("PWA Pair Code", false, None);

    let act_copy_pair = MenuItem::new("Copy PWA Pair Code", true, None);
    let act_rotate_pair = MenuItem::new("Rotate PWA Pair Code...", true, None);
    let act_pair_t3 = MenuItem::new("Re-pair with T3 Code...", true, None);
    let act_reconnect = MenuItem::new("Reconnect T3 Code WS", true, None);
    let act_test_push = MenuItem::new("Send Test Push", true, None);
    let act_open_panel = MenuItem::new("Open PWA Panel in Browser", true, None);
    let act_lang_auto = MenuItem::new("Auto (Follow System)", true, None);
    let act_lang_en = MenuItem::new("English", true, None);
    let act_lang_zh = MenuItem::new("简体中文", true, None);
    let submenu_lang = Submenu::with_items(
        "Language / 语言",
        true,
        &[&act_lang_auto, &act_lang_en, &act_lang_zh],
    )?;
    let act_quit = MenuItem::new("Quit t3-pwa", true, None);

    let menu = Menu::new();
    let _ = menu.append(&item_tasks);
    let _ = menu.append(&item_proxy);
    let _ = menu.append(&item_listener);
    let _ = menu.append(&item_diag);
    let _ = menu.append(&item_push);
    let _ = menu.append(&PredefinedMenuItem::separator());
    if state.config.require_pwa_pairing_code {
        let _ = menu.append(&item_pair_code);
        let _ = menu.append(&act_copy_pair);
        let _ = menu.append(&act_rotate_pair);
        let _ = menu.append(&PredefinedMenuItem::separator());
    }
    let _ = menu.append(&act_pair_t3);
    let _ = menu.append(&act_reconnect);
    let _ = menu.append(&act_test_push);
    let _ = menu.append(&act_open_panel);
    let _ = menu.append(&submenu_lang);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&act_quit);

    let mut tray_builder = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("t3-pwa: T3 Code Reverse Proxy & Web Push Companion");

    #[cfg(target_os = "macos")]
    {
        tray_builder = tray_builder.with_title("T3");
    }
    #[cfg(not(target_os = "macos"))]
    {
        let icon = tray_icon::Icon::from_rgba(TRAY_ICON_RGBA.to_vec(), 32, 32)
            .map_err(|e| anyhow::anyhow!("failed to build system tray icon: {e}"))?;
        tray_builder = tray_builder.with_icon(icon);
    }

    let tray = tray_builder.build()?;

    let copy_id = act_copy_pair.id().clone();
    let rotate_id = act_rotate_pair.id().clone();
    let pair_t3_id = act_pair_t3.id().clone();
    let reconnect_id = act_reconnect.id().clone();
    let test_push_id = act_test_push.id().clone();
    let open_panel_id = act_open_panel.id().clone();
    let lang_auto_id = act_lang_auto.id().clone();
    let lang_en_id = act_lang_en.id().clone();
    let lang_zh_id = act_lang_zh.id().clone();
    let quit_id = act_quit.id().clone();

    let apply_snapshot = move |snap: &UiSnapshot, pair_code: &str| {
        let labels = format_menu_labels(snap, pair_code);
        #[cfg(target_os = "macos")]
        tray.set_title(Some(labels.tray_title));
        #[cfg(not(target_os = "macos"))]
        let _ = tray.set_tooltip(Some(format!(
            "t3-pwa ({}) — {}",
            labels.tray_title, labels.tasks
        )));
        item_tasks.set_text(labels.tasks);
        item_proxy.set_text(labels.proxy);
        item_listener.set_text(labels.listener);
        item_diag.set_text(labels.diag);
        item_push.set_text(labels.push);
        item_pair_code.set_text(labels.pair_code);
        act_copy_pair.set_text(labels.act_copy_pair);
        act_rotate_pair.set_text(labels.act_rotate_pair);
        act_pair_t3.set_text(labels.act_pair_t3);
        act_reconnect.set_text(labels.act_reconnect);
        act_test_push.set_text(labels.act_test_push);
        act_open_panel.set_text(labels.act_open_panel);
        submenu_lang.set_text(labels.act_language);
        act_lang_auto.set_text(labels.lang_auto);
        act_lang_en.set_text(labels.lang_en);
        act_lang_zh.set_text(labels.lang_zh);
        act_quit.set_text(labels.act_quit);
    };

    // Initial render
    apply_snapshot(&state.ui_snapshot(), &state.current_pairing_code());

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::UserEvent(user_ev) = event {
            match user_ev {
                UserEvent::RefreshUi => {
                    apply_snapshot(&state.ui_snapshot(), &state.current_pairing_code());
                }
                UserEvent::MenuAction(id) => {
                    if id == copy_id {
                        let code = state.current_pairing_code();
                        rt_handle.spawn_blocking(move || copy_to_clipboard(&code));
                    } else if id == rotate_id {
                        let st = Arc::clone(&state);
                        rt_handle.spawn(async move {
                            let (title, msg, confirm, cancel) = match st.effective_language() {
                                Language::Zh => (
                                    "确认刷新 PWA 配对码",
                                    "确定要生成新的 8 位 PWA 配对码吗？旧配对码将立即失效（已配对的手机推送订阅不受影响）。",
                                    "确认刷新",
                                    "取消",
                                ),
                                Language::En => (
                                    "Rotate PWA Pair Code",
                                    "Generate a new 8-character PWA pair code? The old code will be invalidated immediately (existing push subscriptions are unaffected).",
                                    "Rotate",
                                    "Cancel",
                                ),
                            };
                            if confirm_native_dialog(title, msg, confirm, cancel).await {
                                let _ = st.rotate_pairing_code();
                            }
                        });
                    } else if id == pair_t3_id {
                        let st = Arc::clone(&state);
                        rt_handle.spawn(async move {
                            let lang = st.effective_language();
                            let (title, msg, confirm, cancel) = match lang {
                                Language::Zh => (
                                    "确认刷新 T3 Code 配对",
                                    "确定要重新与本地 T3 Code 配对吗？\n\n确认后会创建新的 t3-pwa 连接，并自动在 T3 Code 中删除之前所有的旧 t3-pwa 配对记录。",
                                    "确认刷新配对",
                                    "取消",
                                ),
                                Language::En => (
                                    "Re-pair with T3 Code",
                                    "Re-pair with local T3 Code?\n\nThis creates a fresh t3-pwa connection and automatically revokes previous t3-pwa pairings.",
                                    "Re-pair",
                                    "Cancel",
                                ),
                            };
                            if !confirm_native_dialog(title, msg, confirm, cancel).await {
                                return;
                            }
                            match st.pair_via_local_t3_cli().await {
                                Ok(msg) => {
                                    tracing::info!("{msg}");
                                    st.set_listener_error_message(None);
                                }
                                Err(err) => {
                                    tracing::warn!("local T3 pairing failed: {err}");
                                    let prefix = match lang {
                                        Language::Zh => "配对失败",
                                        Language::En => "Pairing failed",
                                    };
                                    st.set_listener_error_message(Some(format!("{prefix}: {err}")));
                                }
                            }
                        });
                    } else if id == lang_auto_id || id == lang_en_id || id == lang_zh_id {
                        let next_pref = if id == lang_en_id {
                            LanguagePreference::En
                        } else if id == lang_zh_id {
                            LanguagePreference::Zh
                        } else {
                            LanguagePreference::Auto
                        };
                        if let Err(err) = state.set_language_preference(next_pref, None) {
                            tracing::warn!("failed to persist language preference: {err}");
                        }
                    } else if id == reconnect_id {
                        state.request_reconnect();
                    } else if id == test_push_id {
                        let st = Arc::clone(&state);
                        rt_handle.spawn(async move {
                            if let Err(err) = st.send_test_push().await {
                                tracing::warn!("test push failed: {err}");
                            }
                        });
                    } else if id == open_panel_id {
                        let url = state.config.local_panel_url();
                        rt_handle.spawn_blocking(move || open_url_in_browser(&url));
                    } else if id == quit_id {
                        *control_flow = ControlFlow::Exit;
                    }
                }
            }
        }
    });
}

#[cfg(target_os = "macos")]
async fn confirm_native_dialog(
    title: &str,
    message: &str,
    confirm_btn: &str,
    cancel_btn: &str,
) -> bool {
    let expected_btn = confirm_btn.to_string();
    let escaped_title = escape_applescript_string(title);
    let escaped_message = escape_applescript_string(message);
    let escaped_confirm_btn = escape_applescript_string(confirm_btn);
    let escaped_cancel_btn = escape_applescript_string(cancel_btn);
    let script = format!(
        r#"display dialog "{escaped_message}" with title "{escaped_title}" buttons {{"{escaped_cancel_btn}", "{escaped_confirm_btn}"}} default button "{escaped_cancel_btn}" cancel button "{escaped_cancel_btn}" with icon caution"#
    );

    tokio::task::spawn_blocking(move || {
        let output = std::process::Command::new("osascript")
            .args(["-e", &script])
            .output();
        match output {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                stdout.contains(&expected_btn)
            }
            _ => false,
        }
    })
    .await
    .unwrap_or(false)
}

#[cfg(target_os = "windows")]
async fn confirm_native_dialog(
    title: &str,
    message: &str,
    _confirm_btn: &str,
    _cancel_btn: &str,
) -> bool {
    let escaped_title = escape_powershell_single_quoted(title);
    let escaped_message = escape_powershell_single_quoted(message);
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
         $r = [System.Windows.Forms.MessageBox]::Show('{escaped_message}', '{escaped_title}', \
         [System.Windows.Forms.MessageBoxButtons]::YesNo, [System.Windows.Forms.MessageBoxIcon]::Warning); \
         if ($r -eq [System.Windows.Forms.DialogResult]::Yes) {{ exit 0 }} else {{ exit 1 }}"
    );

    tokio::task::spawn_blocking(move || {
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status()
            .is_ok_and(|s| s.success())
    })
    .await
    .unwrap_or(false)
}

#[cfg(all(unix, not(target_os = "macos")))]
async fn confirm_native_dialog(
    title: &str,
    message: &str,
    confirm_btn: &str,
    cancel_btn: &str,
) -> bool {
    let title = title.to_string();
    let message = message.to_string();
    let confirm_btn = confirm_btn.to_string();
    let cancel_btn = cancel_btn.to_string();

    tokio::task::spawn_blocking(move || {
        if let Ok(status) = std::process::Command::new("zenity")
            .args([
                "--question",
                "--title",
                &title,
                "--text",
                &message,
                "--ok-label",
                &confirm_btn,
                "--cancel-label",
                &cancel_btn,
            ])
            .status()
        {
            return status.success();
        }
        if let Ok(status) = std::process::Command::new("kdialog")
            .args(["--title", &title, "--warningyesno", &message])
            .status()
        {
            return status.success();
        }
        true
    })
    .await
    .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{ListenerDiagnostics, TaskCounts};

    fn base_snapshot() -> UiSnapshot {
        UiSnapshot {
            proxy_listen_addr: "0.0.0.0:3774".into(),
            upstream_url: "http://127.0.0.1:3773".into(),
            listener: ListenerDiagnostics::default(),
            counts: TaskCounts::default(),
            subscription_count: 1,
            last_push_summary: None,
            language_preference: LanguagePreference::Zh,
            language: Language::Zh,
        }
    }

    #[test]
    fn tray_title_reflects_connection_attention_and_running_counts() {
        let mut snap = base_snapshot();
        snap.listener.phase = ListenerPhase::Unpaired;
        snap.listener.connected = false;
        assert_eq!(format_tray_title(&snap), "T3 ?");

        snap.listener.phase = ListenerPhase::Reconnecting;
        assert_eq!(format_tray_title(&snap), "T3 ○");

        snap.listener.phase = ListenerPhase::Connected;
        snap.listener.connected = true;
        assert_eq!(format_tray_title(&snap), "T3");

        snap.counts.running_count = 3;
        assert_eq!(format_tray_title(&snap), "T3 ●3");

        snap.counts.pending_attention_count = 1;
        assert_eq!(format_tray_title(&snap), "T3 !1·3");
    }

    #[test]
    fn menu_labels_prioritize_error_over_last_push_over_reconnect_stats() {
        let mut snap = base_snapshot();
        snap.listener.phase = ListenerPhase::Connected;
        snap.listener.connected = true;
        snap.listener.environment_label = Some("Mac Studio".into());
        snap.listener.last_sequence = Some(42);
        snap.counts.active_thread_count = 4;

        let labels = format_menu_labels(&snap, "ABCD-1234");
        assert_eq!(labels.listener, "WS 监听: 已连接 (Mac Studio) seq=42");
        assert_eq!(labels.diag, "诊断: 重连 0 次 · 活跃线程 4");

        snap.last_push_summary = Some("任务已完成 — sent 1, failed 0, pruned 0".into());
        let labels = format_menu_labels(&snap, "ABCD-1234");
        assert!(labels.diag.starts_with("最近推送:"));

        snap.listener.last_error = Some("connection refused".into());
        let labels = format_menu_labels(&snap, "ABCD-1234");
        assert_eq!(labels.diag, "诊断: connection refused");
    }

    #[test]
    fn applescript_escaping_neutralizes_quotes_backslashes_and_linebreaks() {
        assert_eq!(
            escape_applescript_string("a\"b\\c\r\nd"),
            r#"a\"b\\c\r\nd"#
        );
        assert_eq!(escape_powershell_single_quoted("it's ok"), "it''s ok");
    }

    #[test]
    fn menu_labels_render_bilingual_english_and_chinese_with_active_checkmark() {
        let mut snap = base_snapshot();
        snap.language_preference = LanguagePreference::En;
        snap.language = Language::En;
        snap.listener.phase = ListenerPhase::Connected;
        snap.listener.connected = true;

        let en = format_menu_labels(&snap, "ABCD-1234");
        assert!(en.tasks.starts_with("Running:"));
        assert!(en.listener.starts_with("WS Monitor: Connected"));
        assert!(en.lang_en.starts_with("✓ "));
        assert!(!en.lang_zh.starts_with("✓ "));
        assert_eq!(en.act_quit, "Quit t3-pwa");

        snap.language_preference = LanguagePreference::Auto;
        snap.language = Language::Zh;
        let zh = format_menu_labels(&snap, "ABCD-1234");
        assert!(zh.tasks.starts_with("运行中:"));
        assert!(zh.lang_auto.starts_with("✓ "));
        assert_eq!(zh.act_quit, "退出 t3-pwa");
    }
}
