use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::fmt;

const MAX_NOTIFICATION_TITLE_CHARS: usize = 120;
const MAX_NOTIFICATION_DETAIL_CHARS: usize = 240;

/// User-configured language preference (`auto`, `en`, or `zh`).
/// Deserializes forgivingly so unknown strings fall back to `Auto`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguagePreference {
    #[default]
    Auto,
    En,
    Zh,
}

impl LanguagePreference {
    pub fn parse_or_default(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "en" | "en-us" | "en-gb" | "english" => Self::En,
            "zh" | "zh-cn" | "zh-tw" | "zh-hk" | "zh-hans" | "zh-hant" | "chinese" => Self::Zh,
            _ => Self::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::En => "en",
            Self::Zh => "zh",
        }
    }

    pub fn resolve(self, system_locale: Option<&str>) -> Language {
        match self {
            Self::Auto => system_locale
                .map(Language::from_locale_str)
                .unwrap_or(Language::En),
            Self::En => Language::En,
            Self::Zh => Language::Zh,
        }
    }
}

impl<'de> Deserialize<'de> for LanguagePreference {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::parse_or_default(&raw))
    }
}

/// Resolved UI & notification language (`en` or `zh`, defaulting to `en`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Zh,
}

impl Language {
    /// Resolve a locale identifier (e.g. `zh_CN.UTF-8`, `zh-Hans-CN`, `en_US`) to `Zh` or `En`.
    /// Any non-Chinese or unrecognized locale defaults to `En`.
    pub fn from_locale_str(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.starts_with("zh") {
            Self::Zh
        } else {
            Self::En
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Zh => "zh",
        }
    }

    pub fn bcp47(self) -> &'static str {
        match self {
            Self::En => "en-US",
            Self::Zh => "zh-CN",
        }
    }
}

/// Web Push subscription transport mode.
/// Deserializes forgivingly so legacy/unknown strings never break `state.json` loading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SubscriptionMode {
    #[default]
    Declarative,
    ServiceWorker,
}

impl SubscriptionMode {
    pub fn parse_or_default(raw: &str) -> Self {
        match raw.trim() {
            "service-worker" => Self::ServiceWorker,
            _ => Self::Declarative,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Declarative => "declarative",
            Self::ServiceWorker => "service-worker",
        }
    }
}

impl<'de> Deserialize<'de> for SubscriptionMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::parse_or_default(&raw))
    }
}

/// Delivery channel for a push subscription so an iOS Declarative PWA can isolate
/// root-scope event deep-links (`Events`) from sub-scope overview merging (`Overview`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SubscriptionChannel {
    #[default]
    All,
    Events,
    Overview,
}

impl SubscriptionChannel {
    pub fn parse_or_default(raw: &str) -> Self {
        match raw.trim() {
            "events" => Self::Events,
            "overview" => Self::Overview,
            _ => Self::All,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Events => "events",
            Self::Overview => "overview",
        }
    }
}

impl<'de> Deserialize<'de> for SubscriptionChannel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::parse_or_default(&raw))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushKind {
    Event,
    Overview,
}

/// Persisted push subscription with private subscriber keys (never returned over HTTP APIs).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredSubscription {
    pub id: String,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
    #[serde(default)]
    pub mode: SubscriptionMode,
    #[serde(default)]
    pub channel: SubscriptionChannel,
    pub device_label: String,
    /// Browser origin (e.g. `https://a.example.com`) detected automatically when subscribing.
    #[serde(default)]
    pub origin: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

impl StoredSubscription {
    pub fn accepts(&self, kind: PushKind) -> bool {
        matches!(
            (self.channel, kind),
            (SubscriptionChannel::All, _)
                | (SubscriptionChannel::Events, PushKind::Event)
                | (SubscriptionChannel::Overview, PushKind::Overview)
        )
    }
}

/// Safe public summary returned over authenticated API (never exposes endpoint path or keys).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicSubscriptionSummary {
    pub id: String,
    pub mode: SubscriptionMode,
    pub channel: SubscriptionChannel,
    pub device_label: String,
    pub endpoint_host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

