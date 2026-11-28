use crate::domain::{NotificationKind, T3Token, ThreadTracker};
use crate::state::AppState;
use crate::t3::T3Client;
use crate::t3::rpc::{RpcControl, RpcFrame, RpcRequest, ShellStreamItem, parse_rpc_frames};
use crate::webpush::DeclarativePushPayload;
use anyhow::Result;
use chrono::{Duration, Utc};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, info, warn};

const TOKEN_RENEWAL_MARGIN_HOURS: i64 = 24;
const TOKEN_RENEWAL_CHECK_INTERVAL_SECS: u64 = 3600;
const WS_PING_INTERVAL_SECS: u64 = 25;
const MAX_MISSED_PONGS: u8 = 2;
const UNPAIRED_POLL_SECS: u64 = 10;
const MAX_RECONNECT_BACKOFF_SECS: u64 = 30;

enum StreamExit {
    ReconnectRequested,
    Closed,
}

fn subscribe_shell_payload(after_sequence: Option<u64>) -> serde_json::Value {
    match after_sequence {
        Some(seq) => serde_json::json!({
            "afterSequence": seq,
            "requestCompletionMarker": true,
            "omitIdleSubagents": true
        }),
        None => serde_json::json!({
            "requestCompletionMarker": true,
            "omitIdleSubagents": true
        }),
    }
}

async fn reload_token_off_worker(state: &Arc<AppState>) -> Option<T3Token> {
    let st = Arc::clone(state);
    tokio::task::spawn_blocking(move || st.reload_t3_token_from_storage())
        .await
        .unwrap_or_else(|_| state.effective_t3_token())
}

async fn maybe_renew_token(state: &AppState, t3: &T3Client, token: &T3Token) -> Option<T3Token> {
    if !token.needs_renewal(Utc::now(), Duration::hours(TOKEN_RENEWAL_MARGIN_HOURS)) {
        return None;
    }
    match t3.renew_access_token(&token.access_token).await {
        Ok(renewed) => {
            info!("renewed T3 Code access token");
            if let Err(err) =
                state.set_t3_access_token(renewed.access_token.clone(), renewed.expires_at)
            {
                warn!(error = %err, "failed to persist renewed T3 Code access token");
            }
            Some(renewed)
        }
        Err(err) => {
            warn!(error = %err, "proactive T3 Code access token renewal failed");
            None
        }
    }
}

pub async fn run_listener_loop(state: Arc<AppState>) {
    let http = state.api_http_client();
    let t3 = T3Client::new(&state.config.upstream_url, http.clone());

    let mut tracker = ThreadTracker::new();
    let mut backoff_secs = 1u64;
    let mut should_reload_token = false;

    loop {
        // 1. Probe environment metadata
        if let Ok(desc) = t3.fetch_environment_descriptor().await {
            state.set_environment_metadata(desc.environment_id, desc.label, desc.server_version);
        }

        // 2. Load effective T3 access token (reloading from Keychain/disk when unpaired or recovering)
        let token_entry = if should_reload_token {
            should_reload_token = false;
            reload_token_off_worker(&state).await
        } else {
            match state.effective_t3_token() {
                Some(tok) => Some(tok),
                None => reload_token_off_worker(&state).await,
            }
        };

        let Some(mut token_entry) = token_entry else {
            state.mark_listener_unpaired(
                "尚未与本地 T3 Code 配对（点击菜单「刷新 T3 Code 配对」或运行 `t3-pwa pair`）",
            );
            tokio::select! {
                _ = state.reconnect_notified() => {},
                _ = tokio::time::sleep(std::time::Duration::from_secs(UNPAIRED_POLL_SECS)) => {},
            }
            should_reload_token = true;
            continue;
        };

        // 3. Renew token proactively if expiring within 24 hours
        if let Some(renewed) = maybe_renew_token(&state, &t3, &token_entry).await {
            token_entry = renewed;
        }

        state.mark_listener_connecting();

        match connect_and_stream(&state, &t3, &http, &mut token_entry, &mut tracker).await {
            Ok(StreamExit::ReconnectRequested) => {
                info!("reconnecting T3 Code WS stream immediately as requested");
                backoff_secs = 1;
                should_reload_token = true;
                continue;
            }
            Ok(StreamExit::Closed) => {
                info!("T3 Code WS stream closed cleanly; reconnecting");
                backoff_secs = 1;
            }
            Err(err) => {
                warn!(error = %err, "T3 Code WS listener error");
                state.record_listener_error(err.to_string());
                should_reload_token = true;
                backoff_secs = (backoff_secs * 2).min(MAX_RECONNECT_BACKOFF_SECS);
            }
        }

        tokio::select! {
            _ = state.reconnect_notified() => {
                backoff_secs = 1;
                should_reload_token = true;
            },
            _ = tokio::time::sleep(std::time::Duration::from_secs(backoff_secs)) => {},
        }
    }
}

