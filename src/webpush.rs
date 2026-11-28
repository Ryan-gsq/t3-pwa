use crate::config::{
    DEFAULT_PUSH_SUBJECT, format_root_navigate_url, format_thread_navigate_url,
};
use crate::domain::{Language, NotificationEvent, StoredSubscription, TaskCounts};
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes128Gcm, Nonce};
use anyhow::{Context, Result};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use futures_util::{StreamExt, stream};
use hkdf::Hkdf;
use p256::ecdh::diffie_hellman;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::HashMap;
use tracing::{info, warn};
use url::Url;

const MAX_CONCURRENT_PUSH_DELIVERIES: usize = 8;
const DEFAULT_PUSH_TTL_SECS: u32 = 3600;
const VAPID_JWT_TTL_SECS: i64 = 12 * 3600;
const DECLARATIVE_WEB_PUSH_MAGIC: u16 = 8030;
const APPLE_TOUCH_ICON_PATH: &str = "/apple-touch-icon.png";

/// WebKit / W3C Declarative Web Push envelope (RFC 8030 magic key = 8030).
/// Matches WebKit's `NotificationJSONParser.cpp`:
/// - `web_push: 8030` at top level
/// - `notification: { title, navigate, body?, tag?, icon?, silent?, lang?, dir?, data? }`
/// - `app_badge` at top level (integer >= 0; 0 clears Home Screen badge)
/// - `mutable` at top level (false => OS displays directly without waking Service Worker)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeclarativePushPayload {
    pub web_push: u16,
    pub notification: DeclarativeNotification,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_badge: Option<u64>,
    pub mutable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeclarativeNotification {
    pub title: String,
    pub navigate: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    pub silent: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

impl DeclarativePushPayload {
    #[allow(clippy::too_many_arguments)]
    fn build(
        public_origin: &str,
        lang: Language,
        title: String,
        body: String,
        navigate: String,
        tag: String,
        running_count: usize,
        silent: bool,
        data: serde_json::Value,
    ) -> Self {
        let origin = public_origin.trim_end_matches('/');
        Self {
            web_push: DECLARATIVE_WEB_PUSH_MAGIC,
            notification: DeclarativeNotification {
                title,
                navigate,
                body: Some(body),
                tag: Some(tag),
                icon: Some(format!("{origin}{APPLE_TOUCH_ICON_PATH}")),
                lang: Some(lang.bcp47().to_string()),
                dir: Some("auto".to_string()),
                silent,
                data: Some(data),
            },
            app_badge: Some(running_count as u64),
            mutable: false,
        }
    }

    pub fn from_event(
        event: &NotificationEvent,
        public_origin: &str,
        environment_id: Option<&str>,
        lang: Language,
    ) -> Self {
        let navigate = format_thread_navigate_url(public_origin, environment_id, &event.thread_id);
        let data = serde_json::json!({
            "threadId": event.thread_id,
            "environmentId": environment_id,
            "kind": event.kind,
            "runningCount": event.running_count,
            "navigate": navigate,
        });
        Self::build(
            public_origin,
            lang,
            event.title(lang).to_string(),
            event.body(),
            navigate,
            format!("t3-{}", event.thread_id),
            event.running_count,
            false,
            data,
        )
    }

    pub fn status_overview(
        public_origin: &str,
        counts: &TaskCounts,
        running_titles: &[String],
        lang: Language,
    ) -> Self {
        let navigate = format_root_navigate_url(public_origin);
        let (title, summary) = match lang {
            Language::Zh => {
                let title = if counts.running_count > 0 {
                    format!("{} 个任务运行中", counts.running_count)
                } else if counts.pending_attention_count > 0 {
                    format!("{} 个待审批/输入", counts.pending_attention_count)
                } else {
                    "当前无运行任务".to_string()
                };
                let summary = format!(
                    "运行中 {} · 待处理 {} · 失败 {}",
                    counts.running_count, counts.pending_attention_count, counts.failed_count
                );
                (title, summary)
            }
            Language::En => {
                let title = if counts.running_count > 0 {
                    format!("{} running", counts.running_count)
                } else if counts.pending_attention_count > 0 {
                    format!("{} awaiting input", counts.pending_attention_count)
                } else {
                    "No running tasks".to_string()
                };
                let summary = format!(
                    "Running {} · Attention {} · Failed {}",
                    counts.running_count, counts.pending_attention_count, counts.failed_count
                );
                (title, summary)
            }
        };

        let body = if running_titles.is_empty() {
            summary
        } else {
            let preview: Vec<String> = running_titles
                .iter()
                .take(2)
                .map(|t| t.chars().take(24).collect::<String>())
                .collect();
            match lang {
                Language::Zh => {
                    let suffix = if counts.running_count > preview.len() {
                        format!(" 等 {} 个", counts.running_count)
                    } else {
                        String::new()
                    };
                    format!("{summary}\n正在运行：{}{suffix}", preview.join("、"))
                }
                Language::En => {
                    let suffix = if counts.running_count > preview.len() {
                        format!(" +{} more", counts.running_count - preview.len())
                    } else {
                        String::new()
                    };
                    format!("{summary}\nRunning: {}{suffix}", preview.join(", "))
                }
            }
        };

        let data = serde_json::json!({
            "kind": "status_overview",
            "runningCount": counts.running_count,
            "pendingAttentionCount": counts.pending_attention_count,
            "failedCount": counts.failed_count,
            "navigate": navigate,
        });
        let mut payload = Self::build(
            public_origin,
            lang,
            title,
            body,
            navigate,
            "t3-status-overview".to_string(),
            counts.running_count,
            true,
            data,
        );
        // Let the service worker close the previous overview before WebKit displays this one.
        payload.mutable = true;
        payload
    }

    pub fn test_notification(public_origin: &str, running_count: usize, lang: Language) -> Self {
        let navigate = format_root_navigate_url(public_origin);
        let (title, body) = match lang {
            Language::Zh => (
                "T3 Code PWA 推送已就绪".to_string(),
                format!("来自 t3-pwa 的测试通知（当前运行任务数：{running_count}）"),
            ),
            Language::En => (
                "T3 Code PWA Push Ready".to_string(),
                format!("Test notification from t3-pwa (running tasks: {running_count})"),
            ),
        };
        let data = serde_json::json!({
            "kind": "test",
            "runningCount": running_count,
            "navigate": navigate,
        });
        Self::build(
            public_origin,
            lang,
            title,
            body,
            navigate,
            "t3-pwa-test".to_string(),
            running_count,
            false,
            data,
        )
    }

    pub fn validate(&self) -> Result<()> {
        if self.web_push != DECLARATIVE_WEB_PUSH_MAGIC {
            anyhow::bail!("web_push magic key must be {DECLARATIVE_WEB_PUSH_MAGIC}");
        }
        if self.notification.title.trim().is_empty() {
            anyhow::bail!("notification.title must be non-empty");
        }
        let parsed = Url::parse(&self.notification.navigate)
            .with_context(|| format!("invalid navigate URL: {}", self.notification.navigate))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            anyhow::bail!("notification.navigate must be http(s)");
        }
        Ok(())
    }
}

