use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()));
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Remove `//` comments, nested `/* ... */` comments, string/raw-string/byte-string literals,
/// and `#[cfg(test)]` items (using balanced-brace scanning) so boundary checks inspect pure
/// production Rust tokens without URL/comment/test false positives or bypasses.
fn production_tokens(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut cleaned = String::with_capacity(len);
    let mut i = 0;

    while i < len {
        // Line comment `//...`
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            cleaned.push('\n');
            continue;
        }

        // Nested block comment `/* ... */`
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            let mut depth = 1usize;
            while i < len && depth > 0 {
                if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            cleaned.push(' ');
            continue;
        }

        // Raw string literal `r"..."`, `r#"..."#`, `br#"..."#`
        let is_raw_start = (bytes[i] == b'r'
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')))
            || (bytes[i] == b'b'
                && i + 1 < len
                && bytes[i + 1] == b'r'
                && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')));
        if is_raw_start {
            let mut j = if bytes[i] == b'b' { i + 2 } else { i + 1 };
            let mut hashes = 0usize;
            while j < len && bytes[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < len && bytes[j] == b'"' {
                j += 1;
                while j < len {
                    if bytes[j] == b'"' {
                        let mut k = j + 1;
                        let mut matched = 0usize;
                        while k < len && matched < hashes && bytes[k] == b'#' {
                            matched += 1;
                            k += 1;
                        }
                        if matched == hashes {
                            j = k;
                            break;
                        }
                    }
                    j += 1;
                }
                cleaned.push_str("\"\"");
                i = j;
                continue;
            }
        }

        // Normal string literal `"..."`
        if bytes[i] == b'"' {
            i += 1;
            while i < len {
                if bytes[i] == b'\\' {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            cleaned.push_str("\"\"");
            continue;
        }

        // Char literal `'x'` or `'\n'` (avoid treating lifetimes `'a` as char literals)
        if bytes[i] == b'\'' {
            if i + 2 < len && bytes[i + 1] != b'\\' && bytes[i + 2] == b'\'' {
                i += 3;
                cleaned.push_str("''");
                continue;
            }
            if i + 3 < len && bytes[i + 1] == b'\\' {
                let mut j = i + 2;
                while j < len && bytes[j] != b'\'' && bytes[j] != b'\n' {
                    j += 1;
                }
                if j < len && bytes[j] == b'\'' {
                    i = j + 1;
                    cleaned.push_str("''");
                    continue;
                }
            }
        }

        cleaned.push(bytes[i] as char);
        i += 1;
    }

    strip_cfg_test_items(&cleaned)
}

fn strip_cfg_test_items(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut rest = code;
    while let Some(pos) = rest.find("#[cfg(test)]") {
        out.push_str(&rest[..pos]);
        let after_attr = &rest[pos + "#[cfg(test)]".len()..];
        // Skip the annotated item (up to matching `{ ... }` block or `;`)
        let bytes = after_attr.as_bytes();
        let mut i = 0;
        let mut depth = 0usize;
        let mut seen_brace = false;
        while i < bytes.len() {
            match bytes[i] {
                b'{' => {
                    depth += 1;
                    seen_brace = true;
                }
                b'}' if seen_brace => {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                }
                b';' if !seen_brace => {
                    i += 1;
                    break;
                }
                _ => {}
            }
            i += 1;
        }
        rest = &after_attr[i..];
    }
    out.push_str(rest);
    out
}

fn top_level_module(rel_path: &Path) -> String {
    let first = rel_path
        .components()
        .next()
        .expect("relative path under src/")
        .as_os_str()
        .to_string_lossy()
        .to_string();
    first.strip_suffix(".rs").unwrap_or(&first).to_string()
}

fn extract_ident(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    let mut end = start;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }
    if end > start {
        Some((
            String::from_utf8_lossy(&bytes[start..end]).into_owned(),
            end,
        ))
    } else {
        None
    }
}

/// Extract referenced top-level internal module names across `crate::`, `crate::{...}`,
/// `t3_pwa::`, `t3_pwa::{...}`, and `super::super::` (from nested submodules).
fn extract_internal_module_refs(code: &str, rel_path: &Path) -> BTreeSet<String> {
    let mut refs = BTreeSet::new();
    let bytes = code.as_bytes();
    let is_nested = rel_path.components().count() > 1;

    let mut prefixes: Vec<&[u8]> = vec![b"crate::", b"t3_pwa::"];
    if is_nested {
        prefixes.push(b"super::super::");
    }

    for prefix in prefixes {
        let mut i = 0;
        while i + prefix.len() <= bytes.len() {
            let boundary_ok =
                i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            if boundary_ok && &bytes[i..i + prefix.len()] == prefix {
                let mut pos = i + prefix.len();
                while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                    pos += 1;
                }
                if pos < bytes.len() && bytes[pos] == b'{' {
                    // Parse top-level entries inside `{ mod_a, mod_b::foo, mod_c::{x, y} }`
                    pos += 1;
                    let mut brace_depth = 1usize;
                    let mut expecting_item = true;
                    while pos < bytes.len() && brace_depth > 0 {
                        match bytes[pos] {
                            b'{' => {
                                brace_depth += 1;
                                pos += 1;
                            }
                            b'}' => {
                                brace_depth -= 1;
                                pos += 1;
                            }
                            b',' if brace_depth == 1 => {
                                expecting_item = true;
                                pos += 1;
                            }
                            b if b.is_ascii_whitespace() => {
                                pos += 1;
                            }
                            _ if brace_depth == 1 && expecting_item => {
                                if let Some((ident, next)) = extract_ident(bytes, pos) {
                                    refs.insert(ident);
                                    expecting_item = false;
                                    pos = next;
                                } else {
                                    pos += 1;
                                }
                            }
                            _ => {
                                pos += 1;
                            }
                        }
                    }
                    i = pos;
                } else if let Some((ident, next)) = extract_ident(bytes, pos) {
                    refs.insert(ident);
                    i = next;
                } else {
                    i += prefix.len();
                }
            } else {
                i += 1;
            }
        }
    }
    refs
}

fn module_layer(module: &str) -> Option<u8> {
    match module {
        "config" | "domain" => Some(0),
        "storage" | "webpush" | "t3" => Some(1),
        "state" => Some(2),
        "listener" | "proxy" | "menubar" => Some(3),
        "main" | "lib" => None,
        other => panic!(
            "unregistered top-level module `src/{other}` — add it to the layer architecture table in tests/architecture.rs and docs/architecture/OVERVIEW.md"
        ),
    }
}

#[test]
fn module_dependencies_form_strict_downward_dag_with_zero_peer_edges() {
    let src_dir = repo_root().join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);
    files.sort();

    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for file in &files {
        let rel = file.strip_prefix(&src_dir).unwrap();
        let module = top_level_module(rel);
        let Some(src_layer) = module_layer(&module) else {
            continue;
        };

        let raw = fs::read_to_string(file).unwrap();
        let prod = production_tokens(&raw);
        let refs = extract_internal_module_refs(&prod, rel);

        for target in refs {
            if target == module {
                continue;
            }
            let Some(dst_layer) = module_layer(&target) else {
                continue;
            };
            graph
                .entry(module.clone())
                .or_default()
                .insert(target.clone());

            assert!(
                dst_layer < src_layer,
                "layer violation in src/{}: `{module}` (layer {src_layer}) must only depend on strictly lower layers, not `{target}` (layer {dst_layer})",
                rel.display()
            );
        }
    }

    // Explicitly assert no bidirectional edges exist anywhere in the module graph.
    for (a, targets) in &graph {
        for b in targets {
            let reverse = graph.get(b).is_some_and(|set| set.contains(a));
            assert!(
                !reverse,
                "circular dependency detected between `{a}` and `{b}`"
            );
        }
    }
}

#[test]
fn env_vars_are_read_exclusively_in_config_rs() {
    let src_dir = repo_root().join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);

    let forbidden = [
        "env::var(",
        "env::var_os(",
        "env::vars(",
        "env::vars_os(",
        "std::env::var",
    ];

    for file in files {
        let rel = file.strip_prefix(&src_dir).unwrap();
        if rel == Path::new("config.rs") {
            continue;
        }
        let raw = fs::read_to_string(&file).unwrap();
        let prod = production_tokens(&raw);
        for pat in forbidden {
            assert!(
                !prod.contains(pat),
                "env var access `{pat}` found outside src/config.rs in src/{}; centralize all env parsing in src/config.rs",
                rel.display()
            );
        }
    }
}

