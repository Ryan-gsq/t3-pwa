use crate::domain::ThreadShell;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use tracing::warn;

/// Outgoing Effect RPC JSON request frame.
#[derive(Debug, Serialize)]
pub(crate) struct RpcRequest<'a> {
    #[serde(rename = "_tag")]
    tag_marker: &'static str,
    id: &'a str,
    tag: &'a str,
    payload: serde_json::Value,
    headers: [(); 0],
}

impl<'a> RpcRequest<'a> {
    pub(crate) fn new(id: &'a str, tag: &'a str, payload: serde_json::Value) -> Self {
        Self {
            tag_marker: "Request",
            id,
            tag,
            payload,
            headers: [],
        }
    }

    pub(crate) fn to_json_string(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }
}

/// Outgoing Effect RPC control frame (`Ping`, `Pong`, `Ack`).
#[derive(Debug, Serialize)]
#[serde(tag = "_tag")]
pub(crate) enum RpcControl<'a> {
    Ping,
    Pong,
    Ack {
        #[serde(rename = "requestId")]
        request_id: &'a str,
    },
}

impl<'a> RpcControl<'a> {
    pub(crate) fn to_json_string(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }
}

/// Parsed incoming Effect RPC wire frame.
#[derive(Debug)]
pub(crate) enum RpcFrame {
    Ping,
    Pong,
    Chunk {
        request_id: Option<String>,
        values: Vec<serde_json::Value>,
    },
    Exit {
        request_id: Option<String>,
        exit: serde_json::Value,
    },
    ProtocolError {
        raw: serde_json::Value,
    },
    Unknown {
        tag: String,
    },
}

fn extract_request_id(frame: &serde_json::Value) -> Option<String> {
    frame.get("requestId").and_then(|v| {
        v.as_str()
            .map(str::to_string)
            .or_else(|| v.as_u64().map(|n| n.to_string()))
    })
}

/// Parse one WebSocket text message into one or more Effect RPC frames.
/// Handles both single JSON object frames and batched JSON array frames.
pub(crate) fn parse_rpc_frames(text: &str) -> Result<Vec<RpcFrame>> {
    let parsed: serde_json::Value = serde_json::from_str(text)?;
    let raw_frames: Vec<serde_json::Value> = match parsed {
        serde_json::Value::Array(arr) => arr,
        other => vec![other],
    };

    let mut out = Vec::with_capacity(raw_frames.len());
    for frame in raw_frames {
        let tag = frame
            .get("_tag")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let mapped = match tag.as_str() {
            "Ping" => RpcFrame::Ping,
            "Pong" => RpcFrame::Pong,
            "Chunk" => {
                let request_id = extract_request_id(&frame);
                let values = frame
                    .get("values")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                RpcFrame::Chunk { request_id, values }
            }
            "Exit" => RpcFrame::Exit {
                request_id: extract_request_id(&frame),
                exit: frame.get("exit").cloned().unwrap_or_default(),
            },
            "Defect" | "ClientProtocolError" => RpcFrame::ProtocolError { raw: frame },
            _ => RpcFrame::Unknown { tag },
        };
        out.push(mapped);
    }
    Ok(out)
}

/// Typed representation of a single item from `orchestration.subscribeShell`.
#[derive(Debug)]
pub(crate) enum ShellStreamItem {
    Snapshot {
        sequence: Option<u64>,
        threads: Vec<ThreadShell>,
        is_enrichment_only: bool,
    },
    Synchronized,
    SnapshotRequired,
    ThreadUpdated {
        sequence: Option<u64>,
        location: String,
        thread: Box<ThreadShell>,
    },
    ThreadRemoved {
        sequence: Option<u64>,
        thread_id: String,
    },
    ProjectEvent {
        sequence: Option<u64>,
    },
    Other,
}