/// Validate subscriber Web Push cryptographic keys (`p256dh` 65-byte SEC1 point, `auth` 16-byte secret).
pub(crate) fn validate_subscription_keys(p256dh_b64: &str, auth_b64: &str) -> Result<()> {
    let ua_public_bytes = decode_b64_flexible(p256dh_b64).context("invalid p256dh base64")?;
    if ua_public_bytes.len() != 65 || ua_public_bytes[0] != 0x04 {
        anyhow::bail!("p256dh must be a 65-byte uncompressed P-256 public key");
    }
    PublicKey::from_sec1_bytes(&ua_public_bytes).context("invalid p256dh P-256 curve point")?;
    let auth_bytes = decode_b64_flexible(auth_b64).context("invalid auth base64")?;
    if auth_bytes.len() != 16 {
        anyhow::bail!("auth secret must be 16 bytes");
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct VapidKeyPair {
    secret: SecretKey,
    public_uncompressed: Vec<u8>,
}

impl VapidKeyPair {
    pub(crate) fn generate() -> Self {
        let secret = SecretKey::random(&mut rand::thread_rng());
        Self::from_secret(secret)
    }

    pub(crate) fn from_private_b64(b64: &str) -> Result<Self> {
        let raw = URL_SAFE_NO_PAD
            .decode(b64.trim())
            .context("invalid base64url VAPID private key")?;
        let secret =
            SecretKey::from_slice(&raw).context("invalid P-256 scalar for VAPID private key")?;
        Ok(Self::from_secret(secret))
    }

    fn from_secret(secret: SecretKey) -> Self {
        let public = secret.public_key();
        let point = public.to_encoded_point(false);
        Self {
            secret,
            public_uncompressed: point.as_bytes().to_vec(),
        }
    }

    pub(crate) fn private_b64(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.secret.to_bytes())
    }

    pub(crate) fn public_b64(&self) -> String {
        URL_SAFE_NO_PAD.encode(&self.public_uncompressed)
    }

    /// Build RFC 8292 `Authorization: vapid t=<jwt>, k=<pub>` header value for an endpoint URL.
    pub(crate) fn authorization_header(
        &self,
        endpoint: &str,
        subject: &str,
        ttl_secs: i64,
    ) -> Result<String> {
        let parsed = Url::parse(endpoint).context("invalid push endpoint URL")?;
        if !parsed.origin().is_tuple() {
            anyhow::bail!("push endpoint URL must have a valid scheme/host origin");
        }
        let aud = parsed.origin().ascii_serialization();
        let exp = Utc::now().timestamp() + ttl_secs.clamp(60, 43_200);
        let header_json = serde_json::json!({ "typ": "JWT", "alg": "ES256" });
        let claims_json = serde_json::json!({
            "aud": aud,
            "exp": exp,
            "sub": subject,
        });
        let header_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header_json)?);
        let claims_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims_json)?);
        let signing_input = format!("{header_b64}.{claims_b64}");

        let signing_key = SigningKey::from(&self.secret);
        let sig: Signature = signing_key.sign(signing_input.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
        let jwt = format!("{signing_input}.{sig_b64}");
        Ok(format!("vapid t={jwt}, k={}", self.public_b64()))
    }
}