impl From<&StoredSubscription> for PublicSubscriptionSummary {
    fn from(s: &StoredSubscription) -> Self {
        let endpoint_host = url::Url::parse(&s.endpoint)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "unknown".to_string());
        Self {
            id: s.id.clone(),
            mode: s.mode,
            channel: s.channel,
            device_label: s.device_label.clone(),
            endpoint_host,
            origin: s.origin.clone(),
            created_at: s.created_at,
            last_success_at: s.last_success_at,
            last_error: s.last_error.clone(),
        }
    }
}

/// Upstream T3 Code bearer access token and optional expiration timestamp.
/// `Debug` intentionally redacts `access_token` so secrets cannot leak into logs.
#[derive(Clone, PartialEq, Eq)]
pub struct T3Token {
    pub access_token: String,
    pub expires_at: Option<DateTime<Utc>>,
}

impl T3Token {
    pub fn new(access_token: impl Into<String>, expires_at: Option<DateTime<Utc>>) -> Self {
        Self {
            access_token: access_token.into(),
            expires_at,
        }
    }

    pub fn needs_renewal(&self, now: DateTime<Utc>, margin: Duration) -> bool {
        self.expires_at.is_some_and(|exp| exp - now < margin)
    }
}

impl fmt::Debug for T3Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("T3Token")
            .field("access_token", &"[REDACTED]")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// Result of completing a T3 Code pairing exchange and cleaning up previous `t3-pwa` sessions.
#[derive(Debug, Clone)]
pub struct PairingOutcome {
    pub expires_at: DateTime<Utc>,
    pub revoked_previous: usize,
}

