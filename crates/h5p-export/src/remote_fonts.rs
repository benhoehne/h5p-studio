//! Takes fonts of other servers out of a stylesheet. Whoever opens an exported page would otherwise
//! contact, for example, Google Fonts. Text then shows in the next font of its `font-family` list.

use crate::css::{is_remote, parse_url_call};

/// Leaves out every `@import` of a stylesheet on a server and, in `@font-face`, every source on a
/// server. Everything else stays as it is, including pictures on servers.
pub(crate) fn without_remote_fonts(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut copied = 0;
    let mut at = 0;
    while at < css.len() {
        if let Some(rest) = after_keyword(css, at, "@import") {
            if import_target(css, rest).is_some_and(is_remote) {
                out.push_str(&css[copied..at]);
                copied = statement_end(css, rest);
            }
            at = copied.max(rest);
        } else if let Some(rest) = after_keyword(css, at, "@font-face") {
            let open = find(css, rest, b"{");
            let close = find(css, open + 1, b"}");
            if close < css.len() {
                out.push_str(&css[copied..=open]);
                out.push_str(&local_sources(&css[open + 1..close]));
                copied = close;
            }
            at = close;
        } else {
            at = next_token(css, at);
        }
    }
    out.push_str(&css[copied..]);
    out
}

/// The declarations of a `@font-face` without sources on servers.
fn local_sources(body: &str) -> String {
    let declarations = split(body, b';').into_iter().filter_map(|declaration| {
        let colon = find(declaration, 0, b":");
        let name = &declaration[..colon];
        let is_source = without_comments(name).trim().eq_ignore_ascii_case("src");
        if !is_source || colon == declaration.len() {
            return Some(declaration.to_string());
        }
        let sources = split(&declaration[colon + 1..], b',');
        let local: Vec<&str> = sources
            .iter()
            .copied()
            .filter(|source| !url_target(source, skip_space(source, 0)).is_some_and(is_remote))
            .collect();
        if local.len() == sources.len() {
            Some(declaration.to_string())
        } else if local.is_empty() {
            None
        } else {
            Some(format!("{name}:{}", local.join(",")))
        }
    });
    declarations.collect::<Vec<_>>().join(";")
}

/// The position after an at-keyword that stands at `at`, in any letter case.
fn after_keyword(css: &str, at: usize, keyword: &str) -> Option<usize> {
    let end = at + keyword.len();
    let found = css.as_bytes().get(at..end)?;
    let goes_on = css
        .as_bytes()
        .get(end)
        .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'\\' | 0x80..));
    (found.eq_ignore_ascii_case(keyword.as_bytes()) && !goes_on).then_some(end)
}

fn import_target(css: &str, after_keyword: usize) -> Option<&str> {
    let at = skip_space(css, after_keyword);
    match css.as_bytes().get(at)? {
        b'"' | b'\'' => Some(unquoted(&css[at..next_token(css, at)])),
        _ => url_target(css, at),
    }
}

/// The address in the `url(...)` at `at`.
fn url_target(css: &str, at: usize) -> Option<&str> {
    let start = css.as_bytes().get(at..at + 4)?;
    if !start.eq_ignore_ascii_case(b"url(") {
        return None;
    }
    parse_url_call(css, at + 4).map(|(target, _)| unquoted(target))
}

fn unquoted(text: &str) -> &str {
    text.trim().trim_matches(['"', '\'']).trim()
}

/// The end of a statement: after its semicolon, or before the brace that ends the block around it.
fn statement_end(css: &str, from: usize) -> usize {
    let end = find(css, from, b";}");
    if css.as_bytes().get(end) == Some(&b';') {
        end + 1
    } else {
        end
    }
}

fn split(text: &str, separator: u8) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    loop {
        let end = find(text, start, &[separator]);
        parts.push(&text[start..end]);
        if end == text.len() {
            return parts;
        }
        start = end + 1;
    }
}

/// The first of the (ASCII) characters outside of comments, strings and addresses, or the end.
fn find(css: &str, from: usize, wanted: &[u8]) -> usize {
    let mut at = from.min(css.len());
    while at < css.len() && !wanted.contains(&css.as_bytes()[at]) {
        at = next_token(css, at);
    }
    at
}

fn skip_space(css: &str, from: usize) -> usize {
    let mut at = from;
    while css[at..].starts_with("/*") || css.as_bytes().get(at).is_some_and(u8::is_ascii_whitespace)
    {
        at = next_token(css, at);
    }
    at
}

fn without_comments(text: &str) -> &str {
    &text[skip_space(text, 0)..]
}

/// The position after the comment, string, `url(...)` or character at `at`.
fn next_token(css: &str, at: usize) -> usize {
    let bytes = css.as_bytes();
    match bytes[at] {
        b'/' if bytes.get(at + 1) == Some(&b'*') => css[at + 2..]
            .find("*/")
            .map_or(css.len(), |end| at + 2 + end + 2),
        quote @ (b'"' | b'\'') => {
            let mut end = at + 1;
            while end < bytes.len() {
                match bytes[end] {
                    b'\\' => end += 1,
                    // An unfinished string ends with its line.
                    b'\n' => return end,
                    b if b == quote => return end + 1,
                    _ => {}
                }
                end += 1;
            }
            css.len()
        }
        b'u' | b'U' if url_target(css, at).is_some() => {
            parse_url_call(css, at + 4).map_or(css.len(), |(_, close)| close + 1)
        }
        b'\\' => css[at + 1..]
            .chars()
            .next()
            .map_or(css.len(), |c| at + 1 + c.len_utf8()),
        _ => css[at..]
            .chars()
            .next()
            .map_or(css.len(), |c| at + c.len_utf8()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_without_remote_fonts_stay_byte_for_byte() {
        for css in [
            "",
            "@import url(\"a.css\");@import 'b.css' screen;",
            "@import url(data:text/css,a%7B%7D);",
            "@font-face{font-family:A;src:url(a.eot);src:url(a.eot?#iefix) format('x'),local(\"B\")}",
            "ä{content:'\\'@import \"//x\"'}/* @import '//x'; unfinished",
            "@imported url(//x); a{b:url(//x/pic.png)}",
            "@media (x){a{b:c}} @font-face{src:url(\"a",
            "a{b:url(unfinished",
            "@import",
            "@font-face",
            "\\",
            "a\\ü",
        ] {
            assert_eq!(without_remote_fonts(css), css);
        }
    }

    #[test]
    fn only_the_remote_parts_go() {
        for (css, expected) in [
            ("@import url(https://x/a;b);p{}", "p{}"),
            ("@import '//x' screen", ""),
            (
                "@charset \"utf-8\";@IMPORT/**/URL('HTTP://x');@import 'a';",
                "@charset \"utf-8\";@import 'a';",
            ),
            ("a{@import '//x'}b{}", "a{}b{}"),
            (
                "@font-face{/**/src:url(//x/a,b), local(ä);x:y}",
                "@font-face{/**/src: local(ä);x:y}",
            ),
            (
                "@FONT-FACE {src:url('https://x');x:y;}",
                "@FONT-FACE {x:y;}",
            ),
        ] {
            assert_eq!(without_remote_fonts(css), expected);
        }
    }
}