async fn connect_and_stream(
    state: &Arc<AppState>,
    t3: &T3Client,
    http: &reqwest::Client,
    token_entry: &mut T3Token,
    tracker: &mut ThreadTracker,
) -> Result<StreamExit> {
    let ws_stream = t3.connect_orchestration_ws(&token_entry.access_token).await?;
    info!("connected to T3 Code /ws?orchestrationProtocol=2");

    state.mark_listener_syncing();

    let (mut ws_tx, mut ws_rx) = ws_stream.split();
    let mut req_counter: u64 = 1;
    let mut active_req_id = req_counter.to_string();

    // Start orchestration.subscribeShell stream with explicit completion marker so we know
    // exactly when initial snapshot hydration ends and live notifications may fire.
    if tracker.last_sequence().is_none() {
        tracker.begin_full_resync();
    }
    let initial_payload = subscribe_shell_payload(tracker.last_sequence());
    send_subscribe_shell(&mut ws_tx, &active_req_id, initial_payload).await?;

    let mut ping_interval =
        tokio::time::interval(std::time::Duration::from_secs(WS_PING_INTERVAL_SECS));
    ping_interval.tick().await;
    let mut missed_pongs: u8 = 0;

    let mut renewal_interval =
        tokio::time::interval(std::time::Duration::from_secs(TOKEN_RENEWAL_CHECK_INTERVAL_SECS));
    renewal_interval.tick().await;

    let mut last_pushed_overview: Option<(usize, usize, usize)> = None;
    let mut overview_deadline: Option<tokio::time::Instant> = None;

    loop {
        tokio::select! {
            _ = state.reconnect_notified() => {
                let _ = ws_tx.send(Message::Close(None)).await;
                return Ok(StreamExit::ReconnectRequested);
            }
            _ = renewal_interval.tick() => {
                if let Some(renewed) = maybe_renew_token(state, t3, token_entry).await {
                    *token_entry = renewed;
                }
            }
            _ = ping_interval.tick() => {
                if missed_pongs >= MAX_MISSED_PONGS {
                    anyhow::bail!("T3 Code WS keepalive timeout (missed {missed_pongs} pongs)");
                }
                let ping = RpcControl::Ping.to_json_string()?;
                ws_tx.send(Message::Text(ping.into())).await?;
                missed_pongs = missed_pongs.saturating_add(1);
            }
            _ = async {
                match overview_deadline {
                    Some(deadline) => tokio::time::sleep_until(deadline).await,
                    None => std::future::pending::<()>().await,
                }
            } => {
                overview_deadline = None;
                if state.config.notify_status_overview && tracker.is_synchronized() {
                    let counts = tracker.counts();
                    let tuple = (
                        counts.running_count,
                        counts.pending_attention_count,
                        counts.failed_count,
                    );
                    if last_pushed_overview != Some(tuple) {
                        last_pushed_overview = Some(tuple);
                        let titles = tracker.running_thread_titles(3);
                        let lang = state.effective_language();
                        let summary_title = match lang {
                            crate::domain::Language::Zh => "T3 Code 状态总览",
                            crate::domain::Language::En => "T3 Code Status Overview",
                        };
                        if let Err(err) = state
                            .dispatch_push(
                                http,
                                crate::domain::PushKind::Overview,
                                summary_title,
                                "low",
                                |origin| {
                                    DeclarativePushPayload::status_overview(
                                        origin, &counts, &titles, lang,
                                    )
                                },
                            )
                            .await
                        {
                            warn!(error = %err, "failed to dispatch silent status overview push");
                        }
                    }
                }
            }
            msg_opt = ws_rx.next() => {
                let Some(msg_res) = msg_opt else {
                    return Ok(StreamExit::Closed);
                };
                missed_pongs = 0;
                match msg_res? {
                    Message::Text(text) => {
                        let frames = match parse_rpc_frames(&text) {
                            Ok(f) => f,
                            Err(e) => {
                                debug!(error = %e, "ignoring non-JSON WS text frame");
                                continue;
                            }
                        };
                        for frame in frames {
                            match frame {
                                RpcFrame::Ping => {
                                    let pong = RpcControl::Pong.to_json_string()?;
                                    ws_tx.send(Message::Text(pong.into())).await?;
                                }
                                RpcFrame::Pong => {}
                                RpcFrame::Chunk { request_id, values } => {
                                    if request_id.as_deref().is_some_and(|id| id != active_req_id) {
                                        debug!(
                                            stale_request_id = ?request_id,
                                            active_request_id = %active_req_id,
                                            "ignoring trailing chunk from superseded subscribeShell request"
                                        );
                                        continue;
                                    }
                                    let rid = request_id.unwrap_or_else(|| active_req_id.clone());
                                    let mut need_resync = false;
                                    let was_synced = tracker.is_synchronized();
                                    for raw_item in &values {
                                        let item = ShellStreamItem::parse(raw_item);
                                        if handle_shell_stream_item(state, http, tracker, item).await {
                                            need_resync = true;
                                        }
                                    }

                                    if tracker.is_synchronized() {
                                        let c = tracker.counts();
                                        let tuple = (
                                            c.running_count,
                                            c.pending_attention_count,
                                            c.failed_count,
                                        );
                                        if !was_synced && last_pushed_overview.is_none() {
                                            // Seed baseline from initial snapshot without firing an immediate startup overview push
                                            last_pushed_overview = Some(tuple);
                                        } else if state.config.notify_status_overview
                                            && last_pushed_overview != Some(tuple)
                                        {
                                            let delay = std::time::Duration::from_secs(
                                                state.config.status_overview_debounce_secs,
                                            );
                                            overview_deadline = Some(tokio::time::Instant::now() + delay);
                                        }
                                    }

                                    let ack = RpcControl::Ack { request_id: &rid }.to_json_string()?;
                                    ws_tx.send(Message::Text(ack.into())).await?;

                                    if need_resync {
                                        overview_deadline = None;
                                        tracker.begin_full_resync();
                                        req_counter += 1;
                                        active_req_id = req_counter.to_string();
                                        send_subscribe_shell(
                                            &mut ws_tx,
                                            &active_req_id,
                                            subscribe_shell_payload(None),
                                        )
                                        .await?;
                                    }
                                }
                                RpcFrame::Exit { request_id, exit } => {
                                    if request_id.as_deref().is_some_and(|id| id != active_req_id) {
                                        debug!(
                                            stale_request_id = ?request_id,
                                            active_request_id = %active_req_id,
                                            "ignoring Exit frame from superseded subscribeShell request"
                                        );
                                        continue;
                                    }
                                    anyhow::bail!("orchestration.subscribeShell exited: {exit}");
                                }
                                RpcFrame::ProtocolError { raw } => {
                                    anyhow::bail!("RPC protocol error from T3 Code: {raw}");
                                }
                                RpcFrame::Unknown { tag } => {
                                    debug!(%tag, "unhandled RPC frame tag");
                                }
                            }
                        }
                    }
                    Message::Ping(payload) => {
                        ws_tx.send(Message::Pong(payload)).await?;
                    }
                    Message::Close(_) => return Ok(StreamExit::Closed),
                    _ => {}
                }
            }
        }
    }
}