/// Encrypt Web Push message payload according to RFC 8291 (`aes128gcm`) + RFC 8188.
pub fn encrypt_aes128gcm(
    ua_public_b64: &str,
    auth_secret_b64: &str,
    plaintext: &[u8],
) -> Result<Vec<u8>> {
    let ua_public_bytes = decode_b64_flexible(ua_public_b64).context("invalid p256dh key")?;
    let auth_secret = decode_b64_flexible(auth_secret_b64).context("invalid auth secret")?;
    let as_secret = SecretKey::random(&mut rand::thread_rng());
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    encrypt_aes128gcm_with_params(&ua_public_bytes, &auth_secret, plaintext, &as_secret, &salt)
}

pub(crate) fn encrypt_aes128gcm_with_params(
    ua_public_bytes: &[u8],
    auth_secret: &[u8],
    plaintext: &[u8],
    as_secret: &SecretKey,
    salt: &[u8; 16],
) -> Result<Vec<u8>> {
    if ua_public_bytes.len() != 65 || ua_public_bytes[0] != 0x04 {
        anyhow::bail!(
            "ua_public must be 65-byte uncompressed P-256 point (got {} bytes)",
            ua_public_bytes.len()
        );
    }
    if auth_secret.len() != 16 {
        anyhow::bail!(
            "auth_secret must be 16 bytes (got {} bytes)",
            auth_secret.len()
        );
    }
    if plaintext.len() > 3993 {
        anyhow::bail!("Web Push plaintext exceeds 3993-byte safe single-record limit");
    }

    let ua_public = PublicKey::from_sec1_bytes(ua_public_bytes)
        .context("failed to parse subscriber P-256 public key")?;
    let as_public_point = as_secret.public_key().to_encoded_point(false);
    let as_public_bytes = as_public_point.as_bytes();

    let shared = diffie_hellman(as_secret.to_nonzero_scalar(), ua_public.as_affine());
    let (cek, nonce_bytes) = derive_cek_and_nonce(
        auth_secret,
        &shared.raw_secret_bytes()[..],
        ua_public_bytes,
        as_public_bytes,
        salt,
    )?;

    // Plaintext with RFC 8188 final-record delimiter 0x02
    let mut padded = Vec::with_capacity(plaintext.len() + 1);
    padded.extend_from_slice(plaintext);
    padded.push(0x02);

    let cipher = Aes128Gcm::new_from_slice(&cek)
        .map_err(|_| anyhow::anyhow!("failed to initialize AES-128-GCM"))?;
    let ciphertext = cipher
        .encrypt(&Nonce::from(nonce_bytes), padded.as_slice())
        .map_err(|_| anyhow::anyhow!("AES-128-GCM encryption failed"))?;

    // RFC 8188 header: salt(16) || rs(4, BE=4096) || idlen(1=65) || as_public(65) || ciphertext
    let record_size: u32 = 4096;
    let mut body = Vec::with_capacity(16 + 4 + 1 + 65 + ciphertext.len());
    body.extend_from_slice(salt);
    body.extend_from_slice(&record_size.to_be_bytes());
    body.push(as_public_bytes.len() as u8);
    body.extend_from_slice(as_public_bytes);
    body.extend_from_slice(&ciphertext);
    Ok(body)
}