fn contains_token_pattern(code: &str, pattern: &str) -> bool {
    let bytes = code.as_bytes();
    let pat = pattern.as_bytes();
    if pat.is_empty() || bytes.len() < pat.len() {
        return false;
    }
    let mut i = 0;
    while i + pat.len() <= bytes.len() {
        if &bytes[i..i + pat.len()] == pat {
            let boundary_ok =
                i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            if boundary_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

#[test]
fn http_clients_are_built_exclusively_via_config_factories() {
    let src_dir = repo_root().join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);

    let always_forbidden = ["Client::new(", "Client::default(", "reqwest::get("];
    let config_only = ["Client::builder(", "ClientBuilder::new("];

    for file in files {
        let rel = file.strip_prefix(&src_dir).unwrap();
        let raw = fs::read_to_string(&file).unwrap();
        let prod = production_tokens(&raw);

        for pat in always_forbidden {
            assert!(
                !contains_token_pattern(&prod, pat),
                "unconfigured HTTP client call `{pat}` is forbidden (found in src/{})",
                rel.display()
            );
        }

        if rel != Path::new("config.rs") {
            for pat in config_only {
                assert!(
                    !contains_token_pattern(&prod, pat),
                    "direct HTTP client construction `{pat}` found in src/{}; use factories in src/config.rs",
                    rel.display()
                );
            }
        }
    }
}

#[test]
fn architecture_scanner_handles_urls_block_comments_and_grouped_imports() {
    let sample = r#"
        use crate::{state, proxy::api};
        use super::super::listener;
        let url = "https://example.com"; let bad = Client::new();
        /* Client::default() */
        let ok = T3Client::new("http://127.0.0.1:3773", http);
    "#;
    let prod = production_tokens(sample);
    let refs = extract_internal_module_refs(&prod, Path::new("proxy/api.rs"));
    assert!(refs.contains("state"));
    assert!(refs.contains("proxy"));
    assert!(refs.contains("listener"));
    assert!(contains_token_pattern(&prod, "Client::new("));
    assert!(!contains_token_pattern(&prod, "Client::default("));

    let only_t3 = production_tokens(r#"let ok = T3Client::new("http://127.0.0.1", http);"#);
    assert!(!contains_token_pattern(&only_t3, "Client::new("));
}

#[test]
fn app_state_internal_locks_are_not_accessed_outside_state_rs() {
    let src_dir = repo_root().join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);

    let forbidden = [
        ".store.lock(",
        ".listener_diag.",
        ".counts.read(",
        ".counts.write(",
        ".last_push_summary.",
        ".reconnect_notify.",
    ];

    for file in files {
        let rel = file.strip_prefix(&src_dir).unwrap();
        if rel == Path::new("state.rs") {
            continue;
        }
        let raw = fs::read_to_string(&file).unwrap();
        let prod = production_tokens(&raw);
        for pat in forbidden {
            assert!(
                !prod.contains(pat),
                "raw AppState internal field access `{pat}` found in src/{}; use AppState domain methods",
                rel.display()
            );
        }
    }
}

/// Extract all `key: '/...'` route suffixes from `const ROUTES = { ... };` in `assets/pwa-push.js`.
fn extract_js_routes(js: &str) -> Vec<String> {
    let start = js
        .find("const ROUTES = {")
        .expect("missing `const ROUTES = {` in assets/pwa-push.js");
    let block_start = start + "const ROUTES = {".len();
    let block_end = js[block_start..]
        .find("};")
        .expect("unterminated ROUTES block in assets/pwa-push.js")
        + block_start;
    let block = &js[block_start..block_end];

    let mut routes = Vec::new();
    for line in block.lines() {
        if let Some((_, rhs)) = line.split_once(':')
            && let Some(q1) = rhs.find('\'')
            && let Some(q2) = rhs[q1 + 1..].find('\'')
        {
            routes.push(rhs[q1 + 1..q1 + 1 + q2].to_string());
        }
    }
    assert!(!routes.is_empty(), "ROUTES block in assets/pwa-push.js was empty");
    routes
}

/// Scan every `async fn api_<name>(...)` in `src/proxy/api.rs` with balanced-paren signature parsing.
fn extract_api_handler_signatures(api_rs: &str) -> Vec<(String, String)> {
    let prod = production_tokens(api_rs);
    let mut handlers = Vec::new();
    let needle = "async fn api_";
    let mut offset = 0;

    while let Some(rel_idx) = prod[offset..].find(needle) {
        let fn_start = offset + rel_idx + "async fn ".len();
        let bytes = prod.as_bytes();
        let Some((name, after_name)) = extract_ident(bytes, fn_start) else {
            offset = fn_start;
            continue;
        };
        let Some(open_rel) = prod[after_name..].find('(') else {
            offset = after_name;
            continue;
        };
        let open_idx = after_name + open_rel;
        let mut depth = 0usize;
        let mut close_idx = open_idx;
        for (idx, b) in bytes[open_idx..].iter().enumerate() {
            match b {
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        close_idx = open_idx + idx;
                        break;
                    }
                }
                _ => {}
            }
        }
        handlers.push((name, prod[open_idx..=close_idx].to_string()));
        offset = close_idx + 1;
    }
    assert!(!handlers.is_empty(), "no api_* handlers found in src/proxy/api.rs");
    handlers
}

