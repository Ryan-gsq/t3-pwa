use crate::config::{AppConfig, build_api_http_client, detect_system_locale};
use crate::domain::{
    Language, LanguagePreference, ListenerDiagnostics, ListenerPhase, PairingError, PairingOutcome,
    PublicSubscriptionSummary, PushKind, StoredSubscription, SubscriptionChannel, SubscriptionMode,
    T3Token, TaskCounts, UiSnapshot,
};
use crate::storage::{SecureStore, constant_time_code_eq, generate_pairing_code};
use crate::t3::{T3_PWA_CLIENT_LABEL, T3Client, mint_local_t3_pairing_token};
use crate::webpush::{
    DeclarativePushPayload, PushDispatchReport, VapidKeyPair, deliver_to_subscriptions,
};
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};
use tokio::sync::{Notify, watch};

const PAIRING_LOCKOUT_SECS: i64 = 60;
const PAIRING_MAX_ATTEMPTS: u32 = 5;

struct PairingState {
    code: String,
    failed_attempts: u32,
    locked_until: Option<DateTime<Utc>>,
}

/// Encapsulated runtime state container.
///
/// Owns all interior-mutable runtime state, persistence (`SecureStore`), the pooled API HTTP
/// client, and UI update notifications. Keeping locks private guarantees:
/// - strict lock ordering (`store` -> `cached_t3_token`) prevents token cache divergence
/// - `upstream_token_override` is honored uniformly by both listener and proxy auto-login
/// - every UI-visible mutation automatically signals `ui_tx`
/// - lock poisoning is handled in one place
pub struct AppState {
    pub config: AppConfig,
    language_preference: RwLock<LanguagePreference>,
    http: reqwest::Client,
    store: Mutex<SecureStore>,
    vapid: VapidKeyPair,
    listener_diag: RwLock<ListenerDiagnostics>,
    counts: RwLock<TaskCounts>,
    last_push_summary: RwLock<Option<String>>,
    cached_t3_token: RwLock<Option<String>>,
    pairing: Mutex<PairingState>,
    reconnect_notify: Notify,
    ui_tx: watch::Sender<u64>,
}

fn lock_unpoison<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn read_unpoison<T>(rw: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    rw.read().unwrap_or_else(|e| e.into_inner())
}

fn write_unpoison<T>(rw: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    rw.write().unwrap_or_else(|e| e.into_inner())
}

impl AppState {
    pub fn new(config: AppConfig) -> Result<Arc<Self>> {
        let http = build_api_http_client()?;
        let mut store = SecureStore::open(&config.data_dir, config.use_keychain)?;
        let vapid = match store.get_vapid_private_key() {
            Some(existing) => VapidKeyPair::from_private_b64(&existing)?,
            None => {
                let fresh = VapidKeyPair::generate();
                store.set_vapid_private_key(fresh.private_b64())?;
                fresh
            }
        };

        let pairing_code = config
            .static_pairing_code
            .clone()
            .unwrap_or_else(generate_pairing_code);
        let (ui_tx, _) = watch::channel(0u64);

        let initial_t3_token = config
            .upstream_token_override
            .clone()
            .or_else(|| store.get_t3_access_token().map(|t| t.access_token));

        let initial_language_pref = LanguagePreference::parse_or_default(&config.language);

        Ok(Arc::new(Self {
            config,
            language_preference: RwLock::new(initial_language_pref),
            http,
            store: Mutex::new(store),
            vapid,
            listener_diag: RwLock::new(ListenerDiagnostics::default()),
            counts: RwLock::new(TaskCounts::default()),
            last_push_summary: RwLock::new(None),
            cached_t3_token: RwLock::new(initial_t3_token),
            pairing: Mutex::new(PairingState {
                code: pairing_code,
                failed_attempts: 0,
                locked_until: None,
            }),
            reconnect_notify: Notify::new(),
            ui_tx,
        }))
    }

    pub(crate) fn api_http_client(&self) -> reqwest::Client {
        self.http.clone()
    }

    pub fn vapid_public_key_b64(&self) -> String {
        self.vapid.public_b64()
    }

    pub fn language_preference(&self) -> LanguagePreference {
        *read_unpoison(&self.language_preference)
    }

    pub fn effective_language(&self) -> Language {
        self.language_preference().resolve(detect_system_locale())
    }

