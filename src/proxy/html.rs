use super::forward::{
    connection_nominated_headers, is_websocket_upgrade, should_strip_hop_by_hop,
};
use super::json_error;
use crate::config::{ROUTE_IOS_ADAPT, ROUTE_PWA_PUSH};
use axum::body::Body;
use axum::http::header;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::Response;
use brotli::Decompressor;
use bytes::Bytes;
use flate2::read::{DeflateDecoder, GzDecoder};
use std::collections::HashSet;
use std::io::Read;
use std::sync::OnceLock;
use tracing::{debug, warn};

const MAX_HTML_BUFFER_BYTES: usize = 4 * 1024 * 1024;

fn injection_snippet() -> &'static str {
    static SNIPPET: OnceLock<String> = OnceLock::new();
    SNIPPET
        .get_or_init(|| {
            format!(
                r#"<script defer src="{ROUTE_IOS_ADAPT}"></script><script defer src="{ROUTE_PWA_PUSH}"></script>"#
            )
        })
        .as_str()
}

pub(super) fn is_html_injection_eligible_request(
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
) -> bool {
    if method != Method::GET {
        return false;
    }
    if is_websocket_upgrade(headers) {
        return false;
    }
    let path = uri.path();
    if path == "/ws"
        || path.starts_with("/ws/")
        || path.starts_with("/api/")
        || path.starts_with("/oauth/")
        || path.starts_with("/assets/")
        || path.starts_with("/_t3pwa/")
        || path.starts_with("/.well-known/")
    {
        return false;
    }
    if let Some(dest) = headers.get("sec-fetch-dest").and_then(|v| v.to_str().ok())
        && !dest.eq_ignore_ascii_case("document")
    {
        return false;
    }
    if let Some(accept) = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok())
        && accept.contains("text/event-stream")
    {
        return false;
    }
    true
}

pub(super) fn is_html_content_type(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| {
            ct.split(';')
                .next()
                .map(str::trim)
                .is_some_and(|mime| mime.eq_ignore_ascii_case("text/html"))
        })
}