async fn send_subscribe_shell<S>(
    ws_tx: &mut S,
    request_id: &str,
    payload: serde_json::Value,
) -> Result<()>
where
    S: SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    let req = RpcRequest::new(request_id, "orchestration.subscribeShell", payload)
        .to_json_string()?;
    ws_tx.send(Message::Text(req.into())).await?;
    Ok(())
}

/// Process one typed `ShellStreamItem`. Returns `true` if `snapshot-required` requested a full resync.
async fn handle_shell_stream_item(
    state: &Arc<AppState>,
    http: &reqwest::Client,
    tracker: &mut ThreadTracker,
    item: ShellStreamItem,
) -> bool {
    let mut events_to_push = Vec::new();
    let mut resync_needed = false;

    match item {
        ShellStreamItem::Snapshot {
            sequence,
            threads,
            is_enrichment_only,
        } => {
            let count = threads.len();
            tracker.apply_snapshot(sequence, &threads, is_enrichment_only);
            info!(
                threads = count,
                enrichment_only = is_enrichment_only,
                sequence = ?sequence,
                "applied T3 Code shell snapshot item"
            );
        }
        ShellStreamItem::Synchronized => {
            tracker.mark_synchronized();
            info!("T3 Code shell stream synchronized");
        }
        ShellStreamItem::SnapshotRequired => {
            info!("T3 Code requested full shell snapshot resync");
            resync_needed = true;
        }
        ShellStreamItem::ThreadUpdated {
            sequence,
            location,
            thread,
        } => {
            events_to_push = tracker.apply_thread_update(sequence, &location, &thread);
        }
        ShellStreamItem::ThreadRemoved {
            sequence,
            thread_id,
        } => {
            tracker.remove_thread(sequence, &thread_id);
        }
        ShellStreamItem::ProjectEvent { sequence } => {
            tracker.advance_sequence(sequence);
        }
        ShellStreamItem::Other => {}
    }

    state.update_tracker_state(
        tracker.counts(),
        tracker.last_sequence(),
        tracker.is_synchronized(),
    );

    let env_id = state.environment_id();
    for ev in events_to_push {
        let enabled = match ev.kind {
            NotificationKind::Completion => state.config.notify_on_completion,
            NotificationKind::Failed | NotificationKind::UsageLimit => {
                state.config.notify_on_failure
            }
            NotificationKind::ApprovalNeeded
            | NotificationKind::InputNeeded
            | NotificationKind::GuestRequest => state.config.notify_on_attention,
        };
        if !enabled {
            continue;
        }
        let is_new = state
            .mark_dedupe_key(ev.dedupe_key.clone())
            .unwrap_or(true);
        if !is_new {
            debug!(dedupe_key = %ev.dedupe_key, "suppressed duplicate notification");
            continue;
        }
        let lang = state.effective_language();
        if let Err(err) = state
            .dispatch_push(
                http,
                crate::domain::PushKind::Event,
                ev.title(lang),
                ev.kind.urgency(),
                |origin| DeclarativePushPayload::from_event(&ev, origin, env_id.as_deref(), lang),
            )
            .await
        {
            warn!(error = %err, "failed to dispatch Web Push notification");
        }
    }

    resync_needed
}