    /// Update the host language preference (`auto` | `en` | `zh`) at runtime and persist to `config.toml`.
    pub fn set_language_preference(
        &self,
        pref: LanguagePreference,
        config_path: Option<&std::path::Path>,
    ) -> Result<Language> {
        let mut updated_cfg = self.config.clone();
        updated_cfg.language = pref.as_str().to_string();
        updated_cfg.save(config_path)?;
        *write_unpoison(&self.language_preference) = pref;
        self.notify_ui();
        Ok(pref.resolve(detect_system_locale()))
    }

    // --- T3 Upstream Token (SSOT: env override -> store + lock-free read cache) ---

    pub(crate) fn cached_t3_access_token(&self) -> Option<String> {
        if let Some(ref override_token) = self.config.upstream_token_override {
            return Some(override_token.clone());
        }
        read_unpoison(&self.cached_t3_token).clone()
    }

    pub fn effective_t3_token(&self) -> Option<T3Token> {
        if let Some(ref override_token) = self.config.upstream_token_override {
            return Some(T3Token::new(override_token.clone(), None));
        }
        lock_unpoison(&self.store).get_t3_access_token()
    }

    pub fn has_t3_access_token(&self) -> bool {
        self.effective_t3_token().is_some()
    }

    /// Persist a new T3 access token and atomically synchronize the in-memory read cache
    /// under strict `store -> cached_t3_token` lock order.
    pub fn set_t3_access_token(
        &self,
        token: String,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<()> {
        let mut store = lock_unpoison(&self.store);
        store.set_t3_access_token(token.clone(), expires_at)?;
        *write_unpoison(&self.cached_t3_token) = Some(token);
        Ok(())
    }

    /// Re-read the T3 access token from Keychain / disk so an external `t3-pwa pair` CLI
    /// execution is picked up by a running daemon without restarting.
    pub(crate) fn reload_t3_token_from_storage(&self) -> Option<T3Token> {
        if let Some(ref override_token) = self.config.upstream_token_override {
            return Some(T3Token::new(override_token.clone(), None));
        }
        let mut store = lock_unpoison(&self.store);
        let reloaded = store.reload_t3_access_token();
        *write_unpoison(&self.cached_t3_token) = reloaded.as_ref().map(|t| t.access_token.clone());
        reloaded
    }

    /// Canonical T3 Code pairing workflow:
    /// 1. Reject if `T3_PWA_UPSTREAM_TOKEN` env override is active
    /// 2. Resolve current session ID (if already paired)
    /// 3. Exchange one-time pairing token for a bearer access token
    /// 4. Revoke all stale `t3-pwa` client sessions in T3 Code
    /// 5. Persist + cache new token and wake the WS listener immediately
    pub async fn pair_with_token(&self, pairing_token: &str) -> Result<PairingOutcome> {
        if self.config.upstream_token_override.is_some() {
            anyhow::bail!(
                "T3_PWA_UPSTREAM_TOKEN environment override is active; unset it before re-pairing"
            );
        }
        let t3 = T3Client::new(&self.config.upstream_url, self.api_http_client());
        let previous_session_id = match self.effective_t3_token() {
            Some(prev) => t3.fetch_session_id(&prev.access_token).await,
            None => None,
        };

        let new_token = t3.exchange_pairing_token(pairing_token).await?;
        let revoked_previous = t3
            .cleanup_stale_t3pwa_sessions(&new_token.access_token, previous_session_id.as_deref())
            .await;
        let expires_at = new_token.expires_at.unwrap_or_else(Utc::now);

        self.set_t3_access_token(new_token.access_token, new_token.expires_at)?;
        self.request_reconnect();

        Ok(PairingOutcome {
            expires_at,
            revoked_previous,
        })
    }

    /// Mint a one-time pairing token via the local `t3 pair` CLI and execute `pair_with_token`.
    pub async fn pair_via_local_t3_cli(&self) -> Result<String> {
        let cli_path = self.config.resolve_t3_cli_path()?;
        let pairing_token =
            mint_local_t3_pairing_token(cli_path, T3_PWA_CLIENT_LABEL, "5m").await?;
        let outcome = self.pair_with_token(&pairing_token).await?;
        Ok(format!(
            "Paired with T3 Code (full scopes incl. relay:configure; cleaned up {} previous t3-pwa pairing(s)), expires {}",
            outcome.revoked_previous,
            outcome.expires_at.to_rfc3339()
        ))
    }

    // --- Subscriptions & Deduplication ---

    pub fn public_subscriptions(&self) -> Vec<PublicSubscriptionSummary> {
        lock_unpoison(&self.store).public_subscriptions()
    }

    pub fn upsert_subscription(
        &self,
        endpoint: String,
        p256dh: String,
        auth: String,
        mode: SubscriptionMode,
        device_label: String,
        origin: Option<String>,
    ) -> Result<StoredSubscription> {
        self.upsert_subscription_with_channel(
            endpoint,
            p256dh,
            auth,
            mode,
            SubscriptionChannel::All,
            device_label,
            origin,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_subscription_with_channel(
        &self,
        endpoint: String,
        p256dh: String,
        auth: String,
        mode: SubscriptionMode,
        channel: SubscriptionChannel,
        device_label: String,
        origin: Option<String>,
    ) -> Result<StoredSubscription> {
        let saved = lock_unpoison(&self.store).upsert_subscription(
            endpoint,
            p256dh,
            auth,
            mode,
            channel,
            device_label,
            origin,
        )?;
        self.notify_ui();
        Ok(saved)
    }

    pub fn remove_subscription(&self, id: &str) -> Result<bool> {
        let removed = lock_unpoison(&self.store).remove_subscription(id)?;
        self.notify_ui();
        Ok(removed)
    }

    pub(crate) fn mark_dedupe_key(&self, key: String) -> Result<bool> {
        lock_unpoison(&self.store).mark_dedupe_key(key)
    }

    // --- PWA Pairing & Session Management ---

    pub fn current_pairing_code(&self) -> String {
        lock_unpoison(&self.pairing).code.clone()
    }

    pub fn rotate_pairing_code(&self) -> String {
        let next = generate_pairing_code();
        {
            let mut p = lock_unpoison(&self.pairing);
            p.code = next.clone();
            p.failed_attempts = 0;
            p.locked_until = None;
        }
        self.notify_ui();
        next
    }

    pub fn verify_pairing_code(&self, supplied: &str) -> Result<(), PairingError> {
        let mut p = lock_unpoison(&self.pairing);
        let now = Utc::now();
        if let Some(until) = p.locked_until {
            if now < until {
                let retry_after_secs = (until - now).num_seconds().max(1);
                return Err(PairingError::LockedOut { retry_after_secs });
            }
            p.locked_until = None;
            p.failed_attempts = 0;
        }
        if constant_time_code_eq(&p.code, supplied) {
            p.failed_attempts = 0;
            p.locked_until = None;
            return Ok(());
        }
        p.failed_attempts += 1;
        if p.failed_attempts >= PAIRING_MAX_ATTEMPTS {
            p.locked_until = Some(now + chrono::Duration::seconds(PAIRING_LOCKOUT_SECS));
            return Err(PairingError::TooManyAttempts {
                lockout_secs: PAIRING_LOCKOUT_SECS,
            });
        }
        Err(PairingError::InvalidCode)
    }

    pub(crate) fn issue_pwa_session(&self) -> Result<String> {
        lock_unpoison(&self.store).issue_pwa_session()
    }

    pub(crate) fn verify_pwa_session(&self, token: &str) -> bool {
        lock_unpoison(&self.store).verify_pwa_session(token)
    }

    pub(crate) fn revoke_pwa_session(&self, token: &str) -> Result<()> {
        lock_unpoison(&self.store).revoke_pwa_session(token)
    }

    // --- Listener Diagnostics & Task Counts ---

    pub(crate) fn set_environment_metadata(
        &self,
        environment_id: String,
        label: Option<String>,
        server_version: Option<String>,
    ) {
        {
            let mut diag = write_unpoison(&self.listener_diag);
            diag.environment_id = Some(environment_id);
            diag.environment_label = label;
            diag.server_version = server_version;
        }
        self.notify_ui();
    }

    pub(crate) fn environment_id(&self) -> Option<String> {
        read_unpoison(&self.listener_diag).environment_id.clone()
    }

    pub(crate) fn mark_listener_unpaired(&self, message: impl Into<String>) {
        {
            let mut diag = write_unpoison(&self.listener_diag);
            diag.phase = ListenerPhase::Unpaired;
            diag.connected = false;
            diag.last_error = Some(message.into());
        }
        self.notify_ui();
    }

    pub(crate) fn mark_listener_connecting(&self) {
        {
            let mut diag = write_unpoison(&self.listener_diag);
            diag.phase = if diag.reconnect_count == 0 {
                ListenerPhase::Connecting
            } else {
                ListenerPhase::Reconnecting
            };
            diag.connected = false;
        }
        self.notify_ui();
    }

    pub(crate) fn mark_listener_syncing(&self) {
        {
            let mut diag = write_unpoison(&self.listener_diag);
            diag.phase = ListenerPhase::Syncing;
            diag.connected = true;
            diag.last_error = None;
        }
        self.notify_ui();
    }

    pub(crate) fn record_listener_error(&self, error: impl Into<String>) {
        {
            let mut diag = write_unpoison(&self.listener_diag);
            diag.phase = ListenerPhase::Error;
            diag.connected = false;
            diag.reconnect_count += 1;
            diag.last_error = Some(error.into());
        }
        self.notify_ui();
    }

    pub fn set_listener_error_message(&self, error: Option<String>) {
        write_unpoison(&self.listener_diag).last_error = error;
        self.notify_ui();
    }

    pub(crate) fn update_tracker_state(
        &self,
        counts: TaskCounts,
        last_sequence: Option<u64>,
        synchronized: bool,
    ) {
        *write_unpoison(&self.counts) = counts;
        {
            let mut diag = write_unpoison(&self.listener_diag);
            if let Some(seq) = last_sequence {
                diag.last_sequence = Some(seq);
            }
            if synchronized {
                diag.phase = ListenerPhase::Connected;
                diag.connected = true;
            }
            diag.last_event_at = Some(Utc::now());
        }
        self.notify_ui();
    }

    // --- Reconnect & UI Watch ---

    pub fn request_reconnect(&self) {
        self.reconnect_notify.notify_waiters();
    }

    pub(crate) fn reconnect_notified(&self) -> tokio::sync::futures::Notified<'_> {
        self.reconnect_notify.notified()
    }

    pub fn subscribe_ui_updates(&self) -> watch::Receiver<u64> {
        self.ui_tx.subscribe()
    }

    fn notify_ui(&self) {
        self.ui_tx.send_modify(|v| *v = v.wrapping_add(1));
    }

    pub fn ui_snapshot(&self) -> UiSnapshot {
        let sub_count = lock_unpoison(&self.store).subscriptions().len();
        let language_preference = self.language_preference();
        UiSnapshot {
            proxy_listen_addr: self.config.listen_addr.clone(),
            upstream_url: self.config.upstream_url.clone(),
            listener: read_unpoison(&self.listener_diag).clone(),
            counts: *read_unpoison(&self.counts),
            subscription_count: sub_count,
            last_push_summary: read_unpoison(&self.last_push_summary).clone(),
            language_preference,
            language: language_preference.resolve(detect_system_locale()),
        }
    }

    // --- Web Push Dispatch ---

    pub(crate) async fn dispatch_push<F>(
        &self,
        http: &reqwest::Client,
        kind: PushKind,
        title_summary: &str,
        urgency: &'static str,
        build_payload: F,
    ) -> Result<PushDispatchReport>
    where
        F: Fn(&str) -> DeclarativePushPayload,
    {
        let subs: Vec<StoredSubscription> = lock_unpoison(&self.store)
            .subscriptions()
            .iter()
            .filter(|s| s.accepts(kind))
            .cloned()
            .collect();
        if subs.is_empty() {
            return Ok(PushDispatchReport {
                sent: 0,
                failed: 0,
                pruned: 0,
                errors: Vec::new(),
            });
        }

        let fallback_origin = self.config.local_origin_url();
        let batch = deliver_to_subscriptions(
            &self.vapid,
            self.config.push_subject.as_deref(),
            &fallback_origin,
            http,
            &subs,
            urgency,
            build_payload,
        )
        .await;

        let pruned = {
            let mut store = lock_unpoison(&self.store);
            match store.apply_push_results(&batch.outcomes, &batch.dead_targets) {
                Ok(n) => n,
                Err(err) => {
                    tracing::warn!(error = %err, "failed to persist Web Push delivery outcomes");
                    0
                }
            }
        };

        let summary = format!(
            "{title_summary} — sent {}, failed {}, pruned {}",
            batch.sent, batch.failed, pruned
        );
        *write_unpoison(&self.last_push_summary) = Some(summary);
        self.notify_ui();

        Ok(PushDispatchReport {
            sent: batch.sent,
            failed: batch.failed,
            pruned,
            errors: batch.errors,
        })
    }

    pub async fn send_test_push(&self) -> Result<PushDispatchReport> {
        let running = read_unpoison(&self.counts).running_count;
        let lang = self.effective_language();
        let title_summary = match lang {
            Language::Zh => "T3 Code PWA 推送已就绪",
            Language::En => "T3 Code PWA Push Ready",
        };
        self.dispatch_push(
            &self.http,
            PushKind::Event,
            title_summary,
            "high",
            move |origin| DeclarativePushPayload::test_notification(origin, running, lang),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn test_state(code: Option<&str>) -> (Arc<AppState>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("t3pwa-state-{}", Uuid::new_v4()));
        let cfg = AppConfig {
            data_dir: dir.clone(),
            use_keychain: false,
            static_pairing_code: code.map(str::to_string),
            ..Default::default()
        };
        (AppState::new(cfg).unwrap(), dir)
    }

    #[test]
    fn set_t3_access_token_keeps_cache_and_store_in_sync() {
        let (state, dir) = test_state(None);
        assert!(state.cached_t3_access_token().is_none());
        assert!(!state.has_t3_access_token());

        state
            .set_t3_access_token("tok-abc".to_string(), None)
            .unwrap();
        assert_eq!(state.cached_t3_access_token().as_deref(), Some("tok-abc"));
        assert_eq!(
            state.effective_t3_token().map(|t| t.access_token).as_deref(),
            Some("tok-abc")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reload_t3_token_updates_cache_from_external_process_write() {
        let (daemon_state, dir) = test_state(None);
        assert!(daemon_state.cached_t3_access_token().is_none());

        // Simulate separate CLI `t3-pwa pair` process writing token to same data_dir
        let cli_state = AppState::new(AppConfig {
            data_dir: dir.clone(),
            use_keychain: false,
            ..Default::default()
        })
        .unwrap();
        cli_state
            .set_t3_access_token("external-cli-tok".into(), None)
            .unwrap();

        let reloaded = daemon_state.reload_t3_token_from_storage().unwrap();
        assert_eq!(reloaded.access_token, "external-cli-tok");
        assert_eq!(
            daemon_state.cached_t3_access_token().as_deref(),
            Some("external-cli-tok")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn upstream_token_override_takes_precedence_and_blocks_repairing() {
        let dir = std::env::temp_dir().join(format!("t3pwa-override-{}", Uuid::new_v4()));
        let state = AppState::new(AppConfig {
            data_dir: dir.clone(),
            use_keychain: false,
            upstream_token_override: Some("env-override-tok".into()),
            ..Default::default()
        })
        .unwrap();

        state
            .set_t3_access_token("stored-tok".into(), None)
            .unwrap();
        assert_eq!(
            state.cached_t3_access_token().as_deref(),
            Some("env-override-tok")
        );
        assert_eq!(
            state.effective_t3_token().unwrap().access_token,
            "env-override-tok"
        );
        assert!(state.pair_with_token("some-code").await.is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pairing_code_locks_out_after_five_failures() {
        let (state, dir) = test_state(Some("ABCD-1234"));
        for _ in 0..4 {
            assert_eq!(
                state.verify_pairing_code("WRONG"),
                Err(PairingError::InvalidCode)
            );
        }
        assert_eq!(
            state.verify_pairing_code("WRONG"),
            Err(PairingError::TooManyAttempts {
                lockout_secs: PAIRING_LOCKOUT_SECS
            })
        );
        assert!(matches!(
            state.verify_pairing_code("ABCD-1234"),
            Err(PairingError::LockedOut { .. })
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn language_preference_persists_to_config_and_resolves_english_by_default() {
        let (state, dir) = test_state(None);
        let cfg_path = dir.join("config.toml");

        assert_eq!(
            LanguagePreference::Auto.resolve(Some("zh_CN.UTF-8")),
            Language::Zh
        );
        assert_eq!(
            LanguagePreference::Auto.resolve(Some("ja_JP.UTF-8")),
            Language::En
        );
        assert_eq!(LanguagePreference::Auto.resolve(None), Language::En);

        let resolved = state
            .set_language_preference(LanguagePreference::En, Some(&cfg_path))
            .unwrap();
        assert_eq!(resolved, Language::En);
        assert_eq!(state.language_preference(), LanguagePreference::En);
        assert_eq!(state.ui_snapshot().language, Language::En);

        let reloaded = AppConfig::load_with_env(Some(&cfg_path), |_| None).unwrap();
        assert_eq!(reloaded.language, "en");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