impl ShellStreamItem {
    pub(crate) fn parse(item: &serde_json::Value) -> Self {
        let kind = item.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        match kind {
            "snapshot" => {
                let Some(snapshot) = item.get("snapshot") else {
                    return Self::Other;
                };
                let sequence = snapshot.get("snapshotSequence").and_then(|v| v.as_u64());
                // Parse thread entries individually so one malformed entry never drops the whole snapshot.
                let mut threads = Vec::new();
                if let Some(arr) = snapshot.get("threads").and_then(|v| v.as_array()) {
                    for raw_thread in arr {
                        match serde_json::from_value::<ThreadShell>(raw_thread.clone()) {
                            Ok(t) => threads.push(t),
                            Err(err) => {
                                warn!(error = %err, "skipping malformed thread entry in shell snapshot");
                            }
                        }
                    }
                }
                let is_enrichment_only = threads.is_empty()
                    && item
                        .get("resolvedRepositoryIdentityRoots")
                        .and_then(|v| v.as_array())
                        .is_some_and(|arr| !arr.is_empty());
                Self::Snapshot {
                    sequence,
                    threads,
                    is_enrichment_only,
                }
            }
            "synchronized" => Self::Synchronized,
            "snapshot-required" => Self::SnapshotRequired,
            "thread.updated" => {
                let sequence = item.get("sequence").and_then(|v| v.as_u64());
                let location = item
                    .get("location")
                    .and_then(|v| v.as_str())
                    .unwrap_or("active")
                    .to_string();
                let Some(thread) = item
                    .get("thread")
                    .and_then(|v| serde_json::from_value::<ThreadShell>(v.clone()).ok())
                else {
                    return Self::Other;
                };
                Self::ThreadUpdated {
                    sequence,
                    location,
                    thread: Box::new(thread),
                }
            }
            "thread.removed" => {
                let sequence = item.get("sequence").and_then(|v| v.as_u64());
                let Some(thread_id) = item.get("threadId").and_then(|v| v.as_str()) else {
                    return Self::Other;
                };
                Self::ThreadRemoved {
                    sequence,
                    thread_id: thread_id.to_string(),
                }
            }
            "project.updated" | "project.removed" => Self::ProjectEvent {
                sequence: item.get("sequence").and_then(|v| v.as_u64()),
            },
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthAccessEvent {
    #[serde(rename = "type")]
    event_type: String,
    #[serde(default)]
    payload: Option<AuthAccessPayload>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthAccessPayload {
    #[serde(default)]
    client_sessions: Vec<AuthClientSession>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthClientSession {
    session_id: String,
    #[serde(default)]
    current: bool,
    #[serde(default)]
    client: Option<AuthClientInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthClientInfo {
    #[serde(default)]
    label: Option<String>,
}

/// Extract non-current session IDs matching any of `target_labels` from a `subscribeAuthAccess`
/// chunk's `values` array. Returns `Some(ids)` once a `snapshot` event is found.
pub(super) fn extract_stale_sessions_from_chunk(
    values: &[serde_json::Value],
    target_labels: &[&str],
) -> Option<Vec<String>> {
    for raw in values {
        let Ok(ev) = serde_json::from_value::<AuthAccessEvent>(raw.clone()) else {
            continue;
        };
        if ev.event_type != "snapshot" {
            continue;
        }
        let mut stale = Vec::new();
        if let Some(payload) = ev.payload {
            for sess in payload.client_sessions {
                let label = sess
                    .client
                    .as_ref()
                    .and_then(|c| c.label.as_deref())
                    .unwrap_or("");
                if !sess.current && target_labels.contains(&label) {
                    stale.push(sess.session_id);
                }
            }
        }
        return Some(stale);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rpc_frames_handles_batched_array_and_exit_request_id() {
        let batched = r#"[
            {"_tag":"Ping"},
            {"_tag":"Chunk","requestId":42,"values":[{"kind":"synchronized"}]},
            {"_tag":"Exit","requestId":"1","exit":{"_tag":"Success"}}
        ]"#;
        let frames = parse_rpc_frames(batched).unwrap();
        assert_eq!(frames.len(), 3);
        assert!(matches!(frames[0], RpcFrame::Ping));
        match &frames[1] {
            RpcFrame::Chunk { request_id, values } => {
                assert_eq!(request_id.as_deref(), Some("42"));
                assert_eq!(values.len(), 1);
                assert!(matches!(
                    ShellStreamItem::parse(&values[0]),
                    ShellStreamItem::Synchronized
                ));
            }
            other => panic!("unexpected frame: {other:?}"),
        }
        match &frames[2] {
            RpcFrame::Exit { request_id, .. } => assert_eq!(request_id.as_deref(), Some("1")),
            other => panic!("unexpected frame: {other:?}"),
        }
    }

    #[test]
    fn snapshot_parser_skips_single_malformed_thread_without_dropping_valid_threads() {
        let raw = serde_json::json!({
            "kind": "snapshot",
            "snapshot": {
                "snapshotSequence": 55,
                "threads": [
                    { "id": "good-1", "title": "Valid", "status": "running" },
                    { "bad_entry_missing_id": true },
                    { "id": "good-2", "title": "Also valid", "status": "idle" }
                ]
            }
        });
        match ShellStreamItem::parse(&raw) {
            ShellStreamItem::Snapshot {
                sequence, threads, ..
            } => {
                assert_eq!(sequence, Some(55));
                assert_eq!(threads.len(), 2);
                assert_eq!(threads[0].id, "good-1");
                assert_eq!(threads[1].id, "good-2");
            }
            other => panic!("unexpected item: {other:?}"),
        }
    }

    #[test]
    fn extract_stale_sessions_filters_current_and_unrelated_clients() {
        let values = vec![serde_json::json!({
            "type": "snapshot",
            "payload": {
                "clientSessions": [
                    { "sessionId": "curr", "current": true, "client": { "label": "t3-pwa" } },
                    { "sessionId": "old-1", "current": false, "client": { "label": "t3-pwa" } },
                    { "sessionId": "old-web", "current": false, "client": { "label": "t3-pwa-web" } },
                    { "sessionId": "iphone", "current": false, "client": { "label": "iPhone Safari" } }
                ]
            }
        })];
        let stale =
            extract_stale_sessions_from_chunk(&values, &["t3-pwa", "t3-pwa-web"]).unwrap();
        assert_eq!(stale, vec!["old-1", "old-web"]);
    }
}
