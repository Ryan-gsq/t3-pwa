use crate::domain::{ListenerPhase, UiSnapshot};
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

/// Pure formatted strings for the menu bar status section (unit-testable without GUI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuDisplayLabels {
    pub tray_title: String,
    pub tasks: String,
    pub proxy: String,
    pub listener: String,
    pub diag: String,
    pub push: String,
    pub pair_code: String,
}

pub fn format_menu_labels(snap: &UiSnapshot, pair_code: &str) -> MenuDisplayLabels {
    let phase_str = match snap.listener.phase {
        ListenerPhase::Unpaired => "未配对",
        ListenerPhase::Connecting => "连接中",
        ListenerPhase::Syncing => "同步快照中",
        ListenerPhase::Connected => "已连接",
        ListenerPhase::Reconnecting => "重连中",
        ListenerPhase::Error => "异常",
    };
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
    }
}

#[cfg(any(target_os = "macos", test))]
fn escape_applescript_string(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

#[cfg(target_os = "macos")]
pub fn run_menubar(state: Arc<AppState>, rt_handle: tokio::runtime::Handle) -> anyhow::Result<()> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    use tao::event::Event;
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
    use tray_icon::TrayIconBuilder;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};

    #[derive(Debug)]
    enum UserEvent {
        RefreshUi,
        MenuAction(tray_icon::menu::MenuId),
    }

    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    event_loop.set_activation_policy(ActivationPolicy::Accessory);
    let proxy = event_loop.create_proxy();

    // Forward state change notifications onto the macOS main event loop
    let mut ui_rx = state.subscribe_ui_updates();
    let refresh_proxy = proxy.clone();
    rt_handle.spawn(async move {
        while ui_rx.changed().await.is_ok() {
            let _ = refresh_proxy.send_event(UserEvent::RefreshUi);
        }
    });

    // Forward menu clicks onto the macOS main event loop
    let menu_proxy = proxy.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let _ = menu_proxy.send_event(UserEvent::MenuAction(event.id));
    }));

    // Build menu items
    let item_tasks = MenuItem::new("任务状态：初始化中...", false, None);
    let item_proxy = MenuItem::new("反代状态：初始化中...", false, None);
    let item_listener = MenuItem::new("WS 监听：初始化中...", false, None);
    let item_diag = MenuItem::new("诊断信息：—", false, None);
    let item_push = MenuItem::new("Web Push：0 台设备", false, None);
    let item_pair_code = MenuItem::new("PWA 配对码：—", false, None);

    let act_copy_pair = MenuItem::new("复制 PWA 配对码", true, None);
    let act_rotate_pair = MenuItem::new("刷新 PWA 配对码...", true, None);
    let act_pair_t3 = MenuItem::new("刷新 T3 Code 配对 (完整权限·删旧建新)...", true, None);
    let act_reconnect = MenuItem::new("重连 T3 Code WS", true, None);
    let act_test_push = MenuItem::new("发送测试推送", true, None);
    let act_open_panel = MenuItem::new("在浏览器打开 PWA 面板", true, None);
    let act_quit = MenuItem::new("退出 t3-pwa", true, None);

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
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&act_quit);

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_title("T3")
        .with_tooltip("t3-pwa: T3 Code 反向代理与 Web Push 助手")
        .build()?;

    let apply_snapshot = move |snap: &UiSnapshot, pair_code: &str| {
        let labels = format_menu_labels(snap, pair_code);
        tray.set_title(Some(labels.tray_title));
        item_tasks.set_text(labels.tasks);
        item_proxy.set_text(labels.proxy);
        item_listener.set_text(labels.listener);
        item_diag.set_text(labels.diag);
        item_push.set_text(labels.push);
        item_pair_code.set_text(labels.pair_code);
    };

    // Initial render
    apply_snapshot(&state.ui_snapshot(), &state.current_pairing_code());

    let copy_id = act_copy_pair.id().clone();
    let rotate_id = act_rotate_pair.id().clone();
    let pair_t3_id = act_pair_t3.id().clone();
    let reconnect_id = act_reconnect.id().clone();
    let test_push_id = act_test_push.id().clone();
    let open_panel_id = act_open_panel.id().clone();
    let quit_id = act_quit.id().clone();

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
                        rt_handle.spawn_blocking(move || {
                            if let Ok(mut child) =
                                Command::new("pbcopy").stdin(Stdio::piped()).spawn()
                            {
                                if let Some(mut stdin) = child.stdin.take() {
                                    let _ = stdin.write_all(code.as_bytes());
                                }
                                let _ = child.wait();
                            }
                        });
                    } else if id == rotate_id {
                        let st = Arc::clone(&state);
                        rt_handle.spawn(async move {
                            let confirmed = confirm_macos_dialog(
                                "确认刷新 PWA 配对码",
                                "确定要生成新的 8 位 PWA 配对码吗？旧配对码将立即失效（已配对的手机推送订阅不受影响）。",
                                "确认刷新",
                            )
                            .await;
                            if confirmed {
                                let _ = st.rotate_pairing_code();
                            }
                        });
                    } else if id == pair_t3_id {
                        let st = Arc::clone(&state);
                        rt_handle.spawn(async move {
                            let confirmed = confirm_macos_dialog(
                                "确认刷新 T3 Code 配对",
                                "确定要重新与本地 T3 Code 配对吗？\n\n确认后会创建新的 t3-pwa 连接，并自动在 T3 Code 中删除之前所有的旧 t3-pwa 配对记录。",
                                "确认刷新配对",
                            )
                            .await;
                            if !confirmed {
                                return;
                            }
                            match st.pair_via_local_t3_cli().await {
                                Ok(msg) => {
                                    tracing::info!("{msg}");
                                    st.set_listener_error_message(None);
                                }
                                Err(err) => {
                                    tracing::warn!("local T3 pairing failed: {err}");
                                    st.set_listener_error_message(Some(format!("配对失败: {err}")));
                                }
                            }
                        });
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
                        rt_handle.spawn_blocking(move || {
                            let _ = Command::new("open").arg(url).status();
                        });
                    } else if id == quit_id {
                        *control_flow = ControlFlow::Exit;
                    }
                }
            }
        }
    });
}

#[cfg(target_os = "macos")]
async fn confirm_macos_dialog(title: &str, message: &str, confirm_btn: &str) -> bool {
    let expected_btn = confirm_btn.to_string();
    let escaped_title = escape_applescript_string(title);
    let escaped_message = escape_applescript_string(message);
    let escaped_confirm_btn = escape_applescript_string(confirm_btn);
    let script = format!(
        r#"display dialog "{escaped_message}" with title "{escaped_title}" buttons {{"取消", "{escaped_confirm_btn}"}} default button "取消" cancel button "取消" with icon caution"#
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

#[cfg(not(target_os = "macos"))]
pub fn run_menubar(
    _state: Arc<AppState>,
    _rt_handle: tokio::runtime::Handle,
) -> anyhow::Result<()> {
    anyhow::bail!("menu bar UI is only supported on macOS; use --headless on other platforms")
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
    }
}
