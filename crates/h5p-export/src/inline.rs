//! Puts foreign text into the page so that it can't leave the element or comment it stands in.

use crate::Result;
use serde::Serialize;

/// Characters that end a tag name in HTML.
fn ends_tag_name(byte: u8) -> bool {
    matches!(byte, b'\t' | b'\n' | 0x0c | b'\r' | b' ' | b'/' | b'>')
}

fn starts_with_ignore_case(text: &[u8], prefix: &[u8]) -> bool {
    text.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// Script text for a `<script>` element. HTML ends the element at `</script` in any letter case,
/// and after `<!--` a `<script` tag makes it skip the next end tag. In program text both stand in
/// strings, templates, regular expressions and comments, where the escapes used here mean the same
/// character. `<!--` itself stays, because outside of strings it starts a comment in JavaScript.
pub(crate) fn guard_script(code: &str) -> String {
    let bytes = code.as_bytes();
    let mut out = String::with_capacity(code.len() + 64);
    let mut copied = 0;
    let mut after_comment_opening = false;
    for (at, _) in code.match_indices('<') {
        let rest = &bytes[at + 1..];
        if starts_with_ignore_case(rest, b"/script") {
            out.push_str(&code[copied..=at]);
            out.push('\\');
            copied = at + 1;
        } else if rest.starts_with(b"!--") {
            after_comment_opening = true;
        } else if after_comment_opening
            && starts_with_ignore_case(rest, b"script")
            && rest.get(6).is_none_or(|b| ends_tag_name(*b))
        {
            out.push_str(&code[copied..=at]);
            out.push_str(if rest[0] == b's' { "\\x73" } else { "\\x53" });
            copied = at + 2;
        }
    }
    out.push_str(&code[copied..]);
    out
}

/// Style text for a `<style>` element, which ends at `</style` in any letter case. `\/` is a slash
/// in CSS strings and addresses.
pub(crate) fn guard_style(css: &str) -> String {
    let bytes = css.as_bytes();
    let mut out = String::with_capacity(css.len() + 64);
    let mut copied = 0;
    for (at, _) in css.match_indices('<') {
        if starts_with_ignore_case(&bytes[at + 1..], b"/style") {
            out.push_str(&css[copied..=at]);
            out.push('\\');
            copied = at + 1;
        }
    }
    out.push_str(&css[copied..]);
    out
}

/// JSON as a JavaScript value inside a `<script>` element. In JSON `<` and the two line separators
/// only occur in strings, where the escapes mean the same character.
pub(crate) fn script_json<T: Serialize>(value: &T) -> Result<String> {
    Ok(serde_json::to_string(value)?
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029"))
}

/// The comment before an embedded script or stylesheet. `/*!` asks minifiers to keep it.
pub(crate) fn notice(
    file: &str,
    source: &str,
    author: Option<&str>,
    license: Option<&str>,
) -> String {
    format!(
        "/*!\n * {}\n * From: {}\n * Author: {}\n * License: {}\n */\n",
        comment_text(file),
        comment_text(source),
        stated(author),
        stated(license),
    )
}

fn stated(text: Option<&str>) -> String {
    let text = comment_text(text.unwrap_or_default());
    if text.is_empty() {
        "not stated".to_string()
    } else {
        text
    }
}

/// One line that can't end the comment around it.
fn comment_text(raw: &str) -> String {
    raw.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .replace("*/", "* /")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_tags_are_escaped_in_any_letter_case() {
        assert_eq!(guard_script("a='</ScRiPt>'"), "a='<\\/ScRiPt>'");
        assert_eq!(guard_script("a='<\\/script>'"), "a='<\\/script>'");
        assert_eq!(guard_style("a{b:'</STYLE>'}"), "a{b:'<\\/STYLE>'}");
        assert_eq!(guard_script("ä<b</scrip ü<"), "ä<b</scrip ü<");
    }

    #[test]
    fn script_tags_are_escaped_only_after_a_comment_opening() {
        assert_eq!(guard_script("'<script>'"), "'<script>'");
        assert_eq!(
            guard_script("'<!--','<script>','<SCRIPT '"),
            "'<!--','<\\x73cript>','<\\x53CRIPT '"
        );
        assert_eq!(guard_script("'<!--';i<scripts"), "'<!--';i<scripts");
    }

    #[test]
    fn notices_stay_one_closed_comment() {
        let text = notice("a.js", "X 1.0.0", Some("**//\n*/ evil()"), Some("  "));
        assert_eq!(text.matches("*/").count(), 1, "{text}");
        assert!(text.ends_with("*/\n"));
        assert!(text.contains("License: not stated"));
    }
}