/// Decrypt an RFC 8291 (`aes128gcm`) single-record payload using the subscriber's private key.
pub fn decrypt_aes128gcm(
    ua_secret: &SecretKey,
    auth_secret: &[u8],
    body: &[u8],
) -> Result<Vec<u8>> {
    if body.len() < 21 {
        anyhow::bail!("aes128gcm body too short");
    }
    let salt = &body[0..16];
    let _rs = u32::from_be_bytes(body[16..20].try_into()?);
    let idlen = body[20] as usize;
    if idlen != 65 || body.len() < 21 + idlen {
        anyhow::bail!("invalid aes128gcm keyid header length: {idlen}");
    }
    let as_pub_bytes = &body[21..21 + idlen];
    let ciphertext = &body[21 + idlen..];

    let ua_pub_point = ua_secret.public_key().to_encoded_point(false);
    let ua_pub_bytes = ua_pub_point.as_bytes();
    let as_pub = PublicKey::from_sec1_bytes(as_pub_bytes)?;

    let shared = diffie_hellman(ua_secret.to_nonzero_scalar(), as_pub.as_affine());
    let (cek, nonce_bytes) = derive_cek_and_nonce(
        auth_secret,
        &shared.raw_secret_bytes()[..],
        ua_pub_bytes,
        as_pub_bytes,
        salt,
    )?;

    let cipher = Aes128Gcm::new_from_slice(&cek)
        .map_err(|_| anyhow::anyhow!("failed to initialize AES-128-GCM"))?;
    let mut plain = cipher
        .decrypt(&Nonce::from(nonce_bytes), ciphertext)
        .map_err(|_| anyhow::anyhow!("AES-128-GCM decryption failed"))?;

    while plain.last() == Some(&0x00) {
        plain.pop();
    }
    if plain.pop() != Some(0x02) {
        anyhow::bail!("missing RFC 8188 final-record 0x02 delimiter");
    }
    Ok(plain)
}