pub(super) async fn handle_html_injection_response(
    status: StatusCode,
    resp_headers: HeaderMap,
    mut upstream_resp: reqwest::Response,
) -> Response {
    let mut raw = Vec::new();
    while let Some(chunk_res) = upstream_resp.chunk().await.transpose() {
        match chunk_res {
            Ok(chunk) => {
                if raw.len() + chunk.len() > MAX_HTML_BUFFER_BYTES {
                    return json_error(StatusCode::BAD_GATEWAY, "HTML response too large");
                }
                raw.extend_from_slice(&chunk);
            }
            Err(err) => {
                return json_error(
                    StatusCode::BAD_GATEWAY,
                    format!("upstream read error: {err}"),
                );
            }
        }
    }

    let encoding = resp_headers
        .get(header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    let decoded_bytes = match decompress_if_needed(&raw, &encoding) {
        Ok(b) => b,
        Err(err) => {
            warn!(error = %err, %encoding, "failed to decompress HTML; returning original bytes");
            return passthrough_buffered(status, &resp_headers, Bytes::from(raw));
        }
    };

    let Ok(html_text) = String::from_utf8(decoded_bytes) else {
        debug!("HTML response not valid UTF-8; returning original bytes");
        return passthrough_buffered(status, &resp_headers, Bytes::from(raw));
    };

    let Some(injected_html) = inject_t3pwa_scripts(&html_text) else {
        debug!(
            "response had text/html Content-Type but was not a full HTML document; skipping injection"
        );
        return passthrough_buffered(status, &resp_headers, Bytes::from(raw));
    };

    let injected_bytes = Bytes::from(injected_html.into_bytes());
    let resp_nominated = connection_nominated_headers(&resp_headers);
    let mut builder = Response::builder().status(status);

    for (name, value) in &resp_headers {
        if should_strip_hop_by_hop(name, &resp_nominated)
            || name == header::CONTENT_LENGTH
            || name == header::CONTENT_ENCODING
            || name == header::ETAG
        {
            continue;
        }
        if name == header::CONTENT_SECURITY_POLICY
            && let Ok(csp) = value.to_str()
        {
            let adjusted = adjust_csp_for_same_origin_scripts(csp);
            builder = builder.header(name, adjusted);
            continue;
        }
        builder = builder.header(name, value);
    }

    if !resp_headers.contains_key(header::CACHE_CONTROL) {
        builder = builder.header(header::CACHE_CONTROL, "no-cache");
    }
    builder = builder.header(header::CONTENT_LENGTH, injected_bytes.len().to_string());

    builder
        .body(Body::from(injected_bytes))
        .unwrap_or_else(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

fn passthrough_buffered(status: StatusCode, headers: &HeaderMap, body: Bytes) -> Response {
    let resp_nominated = connection_nominated_headers(headers);
    let mut builder = Response::builder().status(status);
    for (name, value) in headers {
        if should_strip_hop_by_hop(name, &resp_nominated) || name == header::CONTENT_LENGTH {
            continue;
        }
        builder = builder.header(name, value);
    }
    builder = builder.header(header::CONTENT_LENGTH, body.len().to_string());
    builder
        .body(Body::from(body))
        .unwrap_or_else(|e| json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

fn read_bounded<R: Read>(reader: R, max_bytes: usize) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    reader
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut out)?;
    if out.len() > max_bytes {
        anyhow::bail!("decompressed HTML exceeds {max_bytes}-byte buffer limit");
    }
    Ok(out)
}

fn decompress_if_needed(raw: &[u8], content_encoding: &str) -> anyhow::Result<Vec<u8>> {
    match content_encoding {
        "" | "identity" => {
            if raw.len() > MAX_HTML_BUFFER_BYTES {
                anyhow::bail!("HTML exceeds {MAX_HTML_BUFFER_BYTES}-byte buffer limit");
            }
            Ok(raw.to_vec())
        }
        "gzip" | "x-gzip" => read_bounded(GzDecoder::new(raw), MAX_HTML_BUFFER_BYTES),
        "deflate" => read_bounded(DeflateDecoder::new(raw), MAX_HTML_BUFFER_BYTES),
        "br" => read_bounded(Decompressor::new(raw, 4096), MAX_HTML_BUFFER_BYTES),
        other => anyhow::bail!("unsupported Content-Encoding: {other}"),
    }
}

/// Inject external same-origin scripts into a genuine HTML document before `</body>` (or `</head>`).
/// Returns `None` if the body is not a full HTML document.
fn inject_t3pwa_scripts(html: &str) -> Option<String> {
    if html.contains(ROUTE_IOS_ADAPT) {
        return Some(html.to_string());
    }
    let lower = html.to_ascii_lowercase();
    if !(lower.contains("<!doctype html") || lower.contains("<html")) {
        return None;
    }

    let snippet = injection_snippet();
    if let Some(idx) = lower.rfind("</body>") {
        let mut out = String::with_capacity(html.len() + snippet.len());
        out.push_str(&html[..idx]);
        out.push_str(snippet);
        out.push_str(&html[idx..]);
        return Some(out);
    }
    if let Some(idx) = lower.rfind("</head>") {
        let mut out = String::with_capacity(html.len() + snippet.len());
        out.push_str(&html[..idx]);
        out.push_str(snippet);
        out.push_str(&html[idx..]);
        return Some(out);
    }
    None
}

/// Surgically preserve upstream CSP while ensuring same-origin `'self'` is permitted for our
/// external scripts/workers/API calls if the upstream explicitly restricted those directives
/// (directly or via `default-src`) without `'self'`.
/// Never strips `frame-ancestors` or removes CSP globally.
fn adjust_csp_for_same_origin_scripts(csp: &str) -> String {
    let mut directives: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut default_src_restricts_self = false;

    for raw_dir in csp.split(';') {
        let trimmed = raw_dir.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(name) = parts.next() else {
            continue;
        };
        let values: Vec<&str> = parts.collect();
        let lower_name = name.to_ascii_lowercase();
        seen.insert(lower_name.clone());

        if lower_name == "default-src" && !values.iter().any(|v| v.eq_ignore_ascii_case("'self'")) {
            default_src_restricts_self = true;
            directives.push(trimmed.to_string());
            continue;
        }

        let needs_self = matches!(
            lower_name.as_str(),
            "script-src" | "script-src-elem" | "connect-src" | "worker-src"
        );
        if needs_self && !values.iter().any(|v| v.eq_ignore_ascii_case("'self'")) {
            let filtered: Vec<&str> = values
                .into_iter()
                .filter(|v| !v.eq_ignore_ascii_case("'none'"))
                .collect();
            if filtered.is_empty() {
                directives.push(format!("{name} 'self'"));
            } else {
                directives.push(format!("{name} 'self' {}", filtered.join(" ")));
            }
        } else {
            directives.push(trimmed.to_string());
        }
    }

    if default_src_restricts_self {
        for fallback_dir in ["script-src", "connect-src", "worker-src"] {
            if !seen.contains(fallback_dir) {
                directives.push(format!("{fallback_dir} 'self'"));
            }
        }
    }

    directives.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::header::HeaderValue;
    use flate2::Compression;
    use flate2::write::{DeflateEncoder, GzEncoder};
    use std::io::Write;

    #[test]
    fn injects_only_genuine_html_documents_and_preserves_utf8() {
        let doc = "<!doctype html><html><head></head><body><div id=\"root\">你好世界 🚀</div></body></html>";
        let injected = inject_t3pwa_scripts(doc).unwrap();
        assert!(injected.contains(r#"<script defer src="/_t3pwa/ios-adapt.js"></script>"#));
        assert!(injected.contains(r#"<script defer src="/_t3pwa/pwa-push.js"></script>"#));
        assert!(injected.contains("你好世界 🚀"));
        assert!(injected.ends_with("</body></html>"));

        assert_eq!(inject_t3pwa_scripts(&injected).unwrap(), injected);
        assert!(inject_t3pwa_scripts(r#"{"ok":true}"#).is_none());
        assert!(inject_t3pwa_scripts("<div>fragment</div>").is_none());
    }

    #[test]
    fn eligibility_blocks_ws_api_assets_and_non_document_fetch() {
        let mut h = HeaderMap::new();
        assert!(is_html_injection_eligible_request(
            &Method::GET,
            &"/".parse().unwrap(),
            &h
        ));
        assert!(is_html_injection_eligible_request(
            &Method::GET,
            &"/81c02ac6/thread-123".parse().unwrap(),
            &h
        ));
        assert!(!is_html_injection_eligible_request(
            &Method::GET,
            &"/ws?orchestrationProtocol=2".parse().unwrap(),
            &h
        ));
        assert!(!is_html_injection_eligible_request(
            &Method::GET,
            &"/api/auth/session".parse().unwrap(),
            &h
        ));
        assert!(!is_html_injection_eligible_request(
            &Method::POST,
            &"/".parse().unwrap(),
            &h
        ));

        h.insert("sec-fetch-dest", HeaderValue::from_static("empty"));
        assert!(!is_html_injection_eligible_request(
            &Method::GET,
            &"/".parse().unwrap(),
            &h
        ));
    }

    #[test]
    fn csp_preserves_frame_ancestors_and_handles_default_src_fallback() {
        assert_eq!(
            adjust_csp_for_same_origin_scripts("frame-ancestors 'none'"),
            "frame-ancestors 'none'"
        );
        assert_eq!(
            adjust_csp_for_same_origin_scripts(
                "frame-ancestors 'none'; script-src https://cdn.example.com"
            ),
            "frame-ancestors 'none'; script-src 'self' https://cdn.example.com"
        );
        assert_eq!(
            adjust_csp_for_same_origin_scripts(
                "frame-ancestors 'none'; script-src 'self' https://cdn.example.com"
            ),
            "frame-ancestors 'none'; script-src 'self' https://cdn.example.com"
        );
        assert_eq!(
            adjust_csp_for_same_origin_scripts("default-src 'none'; frame-ancestors 'none'"),
            "default-src 'none'; frame-ancestors 'none'; script-src 'self'; connect-src 'self'; worker-src 'self'"
        );
    }

    #[test]
    fn decompresses_gzip_deflate_brotli_and_rejects_decompression_bombs() {
        let src = b"<!doctype html><html><body>hi</body></html>";

        let mut gz_enc = GzEncoder::new(Vec::new(), Compression::default());
        gz_enc.write_all(src).unwrap();
        let gz = gz_enc.finish().unwrap();
        assert_eq!(decompress_if_needed(&gz, "gzip").unwrap(), src);

        let mut def_enc = DeflateEncoder::new(Vec::new(), Compression::default());
        def_enc.write_all(src).unwrap();
        let def = def_enc.finish().unwrap();
        assert_eq!(decompress_if_needed(&def, "deflate").unwrap(), src);

        let mut br_out = Vec::new();
        {
            let mut br_enc = brotli::CompressorWriter::new(&mut br_out, 4096, 4, 20);
            br_enc.write_all(src).unwrap();
        }
        assert_eq!(decompress_if_needed(&br_out, "br").unwrap(), src);
        assert!(decompress_if_needed(src, "zstd").is_err());

        // >4 MiB zeros gzipped to a tiny payload must be rejected cleanly without OOM
        let bomb_raw = vec![b'a'; MAX_HTML_BUFFER_BYTES + 1024];
        let mut bomb_enc = GzEncoder::new(Vec::new(), Compression::best());
        bomb_enc.write_all(&bomb_raw).unwrap();
        let bomb_gz = bomb_enc.finish().unwrap();
        assert!(bomb_gz.len() < 16_384);
        assert!(decompress_if_needed(&bomb_gz, "gzip").is_err());
    }
}
