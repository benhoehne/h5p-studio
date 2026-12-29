//! Collects the license texts of what an export contains. A page is often passed on alone, so they
//! are part of it: one comment at its end.

use std::fs;
use std::path::Path;
use walkdir::WalkDir;

/// The license texts of H5P core, its fonts and the libraries, every text once.
#[derive(Default)]
pub(crate) struct LicenseTexts {
    entries: Vec<(Vec<String>, String)>,
}

impl LicenseTexts {
    /// Adds the license files in `dir` and its subfolders. `name` says what they belong to.
    pub(crate) fn add_folder(&mut self, name: &str, dir: &Path) {
        let mut files: Vec<_> = WalkDir::new(dir)
            .into_iter()
            .filter_entry(|entry| {
                let name = entry.file_name().to_string_lossy();
                entry.depth() == 0 || !(name.starts_with('.') || name == "node_modules")
            })
            .flatten()
            .filter(|entry| entry.file_type().is_file())
            .filter(|entry| is_license_file(&entry.file_name().to_string_lossy()))
            .map(|entry| entry.into_path())
            .collect();
        // The order in the file system must not matter.
        files.sort();
        for path in files {
            let rel = path.strip_prefix(dir).unwrap_or(&path);
            let label = format!("{name}: {}", rel.to_string_lossy().replace('\\', "/"));
            match fs::read(&path) {
                Ok(bytes) => self.add(label, &String::from_utf8_lossy(&bytes)),
                Err(e) => tracing::warn!(file = %path.display(), "Can't read a license file: {e}"),
            }
        }
    }

    fn add(&mut self, label: String, text: &str) {
        let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        match self.entries.iter_mut().find(|(_, known)| known == text) {
            Some((labels, _)) => labels.push(label),
            None => self.entries.push((vec![label], text.to_string())),
        }
    }

    /// An HTML comment with all texts, or nothing if there are none.
    pub(crate) fn into_comment(self) -> String {
        if self.entries.is_empty() {
            return String::new();
        }
        let mut out = String::from("License texts of the software in this page\n");
        for (labels, text) in self.entries {
            out.push_str(&format!(
                "\n{}\n{}\n\n{text}\n",
                "=".repeat(78),
                labels.join("\n")
            ));
        }
        format!("<!--\n{}-->\n", guard_comment(&out))
    }
}

/// `--` followed by `>` or `!>` ends a comment, and `<!--` is not allowed inside of one.
fn guard_comment(text: &str) -> String {
    text.replace("<!--", "<! --")
        .replace("-->", "-- >")
        .replace("--!>", "--! >")
}

/// `LICENSE`, `licence.md`, `OFL.txt`, `COPYING`, and `app.js.LICENSE.txt` as build tools write it.
fn is_license_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    let stem = match lower.rsplit_once('.') {
        Some((stem, "txt" | "md" | "markdown")) => stem,
        _ => lower.as_str(),
    };
    let topic = stem.rsplit('.').next().unwrap_or(stem);
    matches!(
        topic,
        "license" | "licence" | "licenses" | "licences" | "copying" | "ofl" | "notice"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn license_files_are_known_by_name() {
        for name in [
            "LICENSE",
            "LICENSE.txt",
            "LICENCE.md",
            "license.txt",
            "OFL.txt",
            "COPYING",
            "dist.js.LICENSE.txt",
        ] {
            assert!(is_license_file(name), "{name}");
        }
        for name in ["license.js", "license-picker.txt", "README.md", "words.txt"] {
            assert!(!is_license_file(name), "{name}");
        }
    }

    #[test]
    fn equal_texts_appear_once_and_no_text_ends_the_comment() {
        let mut texts = LicenseTexts::default();
        assert_eq!(LicenseTexts::default().into_comment(), "");
        texts.add("A: LICENSE".into(), "Same text\r\nof two lines\n");
        texts.add("B: LICENSE".into(), "Same text\nof two lines");
        texts.add("C: LICENSE".into(), "x --> y --!> z <!-- <script>");
        texts.add("D: LICENSE".into(), "  \n");
        let comment = texts.into_comment();
        assert_eq!(comment.matches("Same text\nof two lines").count(), 1);
        assert!(comment.contains("A: LICENSE\nB: LICENSE\n"));
        assert!(!comment.contains("D: LICENSE"));
        assert_eq!(comment.matches("<!--").count(), 1);
        assert_eq!(comment.matches("-->").count(), 1);
        assert!(comment.ends_with("-->\n"));
        assert!(!comment.contains("--!>"));
    }
}