fn derive_cek_and_nonce(
    auth_secret: &[u8],
    ecdh_secret: &[u8],
    ua_public_bytes: &[u8],
    as_public_bytes: &[u8],
    salt: &[u8],
) -> Result<([u8; 16], [u8; 12])> {
    let hk_auth = Hkdf::<Sha256>::new(Some(auth_secret), ecdh_secret);
    let mut key_info = Vec::with_capacity(14 + ua_public_bytes.len() + as_public_bytes.len());
    key_info.extend_from_slice(b"WebPush: info\x00");
    key_info.extend_from_slice(ua_public_bytes);
    key_info.extend_from_slice(as_public_bytes);
    let mut ikm = [0u8; 32];
    hk_auth
        .expand(&key_info, &mut ikm)
        .map_err(|_| anyhow::anyhow!("HKDF expand failed for IKM"))?;

    let hk_prk = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let mut cek = [0u8; 16];
    hk_prk
        .expand(b"Content-Encoding: aes128gcm\x00", &mut cek)
        .map_err(|_| anyhow::anyhow!("HKDF expand failed for CEK"))?;

    let mut nonce_bytes = [0u8; 12];
    hk_prk
        .expand(b"Content-Encoding: nonce\x00", &mut nonce_bytes)
        .map_err(|_| anyhow::anyhow!("HKDF expand failed for nonce"))?;

    Ok((cek, nonce_bytes))
}

