use crate::domain::{
    PublicSubscriptionSummary, StoredSubscription, SubscriptionChannel, SubscriptionMode, T3Token,
};
use anyhow::{Context, Result};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use subtle::ConstantTimeEq;
use tracing::warn;
use uuid::Uuid;

#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

const KEYCHAIN_SERVICE: &str = "com.t3pwa.secrets";
const KEYCHAIN_VAPID_ACCOUNT: &str = "vapid_private_key";
const KEYCHAIN_T3_TOKEN_ACCOUNT: &str = "t3_access_token";
const MAX_DEDUPE_KEYS: usize = 512;
const MAX_SESSION_HASHES: usize = 32;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct FallbackSecretsFile {
    vapid_private_key_b64: Option<String>,
    t3_access_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct PersistedStateFile {
    t3_token_expires_at: Option<DateTime<Utc>>,
    subscriptions: Vec<StoredSubscription>,
    session_hashes: Vec<String>,
    dedupe_keys: VecDeque<String>,
}

pub(crate) struct SecureStore {
    data_dir: PathBuf,
    use_keychain: bool,
    state: PersistedStateFile,
    fallback_secrets: FallbackSecretsFile,
    /// In-memory cache of resolved secrets so hot-path reads do not spawn macOS `security`.
    cached_vapid_key: Option<String>,
    cached_t3_token: Option<String>,
}

impl SecureStore {
    pub(crate) fn open(data_dir: &Path, use_keychain: bool) -> Result<Self> {
        fs::create_dir_all(data_dir)
            .with_context(|| format!("failed to create data_dir {}", data_dir.display()))?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(data_dir, fs::Permissions::from_mode(0o700));
        }

        let state_path = data_dir.join("state.json");
        let state: PersistedStateFile = Self::load_json_or_quarantine(&state_path)?;

        let secrets_path = data_dir.join("secrets.json");
        let fallback_secrets: FallbackSecretsFile = Self::load_json_or_quarantine(&secrets_path)?;

        let cached_vapid_key = if use_keychain {
            Self::keychain_get(KEYCHAIN_VAPID_ACCOUNT)
                .or_else(|| fallback_secrets.vapid_private_key_b64.clone())
        } else {
            fallback_secrets.vapid_private_key_b64.clone()
        };

        let cached_t3_token = if use_keychain {
            Self::keychain_get(KEYCHAIN_T3_TOKEN_ACCOUNT)
                .or_else(|| fallback_secrets.t3_access_token.clone())
        } else {
            fallback_secrets.t3_access_token.clone()
        };

        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            use_keychain,
            state,
            fallback_secrets,
            cached_vapid_key,
            cached_t3_token,
        })
    }

    /// Parse a persisted JSON file; if corrupted, atomically quarantine it via `fs::rename`
    /// (preserving 0600 permissions and avoiding duplicate backups on subsequent startups).
    fn load_json_or_quarantine<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
        if !path.exists() {
            return Ok(T::default());
        }
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        match serde_json::from_str(&raw) {
            Ok(parsed) => Ok(parsed),
            Err(err) => {
                let quarantine = path.with_extension(format!(
                    "corrupt.{}.{}.json",
                    Utc::now().timestamp(),
                    Uuid::new_v4().simple()
                ));
                let _ = fs::rename(path, &quarantine);
                warn!(
                    path = %path.display(),
                    quarantine = %quarantine.display(),
                    error = %err,
                    "corrupted persisted JSON file quarantined; initializing empty state"
                );
                Ok(T::default())
            }
        }
    }

    fn state_path(&self) -> PathBuf {
        self.data_dir.join("state.json")
    }

    fn secrets_path(&self) -> PathBuf {
        self.data_dir.join("secrets.json")
    }

    fn write_restricted_file(path: &Path, content: &[u8]) -> Result<()> {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("persisted");
        let tmp = path.with_file_name(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            Uuid::new_v4().simple()
        ));

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            opts.mode(0o600);
        }

        let write_result = (|| -> Result<()> {
            let mut f = opts.open(&tmp)?;
            f.write_all(content)?;
            f.sync_all()?;
            drop(f);
            #[cfg(windows)]
            if path.exists() {
                let _ = fs::remove_file(path);
            }
            fs::rename(&tmp, path)?;
            #[cfg(unix)]
            {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
            }
            Ok(())
        })();

        if write_result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        write_result
    }

    fn persist_state(&self) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(&self.state)?;
        Self::write_restricted_file(&self.state_path(), &bytes)
    }

    fn persist_fallback_secrets(&self) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(&self.fallback_secrets)?;
        Self::write_restricted_file(&self.secrets_path(), &bytes)
    }

    fn keychain_get(account: &str) -> Option<String> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let output = Command::new("security")
            .args([
                "find-generic-password",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                account,
                "-w",
            ])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let s = String::from_utf8(output.stdout).ok()?.trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }

    fn keychain_set(account: &str, value: &str) -> bool {
        if !cfg!(target_os = "macos") {
            return false;
        }
        Command::new("security")
            .args([
                "add-generic-password",
                "-U",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                account,
                "-w",
                value,
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    pub(crate) fn get_vapid_private_key(&self) -> Option<String> {
        self.cached_vapid_key.clone()
    }

    pub(crate) fn set_vapid_private_key(&mut self, key_b64: String) -> Result<()> {
        if self.use_keychain && Self::keychain_set(KEYCHAIN_VAPID_ACCOUNT, &key_b64) {
            if self.fallback_secrets.vapid_private_key_b64.is_some() {
                self.fallback_secrets.vapid_private_key_b64 = None;
                self.persist_fallback_secrets()?;
            }
            self.cached_vapid_key = Some(key_b64);
            return Ok(());
        }
        self.fallback_secrets.vapid_private_key_b64 = Some(key_b64.clone());
        self.persist_fallback_secrets()?;
        self.cached_vapid_key = Some(key_b64);
        Ok(())
    }

    pub(crate) fn get_t3_access_token(&self) -> Option<T3Token> {
        self.cached_t3_token
            .clone()
            .map(|t| T3Token::new(t, self.state.t3_token_expires_at))
    }

    /// Re-read the T3 access token and expiry from Keychain / disk so an external
    /// `t3-pwa pair` invocation is picked up by a running daemon without restart.
    pub(crate) fn reload_t3_access_token(&mut self) -> Option<T3Token> {
        if let Ok(disk_secrets) = Self::load_json_or_quarantine::<FallbackSecretsFile>(&self.secrets_path()) {
            self.fallback_secrets = disk_secrets;
        }
        if let Ok(disk_state) = Self::load_json_or_quarantine::<PersistedStateFile>(&self.state_path()) {
            self.state.t3_token_expires_at = disk_state.t3_token_expires_at;
        }
        self.cached_t3_token = if self.use_keychain {
            Self::keychain_get(KEYCHAIN_T3_TOKEN_ACCOUNT)
                .or_else(|| self.fallback_secrets.t3_access_token.clone())
        } else {
            self.fallback_secrets.t3_access_token.clone()
        };
        self.get_t3_access_token()
    }

    pub(crate) fn set_t3_access_token(
        &mut self,
        token: String,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<()> {
        // Persist secret first so a write failure never leaves mismatched expiry in state.json.
        if self.use_keychain && Self::keychain_set(KEYCHAIN_T3_TOKEN_ACCOUNT, &token) {
            if self.fallback_secrets.t3_access_token.is_some() {
                self.fallback_secrets.t3_access_token = None;
                self.persist_fallback_secrets()?;
            }
        } else {
            self.fallback_secrets.t3_access_token = Some(token.clone());
            self.persist_fallback_secrets()?;
        }

        self.state.t3_token_expires_at = expires_at;
        self.persist_state()?;
        self.cached_t3_token = Some(token);
        Ok(())
    }

    pub(crate) fn subscriptions(&self) -> &[StoredSubscription] {
        &self.state.subscriptions
    }

    pub(crate) fn public_subscriptions(&self) -> Vec<PublicSubscriptionSummary> {
        self.state
            .subscriptions
            .iter()
            .map(PublicSubscriptionSummary::from)
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn upsert_subscription(
        &mut self,
        endpoint: String,
        p256dh: String,
        auth: String,
        mode: SubscriptionMode,
        channel: SubscriptionChannel,
        device_label: String,
        origin: Option<String>,
    ) -> Result<StoredSubscription> {
        if let Some(existing) = self
            .state
            .subscriptions
            .iter_mut()
            .find(|s| s.endpoint == endpoint)
        {
            existing.p256dh = p256dh;
            existing.auth = auth;
            existing.mode = mode;
            existing.channel = channel;
            existing.device_label = device_label;
            if origin.is_some() {
                existing.origin = origin;
            }
            existing.last_error = None;
            let cloned = existing.clone();
            self.persist_state()?;
            return Ok(cloned);
        }

        let sub = StoredSubscription {
            id: Uuid::new_v4().to_string(),
            endpoint,
            p256dh,
            auth,
            mode,
            channel,
            device_label,
            origin,
            created_at: Utc::now(),
            last_success_at: None,
            last_error: None,
        };
        self.state.subscriptions.push(sub.clone());
        self.persist_state()?;
        Ok(sub)
    }

    pub(crate) fn remove_subscription(&mut self, id: &str) -> Result<bool> {
        let before = self.state.subscriptions.len();
        self.state.subscriptions.retain(|s| s.id != id);
        let removed = self.state.subscriptions.len() != before;
        if removed {
            self.persist_state()?;
        }
        Ok(removed)
    }

    /// Atomically record per-subscription push delivery outcomes and prune permanently expired
    /// (HTTP 404/410) subscriptions in a single `state.json` write.
    /// Matches `(id, p256dh)` when pruning so a concurrently re-keyed subscription is never deleted.
    pub(crate) fn apply_push_results(
        &mut self,
        outcomes: &HashMap<String, std::result::Result<(), String>>,
        dead_targets: &[(String, String)],
    ) -> Result<usize> {
        let now = Utc::now();
        let mut changed = false;

        for sub in &mut self.state.subscriptions {
            if let Some(res) = outcomes.get(&sub.id) {
                changed = true;
                match res {
                    Ok(()) => {
                        sub.last_success_at = Some(now);
                        sub.last_error = None;
                    }
                    Err(e) => {
                        sub.last_error = Some(e.clone());
                    }
                }
            }
        }

        let before = self.state.subscriptions.len();
        let mut pruned_overview_origins: Vec<Option<String>> = Vec::new();
        if !dead_targets.is_empty() {
            self.state.subscriptions.retain(|s| {
                let is_dead = dead_targets
                    .iter()
                    .any(|(dead_id, dead_key)| dead_id == &s.id && dead_key == &s.p256dh);
                if is_dead && s.channel == SubscriptionChannel::Overview {
                    pruned_overview_origins.push(s.origin.clone());
                }
                !is_dead
            });
        }
        let pruned = before - self.state.subscriptions.len();
        if pruned > 0 {
            changed = true;
            // Self-heal: if an isolated overview subscription expired and no overview channel
            // remains for that origin, promote `Events` subscriptions back to `All`.
            for origin in pruned_overview_origins {
                let has_remaining_overview = self
                    .state
                    .subscriptions
                    .iter()
                    .any(|s| s.channel == SubscriptionChannel::Overview && s.origin == origin);
                if !has_remaining_overview {
                    for sub in &mut self.state.subscriptions {
                        if sub.channel == SubscriptionChannel::Events && sub.origin == origin {
                            sub.channel = SubscriptionChannel::All;
                        }
                    }
                }
            }
        }

        if changed {
            self.persist_state()?;
        }
        Ok(pruned)
    }

    pub(crate) fn issue_pwa_session(&mut self) -> Result<String> {
        let mut raw = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut raw);
        let token = URL_SAFE_NO_PAD.encode(raw);
        let hash = hash_token(&token);
        self.state.session_hashes.push(hash);
        if self.state.session_hashes.len() > MAX_SESSION_HASHES {
            let drain = self.state.session_hashes.len() - MAX_SESSION_HASHES;
            self.state.session_hashes.drain(0..drain);
        }
        self.persist_state()?;
        Ok(token)
    }

    pub(crate) fn verify_pwa_session(&self, token: &str) -> bool {
        if token.is_empty() {
            return false;
        }
        let candidate = hash_token(token);
        let cand_bytes = candidate.as_bytes();
        self.state.session_hashes.iter().any(|stored| {
            let sb = stored.as_bytes();
            sb.len() == cand_bytes.len() && bool::from(sb.ct_eq(cand_bytes))
        })
    }

    pub(crate) fn revoke_pwa_session(&mut self, token: &str) -> Result<()> {
        let target = hash_token(token);
        let before = self.state.session_hashes.len();
        self.state.session_hashes.retain(|h| h != &target);
        if self.state.session_hashes.len() != before {
            self.persist_state()?;
        }
        Ok(())
    }

    /// Returns `true` if the dedupe key was newly inserted (should notify),
    /// or `false` if it was already seen (duplicate -> suppress).
    pub(crate) fn mark_dedupe_key(&mut self, key: String) -> Result<bool> {
        if self.state.dedupe_keys.iter().any(|k| k == &key) {
            return Ok(false);
        }
        self.state.dedupe_keys.push_back(key);
        while self.state.dedupe_keys.len() > MAX_DEDUPE_KEYS {
            self.state.dedupe_keys.pop_front();
        }
        self.persist_state()?;
        Ok(true)
    }
}

pub(crate) fn generate_pairing_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut bytes = [0u8; 8];
    rand::thread_rng().fill_bytes(&mut bytes);
    let chars: Vec<char> = bytes
        .iter()
        .map(|b| ALPHABET[(*b as usize) % ALPHABET.len()] as char)
        .collect();
    format!(
        "{}-{}",
        chars[0..4].iter().collect::<String>(),
        chars[4..8].iter().collect::<String>()
    )
}

pub(crate) fn constant_time_code_eq(expected: &str, supplied: &str) -> bool {
    let a = expected
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect::<String>();
    let b = supplied
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect::<String>();
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    URL_SAFE_NO_PAD.encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_code_matches_case_and_dash_insensitively() {
        assert!(constant_time_code_eq("ABCD-2345", "abcd2345"));
        assert!(constant_time_code_eq("ABCD-2345", " abcd-2345 "));
        assert!(!constant_time_code_eq("ABCD-2345", "ABCD-2346"));
        assert!(!constant_time_code_eq("ABCD-2345", ""));
    }

    #[test]
    fn secure_store_sessions_dedupe_and_push_results_persist() {
        let dir = std::env::temp_dir().join(format!("t3pwa-test-{}", Uuid::new_v4()));
        {
            let mut store = SecureStore::open(&dir, false).unwrap();
            let token = store.issue_pwa_session().unwrap();
            assert!(store.verify_pwa_session(&token));
            assert!(!store.verify_pwa_session("wrong-token"));

            assert!(store.mark_dedupe_key("completion:t1:r1".into()).unwrap());
            assert!(!store.mark_dedupe_key("completion:t1:r1".into()).unwrap());

            let sub1 = store
                .upsert_subscription(
                    "https://web.push.apple.com/Q123".into(),
                    "p256dh-1".into(),
                    "auth".into(),
                    SubscriptionMode::Declarative,
                    SubscriptionChannel::All,
                    "iPhone".into(),
                    Some("https://a.example.com".into()),
                )
                .unwrap();
            let sub2 = store
                .upsert_subscription(
                    "https://web.push.apple.com/QDead".into(),
                    "p256dh-dead".into(),
                    "auth".into(),
                    SubscriptionMode::ServiceWorker,
                    SubscriptionChannel::All,
                    "Old iPad".into(),
                    Some("https://b.example.com".into()),
                )
                .unwrap();

            let mut outcomes = HashMap::new();
            outcomes.insert(sub1.id.clone(), Ok(()));
            // Stale key for sub1 must NOT prune sub1; exact (id, p256dh) for sub2 DOES prune sub2
            let pruned = store
                .apply_push_results(
                    &outcomes,
                    &[
                        (sub1.id.clone(), "p256dh-old".into()),
                        (sub2.id.clone(), "p256dh-dead".into()),
                    ],
                )
                .unwrap();
            assert_eq!(pruned, 1);

            let pub_list = store.public_subscriptions();
            assert_eq!(pub_list.len(), 1);
            assert_eq!(pub_list[0].id, sub1.id);
            assert_eq!(pub_list[0].endpoint_host, "web.push.apple.com");
            assert!(pub_list[0].last_success_at.is_some());
        }
        let mut store2 = SecureStore::open(&dir, false).unwrap();
        assert!(!store2.mark_dedupe_key("completion:t1:r1".into()).unwrap());
        assert_eq!(store2.subscriptions().len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_state_json_is_quarantined_once_without_duplicates() {
        let dir = std::env::temp_dir().join(format!("t3pwa-corrupt-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("state.json"), "{not valid json").unwrap();

        let store = SecureStore::open(&dir, false).unwrap();
        assert!(store.subscriptions().is_empty());
        assert!(!dir.join("state.json").exists(), "corrupt file should be moved out");

        let _store2 = SecureStore::open(&dir, false).unwrap();
        let corrupt_count = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt."))
            .count();
        assert_eq!(corrupt_count, 1, "reopening must not create duplicate quarantine files");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_state_json_with_missing_fields_and_unknown_mode_loads_cleanly() {
        let dir = std::env::temp_dir().join(format!("t3pwa-legacy-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("state.json"),
            r#"{
              "subscriptions": [{
                "id": "sub-legacy",
                "endpoint": "https://web.push.apple.com/QOld",
                "p256dh": "k",
                "auth": "a",
                "mode": "unknown-legacy-mode",
                "device_label": "Old iPhone",
                "created_at": "2026-11-28T00:00:00Z",
                "last_success_at": null,
                "last_error": null
              }]
            }"#,
        )
        .unwrap();

        let store = SecureStore::open(&dir, false).unwrap();
        assert_eq!(store.subscriptions().len(), 1);
        assert_eq!(store.subscriptions()[0].mode, SubscriptionMode::Declarative);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reload_t3_access_token_picks_up_external_cli_pairing() {
        let dir = std::env::temp_dir().join(format!("t3pwa-reload-{}", Uuid::new_v4()));
        let mut daemon_store = SecureStore::open(&dir, false).unwrap();
        assert!(daemon_store.get_t3_access_token().is_none());

        // Simulate separate `t3-pwa pair` process writing token to disk
        let mut cli_store = SecureStore::open(&dir, false).unwrap();
        cli_store
            .set_t3_access_token("new-cli-token".into(), Some(Utc::now()))
            .unwrap();

        let reloaded = daemon_store.reload_t3_access_token().unwrap();
        assert_eq!(reloaded.access_token, "new-cli-token");
        assert!(reloaded.expires_at.is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pruning_expired_overview_subscription_promotes_events_subscription_back_to_all() {
        let dir = std::env::temp_dir().join(format!("t3pwa-channel-{}", Uuid::new_v4()));
        let mut store = SecureStore::open(&dir, false).unwrap();
        let events_sub = store
            .upsert_subscription(
                "https://web.push.apple.com/events".into(),
                "k-events".into(),
                "a".into(),
                SubscriptionMode::Declarative,
                SubscriptionChannel::Events,
                "iPhone (declarative)".into(),
                Some("https://pwa.example.com".into()),
            )
            .unwrap();
        let overview_sub = store
            .upsert_subscription(
                "https://web.push.apple.com/overview".into(),
                "k-overview".into(),
                "a".into(),
                SubscriptionMode::ServiceWorker,
                SubscriptionChannel::Overview,
                "iPhone (overview)".into(),
                Some("https://pwa.example.com".into()),
            )
            .unwrap();

        let pruned = store
            .apply_push_results(
                &HashMap::new(),
                &[(overview_sub.id.clone(), "k-overview".into())],
            )
            .unwrap();
        assert_eq!(pruned, 1);
        assert_eq!(store.subscriptions().len(), 1);
        assert_eq!(store.subscriptions()[0].id, events_sub.id);
        assert_eq!(store.subscriptions()[0].channel, SubscriptionChannel::All);
        let _ = fs::remove_dir_all(&dir);
    }
}