#[test]
fn frontend_pwa_routes_and_auth_extractors_match_backend_contract() {
    let root = repo_root();
    let config_rs = fs::read_to_string(root.join("src/config.rs")).unwrap();
    let pwa_js = fs::read_to_string(root.join("assets/pwa-push.js")).unwrap();
    let proxy_mod = fs::read_to_string(root.join("src/proxy/mod.rs")).unwrap();
    let proxy_api = fs::read_to_string(root.join("src/proxy/api.rs")).unwrap();

    // 1. Canonical asset/panel routes live in config.rs and are all wired into proxy/mod.rs
    for (const_name, expected_path) in [
        ("ROUTE_IOS_ADAPT", "/_t3pwa/ios-adapt.js"),
        ("ROUTE_PWA_PUSH", "/_t3pwa/pwa-push.js"),
        ("ROUTE_SW", "/_t3pwa/sw.js"),
        ("ROUTE_OVERVIEW_SW", "/_t3pwa/overview/sw.js"),
        ("ROUTE_PANEL", "/_t3pwa/panel"),
    ] {
        assert!(
            config_rs.contains(&format!("pub const {const_name}: &str = \"{expected_path}\";")),
            "missing canonical constant {const_name} = {expected_path} in src/config.rs"
        );
        assert!(
            proxy_mod.contains(&format!(".route({const_name},")),
            "{const_name} is not wired into router in src/proxy/mod.rs"
        );
    }

    // 2. Every route in `assets/pwa-push.js` ROUTES exists in `src/proxy/api.rs`
    for suffix in extract_js_routes(&pwa_js) {
        let full_route = format!("/_t3pwa/api{suffix}");
        assert!(
            proxy_api.contains(&format!("\"{full_route}\"")),
            "frontend route {full_route} (from assets/pwa-push.js) is missing from src/proxy/api.rs"
        );
    }

    // 3. Every `api_*` handler in `src/proxy/api.rs` except the 4 explicit public auth bootstrap
    // endpoints MUST require the `AuthenticatedPwa` compile-time extractor.
    let public_auth_handlers = ["api_session", "api_auto_pair", "api_pair", "api_logout"];
    for (name, sig) in extract_api_handler_signatures(&proxy_api) {
        if public_auth_handlers.contains(&name.as_str()) {
            continue;
        }
        assert!(
            sig.contains("AuthenticatedPwa"),
            "protected handler `{name}` in src/proxy/api.rs is missing `AuthenticatedPwa` extractor: {sig}"
        );
    }
}