fn decode_b64_flexible(input: &str) -> Result<Vec<u8>> {
    let trimmed = input.trim().trim_end_matches('=');
    let normalized = trimmed.replace('+', "-").replace('/', "_");
    URL_SAFE_NO_PAD
        .decode(normalized)
        .context("base64url decode failed")
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PushDispatchReport {
    pub sent: usize,
    pub failed: usize,
    pub pruned: usize,
    pub errors: Vec<String>,
}

/// Pure result of delivering a push payload to a batch of subscriptions (state-free).
#[derive(Debug)]
pub(crate) struct PushBatchOutcome {
    pub sent: usize,
    pub failed: usize,
    pub errors: Vec<String>,
    pub outcomes: HashMap<String, std::result::Result<(), String>>,
    /// `(subscription_id, p256dh)` pairs for 404/410 expired subscriptions.
    pub dead_targets: Vec<(String, String)>,
}

pub(crate) struct PreparedPushRequest {
    pub endpoint: String,
    pub authorization: String,
    pub body: Vec<u8>,
    pub ttl: u32,
    pub urgency: &'static str,
    pub topic: Option<String>,
}

pub(crate) fn build_push_request(
    vapid: &VapidKeyPair,
    subject: &str,
    sub: &StoredSubscription,
    payload: &DeclarativePushPayload,
    ttl: u32,
    urgency: &'static str,
) -> Result<PreparedPushRequest> {
    payload.validate()?;
    let json_bytes = serde_json::to_vec(payload)?;
    let encrypted = encrypt_aes128gcm(&sub.p256dh, &sub.auth, &json_bytes)?;
    let authorization = vapid.authorization_header(&sub.endpoint, subject, VAPID_JWT_TTL_SECS)?;
    let topic = payload.notification.tag.as_ref().map(|t| {
        t.chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(32)
            .collect::<String>()
    });

    Ok(PreparedPushRequest {
        endpoint: sub.endpoint.clone(),
        authorization,
        body: encrypted,
        ttl,
        urgency,
        topic: topic.filter(|t| !t.is_empty()),
    })
}

enum SingleDelivery {
    Delivered {
        sub_id: String,
    },
    Expired {
        sub_id: String,
        p256dh: String,
        error: String,
    },
    Failed {
        sub_id: String,
        error: String,
    },
}

async fn deliver_one(
    vapid: &VapidKeyPair,
    subject: &str,
    http: &reqwest::Client,
    sub: &StoredSubscription,
    payload: &DeclarativePushPayload,
    urgency: &'static str,
) -> SingleDelivery {
    let prepared = match build_push_request(
        vapid,
        subject,
        sub,
        payload,
        DEFAULT_PUSH_TTL_SECS,
        urgency,
    ) {
        Ok(req) => req,
        Err(e) => {
            return SingleDelivery::Failed {
                sub_id: sub.id.clone(),
                error: format!("{}: {e}", sub.device_label),
            };
        }
    };

    let mut req = http
        .post(&prepared.endpoint)
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("TTL", prepared.ttl.to_string())
        .header("Urgency", prepared.urgency)
        .header("Authorization", &prepared.authorization)
        .body(prepared.body);

    if let Some(topic) = &prepared.topic {
        req = req.header("Topic", topic);
    }

    match req.send().await {
        Ok(resp) if resp.status().is_success() => {
            info!(
                sub_id = %sub.id,
                status = %resp.status(),
                "web push delivered"
            );
            SingleDelivery::Delivered {
                sub_id: sub.id.clone(),
            }
        }
        Ok(resp) => {
            let status = resp.status();
            let body_text = resp.text().await.unwrap_or_default();
            let msg = format!(
                "{}: HTTP {} {}",
                sub.device_label,
                status.as_u16(),
                body_text.chars().take(120).collect::<String>()
            );
            warn!(sub_id = %sub.id, %msg, "web push delivery rejected");
            if matches!(status.as_u16(), 404 | 410) {
                SingleDelivery::Expired {
                    sub_id: sub.id.clone(),
                    p256dh: sub.p256dh.clone(),
                    error: msg,
                }
            } else {
                SingleDelivery::Failed {
                    sub_id: sub.id.clone(),
                    error: msg,
                }
            }
        }
        Err(err) => {
            let msg = format!("{}: network error: {err}", sub.device_label);
            warn!(sub_id = %sub.id, %msg, "web push network error");
            SingleDelivery::Failed {
                sub_id: sub.id.clone(),
                error: msg,
            }
        }
    }
}

/// Deliver per-subscription Declarative Web Push payloads with bounded concurrency.
/// Each subscription builds its own payload using its auto-detected browser origin (falling back
/// to `fallback_origin` for legacy subscriptions), allowing multiple domains simultaneously.
/// Pure protocol/transport operation with zero dependency on `AppState` or persistence.
pub(crate) async fn deliver_to_subscriptions<F>(
    vapid: &VapidKeyPair,
    configured_subject: Option<&str>,
    fallback_origin: &str,
    http: &reqwest::Client,
    subscriptions: &[StoredSubscription],
    urgency: &'static str,
    build_payload: F,
) -> PushBatchOutcome
where
    F: Fn(&str) -> DeclarativePushPayload,
{
    if subscriptions.is_empty() {
        return PushBatchOutcome {
            sent: 0,
            failed: 0,
            errors: Vec::new(),
            outcomes: HashMap::new(),
            dead_targets: Vec::new(),
        };
    }

    let explicit_subject = configured_subject
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let mut futures = Vec::with_capacity(subscriptions.len());
    for sub in subscriptions {
        let origin = sub.origin.as_deref().unwrap_or(fallback_origin);
        let subject = explicit_subject.unwrap_or_else(|| {
            if origin.starts_with("https://") {
                origin
            } else {
                DEFAULT_PUSH_SUBJECT
            }
        });
        let payload = build_payload(origin);
        futures.push(async move {
            deliver_one(vapid, subject, http, sub, &payload, urgency).await
        });
    }
    let results: Vec<SingleDelivery> = stream::iter(futures)
        .buffer_unordered(MAX_CONCURRENT_PUSH_DELIVERIES)
        .collect()
        .await;

    let mut sent = 0usize;
    let mut failed = 0usize;
    let mut errors = Vec::new();
    let mut outcomes = HashMap::new();
    let mut dead_targets = Vec::new();

    for delivery in results {
        match delivery {
            SingleDelivery::Delivered { sub_id } => {
                sent += 1;
                outcomes.insert(sub_id, Ok(()));
            }
            SingleDelivery::Expired {
                sub_id,
                p256dh,
                error,
            } => {
                failed += 1;
                dead_targets.push((sub_id, p256dh));
                errors.push(error);
            }
            SingleDelivery::Failed { sub_id, error } => {
                failed += 1;
                outcomes.insert(sub_id, Err(error.clone()));
                errors.push(error);
            }
        }
    }

    PushBatchOutcome {
        sent,
        failed,
        errors,
        outcomes,
        dead_targets,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{NotificationKind, SubscriptionMode};

    #[test]
    fn rfc8291_appendix_a_exact_vector() {
        let ua_public = URL_SAFE_NO_PAD
            .decode("BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4")
            .unwrap();
        let auth_secret = URL_SAFE_NO_PAD.decode("BTBZMqHH6r4Tts7J_aSIgg").unwrap();
        let as_private = URL_SAFE_NO_PAD
            .decode("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw")
            .unwrap();
        let salt: [u8; 16] = URL_SAFE_NO_PAD
            .decode("DGv6ra1nlYgDCS1FRnbzlw")
            .unwrap()
            .try_into()
            .unwrap();
        let as_secret = SecretKey::from_slice(&as_private).unwrap();
        let plaintext = b"When I grow up, I want to be a watermelon";

        let encrypted = encrypt_aes128gcm_with_params(
            &ua_public,
            &auth_secret,
            plaintext,
            &as_secret,
            &salt,
        )
        .unwrap();

        let expected = URL_SAFE_NO_PAD
            .decode(
                "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27ml\
                 mlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPT\
                 pK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN",
            )
            .unwrap();
        assert_eq!(encrypted, expected);
    }

    #[test]
    fn declarative_push_payload_round_trip_vapid_and_oversized_error_truncation() {
        let vapid = VapidKeyPair::generate();
        let ua_secret = SecretKey::random(&mut rand::thread_rng());
        let ua_pub_b64 =
            URL_SAFE_NO_PAD.encode(ua_secret.public_key().to_encoded_point(false).as_bytes());
        let auth_bytes = [7u8; 16];
        let auth_b64 = URL_SAFE_NO_PAD.encode(auth_bytes);

        validate_subscription_keys(&ua_pub_b64, &auth_b64).unwrap();
        assert!(validate_subscription_keys("not-a-key", &auth_b64).is_err());
        assert!(validate_subscription_keys(&ua_pub_b64, "short").is_err());

        let sub = StoredSubscription {
            id: "sub-1".into(),
            endpoint: "https://web.push.apple.com:443/QTestEndpoint".into(),
            p256dh: ua_pub_b64,
            auth: auth_b64,
            mode: SubscriptionMode::Declarative,
            channel: crate::domain::SubscriptionChannel::All,
            device_label: "iPhone".into(),
            origin: Some("https://pwa.example.com".into()),
            created_at: Utc::now(),
            last_success_at: None,
            last_error: None,
        };

        // Even a 10KB CJK stack trace must encrypt cleanly under RFC 8291's 3993-byte limit
        let event = NotificationEvent {
            dedupe_key: "failed:thr-1:run-9".into(),
            kind: NotificationKind::Failed,
            thread_id: "thr-1".into(),
            thread_title: "Implement Rust reverse proxy".into(),
            detail: Some("堆栈报错信息".repeat(1500)),
            running_count: 2,
        };
        let payload = DeclarativePushPayload::from_event(
            &event,
            "https://pwa.example.com",
            Some("81c02ac6-7523-4125-824d-f289290cc0f2"),
            Language::Zh,
        );

        let prepared = build_push_request(
            &vapid,
            "https://pwa.example.com",
            &sub,
            &payload,
            3600,
            "high",
        )
        .unwrap();

        assert!(prepared.authorization.starts_with("vapid t="));
        assert!(prepared
            .authorization
            .contains(&format!(", k={}", vapid.public_b64())));

        let jwt = prepared
            .authorization
            .strip_prefix("vapid t=")
            .unwrap()
            .split(',')
            .next()
            .unwrap();
        let claims_b64 = jwt.split('.').nth(1).unwrap();
        let claims_json: serde_json::Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(claims_b64).unwrap()).unwrap();
        assert_eq!(claims_json["aud"], "https://web.push.apple.com");

        let decrypted = decrypt_aes128gcm(&ua_secret, &auth_bytes, &prepared.body).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&decrypted).unwrap();
        assert_eq!(parsed["web_push"], 8030);
        assert_eq!(parsed["app_badge"], 2);
        assert_eq!(parsed["mutable"], false);
        assert_eq!(
            parsed["notification"]["navigate"],
            "https://pwa.example.com/81c02ac6-7523-4125-824d-f289290cc0f2/thr-1"
        );
        assert_eq!(parsed["notification"]["title"], "任务失败");
    }
}