/// Typed PWA manual pairing verification errors.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PairingError {
    #[error("尝试过于频繁，请 {retry_after_secs} 秒后重试")]
    LockedOut { retry_after_secs: i64 },
    #[error("配对码错误次数过多，已锁定 {lockout_secs} 秒")]
    TooManyAttempts { lockout_secs: i64 },
    #[error("配对码不正确")]
    InvalidCode,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ListenerPhase {
    Unpaired,
    Connecting,
    Syncing,
    Connected,
    Reconnecting,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListenerDiagnostics {
    pub phase: ListenerPhase,
    pub connected: bool,
    pub environment_id: Option<String>,
    pub environment_label: Option<String>,
    pub server_version: Option<String>,
    pub last_sequence: Option<u64>,
    pub reconnect_count: u64,
    pub last_event_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

impl Default for ListenerDiagnostics {
    fn default() -> Self {
        Self {
            phase: ListenerPhase::Unpaired,
            connected: false,
            environment_id: None,
            environment_label: None,
            server_version: None,
            last_sequence: None,
            reconnect_count: 0,
            last_event_at: None,
            last_error: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TaskCounts {
    pub running_count: usize,
    pub pending_attention_count: usize,
    pub failed_count: usize,
    pub active_thread_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    Completion,
    ApprovalNeeded,
    InputNeeded,
    GuestRequest,
    Failed,
    UsageLimit,
}

impl NotificationKind {
    /// Web Push `Urgency` header value per RFC 8030 Section 5.3.
    pub fn urgency(self) -> &'static str {
        match self {
            Self::ApprovalNeeded | Self::InputNeeded | Self::Failed | Self::UsageLimit => "high",
            Self::Completion | Self::GuestRequest => "normal",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationEvent {
    pub dedupe_key: String,
    pub kind: NotificationKind,
    pub thread_id: String,
    pub thread_title: String,
    pub detail: Option<String>,
    pub running_count: usize,
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    let mut chars = trimmed.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

impl NotificationEvent {
    pub fn title(&self, lang: Language) -> &'static str {
        match (self.kind, lang) {
            (NotificationKind::Completion, Language::Zh) => "任务已完成",
            (NotificationKind::ApprovalNeeded, Language::Zh) => "需要审批",
            (NotificationKind::InputNeeded, Language::Zh) => "需要输入",
            (NotificationKind::GuestRequest, Language::Zh) => "访客请求",
            (NotificationKind::Failed, Language::Zh) => "任务失败",
            (NotificationKind::UsageLimit, Language::Zh) => "达到用量限制",
            (NotificationKind::Completion, Language::En) => "Task Completed",
            (NotificationKind::ApprovalNeeded, Language::En) => "Approval Required",
            (NotificationKind::InputNeeded, Language::En) => "Input Needed",
            (NotificationKind::GuestRequest, Language::En) => "Guest Request",
            (NotificationKind::Failed, Language::En) => "Task Failed",
            (NotificationKind::UsageLimit, Language::En) => "Usage Limit Reached",
        }
    }

    /// Format notification body with bounded UTF-8 length so serialized Web Push payloads
    /// never exceed the RFC 8291 single-record encryption limit (3993 bytes).
    pub fn body(&self) -> String {
        let title = truncate_chars(&self.thread_title, MAX_NOTIFICATION_TITLE_CHARS);
        match &self.detail {
            Some(d) if !d.trim().is_empty() => {
                let detail = truncate_chars(d, MAX_NOTIFICATION_DETAIL_CHARS);
                format!("{title} — {detail}")
            }
            _ => title,
        }
    }
}

/// Subset of T3 Code's `OrchestrationV2ThreadShell` fields needed for monitoring.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadShell {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub latest_run_id: Option<String>,
    #[serde(default)]
    pub latest_run_completed_at: Option<String>,
    #[serde(default)]
    pub latest_run_stop_requested: Option<bool>,
    #[serde(default)]
    pub latest_run_background_wake: Option<bool>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub last_error_class: Option<String>,
    #[serde(default)]
    pub usage_limit_reset_at: Option<String>,
    #[serde(default)]
    pub pending_runtime_request: Option<PendingRuntimeRequest>,
    #[serde(default)]
    pub pending_guest_message_count: Option<u64>,
    #[serde(default)]
    pub delegated_from: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingRuntimeRequest {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub blocking: Option<bool>,
}

#[derive(Debug, Clone)]
struct TrackedThread {
    title: String,
    status: String,
    latest_run_id: Option<String>,
    latest_run_completed_at: Option<String>,
    pending_request_id: Option<String>,
    pending_request_kind: Option<String>,
    pending_blocking: bool,
    pending_guest_count: u64,
    is_delegated: bool,
}

impl TrackedThread {
    fn from_shell(shell: &ThreadShell) -> Self {
        let (req_id, req_kind, blocking) = match &shell.pending_runtime_request {
            Some(r) => (
                Some(r.id.clone()),
                Some(r.kind.clone()),
                r.blocking.unwrap_or(true),
            ),
            None => (None, None, false),
        };
        Self {
            title: if shell.title.trim().is_empty() {
                "Untitled thread".to_string()
            } else {
                shell.title.clone()
            },
            status: shell.status.clone(),
            latest_run_id: shell.latest_run_id.clone(),
            latest_run_completed_at: shell.latest_run_completed_at.clone(),
            pending_request_id: req_id,
            pending_request_kind: req_kind,
            pending_blocking: blocking,
            pending_guest_count: shell.pending_guest_message_count.unwrap_or(0),
            is_delegated: shell.delegated_from.is_some(),
        }
    }

    fn is_actively_running(&self) -> bool {
        if self.is_delegated {
            return false;
        }
        if self.pending_blocking && self.pending_request_id.is_some() {
            return false;
        }
        matches!(
            self.status.as_str(),
            "preparing" | "queued" | "starting" | "running"
        )
    }

    fn needs_attention(&self) -> bool {
        if self.is_delegated {
            return false;
        }
        (self.pending_blocking && self.pending_request_id.is_some()) || self.pending_guest_count > 0
    }

    fn is_failed(&self) -> bool {
        !self.is_delegated && self.status == "failed"
    }
}

/// Pure, deterministic state machine over T3 Code `orchestration.subscribeShell` stream items.
/// Single source of truth for tracked threads and the latest observed orchestration sequence.
#[derive(Debug, Default)]
pub struct ThreadTracker {
    synchronized: bool,
    threads: HashMap<String, TrackedThread>,
    last_sequence: Option<u64>,
}

impl ThreadTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn last_sequence(&self) -> Option<u64> {
        self.last_sequence
    }

    pub fn is_synchronized(&self) -> bool {
        self.synchronized
    }

    /// Monotonically advance the highest observed orchestration sequence number.
    pub fn advance_sequence(&mut self, sequence: Option<u64>) {
        if let Some(seq) = sequence {
            self.last_sequence = Some(self.last_sequence.map_or(seq, |prev| prev.max(seq)));
        }
    }

    /// Apply a full or incremental snapshot chunk (suppresses notifications for pre-existing threads).
    /// T3 Code may emit multiple `snapshot` chunks during initial hydration and later emit
    /// project-enrichment `snapshot` items with `threads: []`; those enrichment frames must NOT
    /// wipe tracked threads or reset `synchronized`.
    pub fn apply_snapshot(
        &mut self,
        sequence: Option<u64>,
        threads: &[ThreadShell],
        is_enrichment_only: bool,
    ) {
        self.advance_sequence(sequence);

        if is_enrichment_only {
            return;
        }
        if !self.synchronized && !self.threads.is_empty() && threads.is_empty() {
            return;
        }
        if self.synchronized && threads.is_empty() {
            return;
        }
        if self.synchronized {
            self.threads.clear();
            self.synchronized = false;
        }
        for t in threads {
            self.threads
                .insert(t.id.clone(), TrackedThread::from_shell(t));
        }
    }

    pub fn begin_full_resync(&mut self) {
        self.threads.clear();
        self.synchronized = false;
        self.last_sequence = None;
    }

    pub fn mark_synchronized(&mut self) {
        self.synchronized = true;
    }

    pub fn remove_thread(&mut self, sequence: Option<u64>, thread_id: &str) {
        self.advance_sequence(sequence);
        self.threads.remove(thread_id);
    }

    /// Apply a live `thread.updated` event and return any notifications that should fire.
    pub fn apply_thread_update(
        &mut self,
        sequence: Option<u64>,
        location: &str,
        shell: &ThreadShell,
    ) -> Vec<NotificationEvent> {
        self.advance_sequence(sequence);

        if location != "active" {
            self.threads.remove(&shell.id);
            return Vec::new();
        }

        let next = TrackedThread::from_shell(shell);
        let prev = self.threads.insert(shell.id.clone(), next.clone());

        if !self.synchronized || next.is_delegated {
            return Vec::new();
        }

        let running_count = self.counts().running_count;
        let mut events = Vec::new();

        // 1. Pending runtime request (approval / user input)
        if next.pending_blocking
            && let Some(req_id) = &next.pending_request_id
            && prev.as_ref().and_then(|p| p.pending_request_id.as_deref()) != Some(req_id.as_str())
        {
            let kind = match next.pending_request_kind.as_deref() {
                Some("command" | "file-read" | "file-change" | "mcp-elicitation" | "permission") => {
                    NotificationKind::ApprovalNeeded
                }
                _ => NotificationKind::InputNeeded,
            };
            events.push(NotificationEvent {
                dedupe_key: format!("attention:{}:{}", shell.id, req_id),
                kind,
                thread_id: shell.id.clone(),
                thread_title: next.title.clone(),
                detail: next.pending_request_kind.clone(),
                running_count,
            });
            return events;
        }

        // 2. Guest request count increased (include sequence when available so 1->0->1 still notifies)
        let prev_guest = prev.as_ref().map(|p| p.pending_guest_count).unwrap_or(0);
        if next.pending_guest_count > prev_guest {
            let seq_tag = sequence.map(|s| s.to_string()).unwrap_or_else(|| "0".into());
            events.push(NotificationEvent {
                dedupe_key: format!("guest:{}:{}:{seq_tag}", shell.id, next.pending_guest_count),
                kind: NotificationKind::GuestRequest,
                thread_id: shell.id.clone(),
                thread_title: next.title.clone(),
                detail: None,
                running_count,
            });
            return events;
        }

        let prev_status = prev.as_ref().map(|p| p.status.as_str());
        let was_active = matches!(
            prev_status,
            Some("preparing" | "queued" | "starting" | "running" | "waiting")
        );

        // 3. Failure / Usage limit transition
        if next.status == "failed" && prev_status != Some("failed") {
            let run_key = next.latest_run_id.as_deref().unwrap_or("unknown");
            let is_limit = shell.usage_limit_reset_at.is_some()
                || shell
                    .last_error_class
                    .as_deref()
                    .is_some_and(|c| c.contains("limit") || c.contains("quota"));
            let kind = if is_limit {
                NotificationKind::UsageLimit
            } else {
                NotificationKind::Failed
            };
            events.push(NotificationEvent {
                dedupe_key: format!("failed:{}:{run_key}", shell.id),
                kind,
                thread_id: shell.id.clone(),
                thread_title: next.title.clone(),
                detail: shell.last_error.clone(),
                running_count,
            });
            return events;
        }

        // 4. Completion transition
        let completed_at_changed = next.latest_run_completed_at.is_some()
            && prev
                .as_ref()
                .and_then(|p| p.latest_run_completed_at.as_deref())
                != next.latest_run_completed_at.as_deref();
        let transitioned_to_completed = (next.status == "completed"
            && prev_status != Some("completed"))
            || (was_active && next.status == "idle" && completed_at_changed);

        let suppressed = shell.latest_run_stop_requested == Some(true)
            || shell.latest_run_background_wake == Some(true);

        if transitioned_to_completed && !suppressed {
            let run_key = next
                .latest_run_id
                .as_deref()
                .or(next.latest_run_completed_at.as_deref())
                .unwrap_or("unknown");
            events.push(NotificationEvent {
                dedupe_key: format!("completion:{}:{run_key}", shell.id),
                kind: NotificationKind::Completion,
                thread_id: shell.id.clone(),
                thread_title: next.title.clone(),
                detail: None,
                running_count,
            });
        }

        events
    }

    pub fn counts(&self) -> TaskCounts {
        let mut counts = TaskCounts::default();
        for t in self.threads.values() {
            if t.is_delegated {
                continue;
            }
            counts.active_thread_count += 1;
            if t.is_actively_running() {
                counts.running_count += 1;
            }
            if t.needs_attention() {
                counts.pending_attention_count += 1;
            }
            if t.is_failed() {
                counts.failed_count += 1;
            }
        }
        counts
    }

    pub fn running_thread_titles(&self, limit: usize) -> Vec<String> {
        let mut titles: Vec<String> = self
            .threads
            .values()
            .filter(|t| t.is_actively_running())
            .map(|t| t.title.clone())
            .collect();
        titles.sort();
        titles.truncate(limit);
        titles
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSnapshot {
    pub proxy_listen_addr: String,
    pub upstream_url: String,
    pub listener: ListenerDiagnostics,
    pub counts: TaskCounts,
    pub subscription_count: usize,
    pub last_push_summary: Option<String>,
    pub language_preference: LanguagePreference,
    pub language: Language,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_shell(id: &str, status: &str) -> ThreadShell {
        ThreadShell {
            id: id.into(),
            title: format!("Task {id}"),
            status: status.into(),
            latest_run_id: Some("run-1".into()),
            latest_run_completed_at: None,
            latest_run_stop_requested: None,
            latest_run_background_wake: None,
            last_error: None,
            last_error_class: None,
            usage_limit_reset_at: None,
            pending_runtime_request: None,
            pending_guest_message_count: None,
            delegated_from: None,
        }
    }

    #[test]
    fn initial_snapshot_suppresses_notifications_and_live_transitions_fire_once() {
        let mut tracker = ThreadTracker::new();
        let mut t1 = make_shell("t1", "running");
        let t2 = make_shell("t2", "completed");
        tracker.apply_snapshot(Some(10), &[t1.clone(), t2], false);
        tracker.apply_snapshot(Some(10), &[], true);
        tracker.mark_synchronized();
        tracker.apply_snapshot(Some(10), &[], false);
        assert!(tracker.is_synchronized());

        assert_eq!(tracker.counts().running_count, 1);

        t1.status = "completed".into();
        t1.latest_run_completed_at = Some("2026-11-28T04:00:00Z".into());
        let events = tracker.apply_thread_update(Some(11), "active", &t1);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, NotificationKind::Completion);
        assert_eq!(events[0].running_count, 0);
        assert_eq!(events[0].dedupe_key, "completion:t1:run-1");

        let dup = tracker.apply_thread_update(Some(12), "active", &t1);
        assert!(dup.is_empty());
    }

    #[test]
    fn approval_and_failure_distinguished_and_stop_requested_suppressed() {
        let mut tracker = ThreadTracker::new();
        let mut t1 = make_shell("t1", "running");
        tracker.apply_snapshot(Some(1), &[t1.clone()], false);
        tracker.mark_synchronized();

        t1.status = "waiting".into();
        t1.pending_runtime_request = Some(PendingRuntimeRequest {
            id: "req-42".into(),
            kind: "command".into(),
            blocking: Some(true),
        });
        let evs = tracker.apply_thread_update(Some(2), "active", &t1);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, NotificationKind::ApprovalNeeded);
        assert_eq!(tracker.counts().pending_attention_count, 1);
        assert_eq!(tracker.counts().running_count, 0);

        t1.pending_runtime_request = None;
        t1.status = "failed".into();
        t1.last_error = Some("boom".into());
        let evs = tracker.apply_thread_update(Some(3), "active", &t1);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].kind, NotificationKind::Failed);
        assert_eq!(tracker.counts().failed_count, 1);

        let mut t2 = make_shell("t2", "running");
        tracker.apply_thread_update(Some(4), "active", &t2);
        t2.status = "completed".into();
        t2.latest_run_stop_requested = Some(true);
        let evs = tracker.apply_thread_update(Some(5), "active", &t2);
        assert!(evs.is_empty());
    }

    #[test]
    fn advance_sequence_is_monotonic_and_resets_on_full_resync() {
        let mut tracker = ThreadTracker::new();
        tracker.apply_snapshot(Some(10), &[], false);
        tracker.advance_sequence(Some(25));
        tracker.advance_sequence(Some(18)); // out-of-order older frame must not regress
        assert_eq!(tracker.last_sequence(), Some(25));

        tracker.begin_full_resync();
        assert_eq!(tracker.last_sequence(), None);
    }

    #[test]
    fn notification_body_truncates_oversized_utf8_detail_safely() {
        let huge = "错误详情".repeat(2000);
        let ev = NotificationEvent {
            dedupe_key: "failed:t1:r1".into(),
            kind: NotificationKind::Failed,
            thread_id: "t1".into(),
            thread_title: "长标题".repeat(100),
            detail: Some(huge),
            running_count: 0,
        };
        let body = ev.body();
        assert!(body.len() < 1500, "body must stay safely below RFC 8291 3993-byte limit");
        assert!(body.contains('…'));
    }

    #[test]
    fn t3_token_debug_redacts_secret_and_checks_renewal() {
        let now = Utc::now();
        let tok = T3Token::new("super-secret-value", Some(now + Duration::hours(12)));
        let dbg = format!("{tok:?}");
        assert!(!dbg.contains("super-secret-value"));
        assert!(dbg.contains("[REDACTED]"));
        assert!(tok.needs_renewal(now, Duration::hours(24)));
        assert!(!tok.needs_renewal(now, Duration::hours(6)));
    }

    #[test]
    fn subscription_mode_deserializes_legacy_values_forgivingly() {
        assert_eq!(
            serde_json::to_string(&SubscriptionMode::Declarative).unwrap(),
            r#""declarative""#
        );
        assert_eq!(
            serde_json::from_str::<SubscriptionMode>(r#""service-worker""#).unwrap(),
            SubscriptionMode::ServiceWorker
        );
        assert_eq!(
            serde_json::from_str::<SubscriptionMode>(r#""legacy-v0""#).unwrap(),
            SubscriptionMode::Declarative
        );
    }

    #[test]
    fn subscription_channel_routes_events_and_overview_independently() {
        assert_eq!(
            serde_json::from_str::<SubscriptionChannel>(r#""events""#).unwrap(),
            SubscriptionChannel::Events
        );
        assert_eq!(
            serde_json::from_str::<SubscriptionChannel>(r#""overview""#).unwrap(),
            SubscriptionChannel::Overview
        );
        assert_eq!(
            serde_json::from_str::<SubscriptionChannel>(r#""unknown""#).unwrap(),
            SubscriptionChannel::All
        );

        let make = |channel| StoredSubscription {
            id: "id".into(),
            endpoint: "https://web.push.apple.com/test".into(),
            p256dh: "k".into(),
            auth: "a".into(),
            mode: SubscriptionMode::Declarative,
            channel,
            device_label: "iPhone".into(),
            origin: Some("https://pwa.example.com".into()),
            created_at: Utc::now(),
            last_success_at: None,
            last_error: None,
        };

        assert!(make(SubscriptionChannel::All).accepts(PushKind::Event));
        assert!(make(SubscriptionChannel::All).accepts(PushKind::Overview));
        assert!(make(SubscriptionChannel::Events).accepts(PushKind::Event));
        assert!(!make(SubscriptionChannel::Events).accepts(PushKind::Overview));
        assert!(!make(SubscriptionChannel::Overview).accepts(PushKind::Event));
        assert!(make(SubscriptionChannel::Overview).accepts(PushKind::Overview));
    }
}
