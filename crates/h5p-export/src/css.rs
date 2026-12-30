use crate::remote_fonts::without_remote_fonts;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

fn normalize_rel(base_dir: &Path, rel: &str) -> Option<PathBuf> {
    let mut parts: Vec<String> = Vec::new();
    for c in base_dir.components() {
        if let Component::Normal(s) = c {
            parts.push(s.to_string_lossy().to_string());
        }
    }
    for c in Path::new(rel).components() {
        match c {
            Component::CurDir => {}
            Component::Normal(s) => parts.push(s.to_string_lossy().to_string()),
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let mut out = PathBuf::new();
    for p in parts {
        out.push(p);
    }
    Some(out)
}

fn strip_query_and_hash(raw: &str) -> &str {
    let cut = raw.find(['?', '#']).unwrap_or(raw.len());
    &raw[..cut]
}

fn mime_for_asset(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("eot") => "application/vnd.ms-fontobject",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("css") => "text/css",
        _ => "application/octet-stream",
    }
}

/// An address on a server, with or without protocol.
pub(crate) fn is_remote(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    ["http://", "https://", "//"]
        .iter()
        .any(|start| lower.starts_with(start))
}

fn is_external_or_data(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.is_empty()
        || lower.starts_with("data:")
        || is_remote(&lower)
        || lower.starts_with('#')
        || lower.starts_with("about:")
}

/// Processes a stylesheet (resolving `@import` recursively and inlining relative `url(...)` as
/// base64 `data:` URIs) while preserving all CSS nesting, `@layer`, and `@container` syntax intact.
/// Stylesheets and fonts of other servers are left out: an export must not contact a font server.
pub fn process_stylesheet(
    root_dir: &Path,
    rel_file: &str,
    css_text: &str,
    used_files: &mut HashSet<String>,
) -> String {
    let mut visited = HashSet::new();
    visited.insert(rel_file.to_string());
    let expanded = inline_imports(
        root_dir,
        Path::new(rel_file),
        &without_remote_fonts(css_text),
        used_files,
        &mut visited,
        0,
    );
    let rewritten = rewrite_urls_in_css(root_dir, Path::new(rel_file), &expanded, used_files);
    rewritten.replace("</style", "<\\/style")
}

fn parse_import_target(stmt: &str) -> Option<String> {
    let s = stmt.trim();
    if let Some(rest) = s.strip_prefix("url(") {
        let end = rest.find(')')?;
        let inner = rest[..end].trim().trim_matches(['"', '\'']);
        return Some(inner.to_string());
    }
    if let Some(rest) = s.strip_prefix('"') {
        let end = rest.find('"')?;
        return Some(rest[..end].to_string());
    }
    if let Some(rest) = s.strip_prefix('\'') {
        let end = rest.find('\'')?;
        return Some(rest[..end].to_string());
    }
    None
}

fn inline_imports(
    root_dir: &Path,
    current_rel: &Path,
    css: &str,
    used_files: &mut HashSet<String>,
    visited: &mut HashSet<String>,
    depth: usize,
) -> String {
    if depth >= 16 {
        return css.to_string();
    }
    let base_dir = current_rel.parent().unwrap_or_else(|| Path::new(""));
    let mut out = String::with_capacity(css.len());
    let mut idx = 0usize;
    let bytes = css.as_bytes();

    while idx < bytes.len() {
        if bytes[idx] == b'/' && idx + 1 < bytes.len() && bytes[idx + 1] == b'*' {
            if let Some(end) = css[idx + 2..].find("*/") {
                let slice_end = idx + 2 + end + 2;
                out.push_str(&css[idx..slice_end]);
                idx = slice_end;
                continue;
            }
        }
        if css[idx..].starts_with("@import") {
            let after_kw = idx + "@import".len();
            if after_kw < bytes.len()
                && (bytes[after_kw].is_ascii_whitespace()
                    || bytes[after_kw] == b'"'
                    || bytes[after_kw] == b'\'')
            {
                if let Some(semi) = css[after_kw..].find(';') {
                    let stmt = css[after_kw..after_kw + semi].trim();
                    if let Some(import_target) = parse_import_target(stmt) {
                        if !is_external_or_data(&import_target) {
                            let clean = strip_query_and_hash(&import_target);
                            if let Some(norm) = normalize_rel(base_dir, clean) {
                                let norm_str = norm.to_string_lossy().replace('\\', "/");
                                let disk = root_dir.join(&norm);
                                if disk.is_file() && visited.insert(norm_str.clone()) {
                                    used_files.insert(norm_str);
                                    if let Ok(imported_raw) = fs::read_to_string(&disk) {
                                        let nested = inline_imports(
                                            root_dir,
                                            &norm,
                                            &without_remote_fonts(&imported_raw),
                                            used_files,
                                            visited,
                                            depth + 1,
                                        );
                                        let rewritten = rewrite_urls_in_css(
                                            root_dir, &norm, &nested, used_files,
                                        );
                                        out.push_str(&rewritten);
                                        out.push('\n');
                                        idx = after_kw + semi + 1;
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        let ch = css[idx..].chars().next().unwrap();
        out.push(ch);
        idx += ch.len_utf8();
    }
    out
}

fn rewrite_urls_in_css(
    root_dir: &Path,
    current_rel: &Path,
    css: &str,
    used_files: &mut HashSet<String>,
) -> String {
    let base_dir = current_rel.parent().unwrap_or_else(|| Path::new(""));
    let mut out = String::with_capacity(css.len());
    let mut idx = 0usize;
    let bytes = css.as_bytes();

    while idx < bytes.len() {
        if bytes[idx] == b'/' && idx + 1 < bytes.len() && bytes[idx + 1] == b'*' {
            if let Some(end) = css[idx + 2..].find("*/") {
                let slice_end = idx + 2 + end + 2;
                out.push_str(&css[idx..slice_end]);
                idx = slice_end;
                continue;
            }
        }

        if idx + 4 <= bytes.len()
            && bytes[idx..idx + 4].eq_ignore_ascii_case(b"url(")
            && (idx == 0 || (!bytes[idx - 1].is_ascii_alphanumeric() && bytes[idx - 1] != b'-'))
        {
            if let Some((raw_inner, close_pos)) = parse_url_call(css, idx + 4) {
                let target = raw_inner.trim().trim_matches(['"', '\'']).trim();
                if !is_external_or_data(target) {
                    let clean = strip_query_and_hash(target);
                    if let Some(norm) = normalize_rel(base_dir, clean) {
                        let norm_str = norm.to_string_lossy().replace('\\', "/");
                        let disk = root_dir.join(&norm);
                        if disk.is_file() {
                            used_files.insert(norm_str);
                            if let Ok(data) = fs::read(&disk) {
                                let mime = mime_for_asset(&disk);
                                let b64 = B64.encode(data);
                                out.push_str("url(\"data:");
                                out.push_str(mime);
                                out.push_str(";base64,");
                                out.push_str(&b64);
                                out.push_str("\")");
                                idx = close_pos + 1;
                                continue;
                            }
                        }
                    }
                }
                out.push_str(&css[idx..=close_pos]);
                idx = close_pos + 1;
                continue;
            }
        }

        let ch = css[idx..].chars().next().unwrap();
        out.push(ch);
        idx += ch.len_utf8();
    }

    out
}

pub(crate) fn parse_url_call(css: &str, start_after_paren: usize) -> Option<(&str, usize)> {
    let bytes = css.as_bytes();
    let mut i = start_after_paren;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if b == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if b == q {
                    quote = None;
                }
            }
            None => {
                if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b')' {
                    return Some((&css[start_after_paren..i], i));
                }
            }
        }
        i += 1;
    }
    None
}
