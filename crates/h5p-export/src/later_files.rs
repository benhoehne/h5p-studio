//! Finds the files of a library that its scripts may ask for while the content runs. An exported
//! page has no library folders, so these files go into the page (see `assets/library_files.js`).

use crate::css::process_stylesheet;
use crate::formulas::is_speech_file;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use h5p_core::compat;
use h5p_core::libraries::InstalledLibrary;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

/// Top-level files that only the editor and the content type list use. `library.json` is here
/// because it gets in by a rule of its own.
const FORMAT_FILES: [&str; 5] = [
    "library.json",
    "semantics.json",
    "upgrades.js",
    "presave.js",
    "icon.svg",
];

/// Fonts of today's browsers. Stylesheets bring them along, unless a script writes the rules.
const FONT_EXTENSIONS: [&str; 4] = ["woff", "woff2", "ttf", "otf"];

/// Fonts, documentation, patches, source maps and build sources.
const SKIPPED_EXTENSIONS: [&str; 21] = [
    "woff", "woff2", "ttf", "ttc", "otf", "eot", "md", "markdown", "map", "patch", "diff", "orig",
    "rej", "scss", "sass", "less", "ts", "tsx", "jsx", "lock", "log",
];

const BUILD_FILES: [&str; 12] = [
    "package.json",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "composer.json",
    "bower.json",
    "tsconfig.json",
    "jsconfig.json",
    "gruntfile.js",
    "gulpfile.js",
    "karma.conf.js",
    "makefile",
];

const BUILD_TOOLS: [&str; 9] = [
    "webpack",
    "rollup",
    "vite",
    "vitest",
    "babel",
    "postcss",
    "jest",
    "eslint",
    "stylelint",
];

const DOCUMENTS: [&str; 11] = [
    "readme",
    "copying",
    "copyright",
    "notice",
    "changelog",
    "changes",
    "history",
    "authors",
    "contributing",
    "contributors",
    "ofl",
];

/// SVG elements that draw something.
const DRAWING: [&str; 11] = [
    "path",
    "rect",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "text",
    "image",
    "use",
    "foreignobject",
];

/// The files as `data:` URLs, by their path in the library folder. `preloaded` and `in_styles` hold
/// the paths that are in the page already, as elements and inside of stylesheets; `scripts` is the
/// text of the preloaded scripts. Links and files that can't be read are left out.
pub(crate) fn later_files(
    library: &InstalledLibrary,
    preloaded: &HashSet<String>,
    mut in_styles: HashSet<String>,
    mut scripts: Vec<String>,
) -> BTreeMap<String, String> {
    let sources_only = has_sources_only_in_src(preloaded, &scripts);
    // Links are not followed, and an entry of a link is not a file.
    let mut candidates: Vec<(String, PathBuf)> = WalkDir::new(&library.dir)
        .into_iter()
        .flatten()
        .filter(|entry| entry.file_type().is_file())
        .filter_map(|entry| {
            Some((
                relative_name(&library.dir, entry.path())?,
                entry.into_path(),
            ))
        })
        .filter(|(rel, _)| {
            !preloaded.contains(rel)
                && (may_be_asked_for(rel) || is_font(rel))
                && !is_speech_file(library, rel)
                && !(sources_only && rel.starts_with("src/"))
        })
        .collect();
    // The order in the file system must not matter.
    candidates.sort();
    let (fonts, candidates): (Vec<_>, Vec<_>) =
        candidates.into_iter().partition(|(rel, _)| is_font(rel));
    let (styles, others): (Vec<_>, Vec<_>) = candidates
        .into_iter()
        .partition(|(rel, _)| extension(rel) == "css");

    let mut found = BTreeMap::new();
    // Only imports of preloaded stylesheets count here: a stylesheet that is loaded later may be
    // imported in one place and asked for in another.
    let (mut only_in_styles, styles): (Vec<_>, Vec<_>) = styles
        .into_iter()
        .partition(|(rel, _)| in_styles.contains(rel));
    for (rel, path) in styles {
        if let Some(url) = style_url(library, &rel, &path, &mut in_styles) {
            found.insert(rel, url);
        }
    }
    for (rel, path) in others {
        if in_styles.contains(&rel) {
            only_in_styles.push((rel, path));
            continue;
        }
        let Some(bytes) = read(&path) else { continue };
        if extension(&rel) == "svg" && is_svg_font(&bytes) {
            continue;
        }
        if matches!(extension(&rel).as_str(), "js" | "mjs") {
            let text = patched(library, &rel, &bytes);
            found.insert(rel.clone(), data_url(&rel, text.as_bytes()));
            scripts.push(text);
        } else {
            found.insert(rel.clone(), data_url(&rel, &bytes));
        }
    }

    // MathJax writes the rules for its fonts while it runs, with names it puts together.
    if scripts.iter().any(|code| code.contains("@font-face")) {
        for (rel, path) in fonts {
            if in_styles.contains(&rel) {
                continue;
            }
            if let Some(bytes) = read(&path) {
                found.insert(rel.clone(), data_url(&rel, &bytes));
            }
        }
    }

    // A picture of a stylesheet can't be reached from a script. Some libraries ask for it there
    // too, by its name (H5P.BranchingScenario, H5P.Collage).
    let is_named = |name: &str| scripts.iter().any(|code| code.contains(name));
    for (rel, path) in only_in_styles {
        if !is_named(rel.rsplit('/').next().unwrap_or(&rel)) {
            continue;
        }
        let url = if extension(&rel) == "css" {
            style_url(library, &rel, &path, &mut in_styles)
        } else {
            read(&path)
                .filter(|bytes| extension(&rel) != "svg" || !is_svg_font(bytes))
                .map(|bytes| data_url(&rel, &bytes))
        };
        if let Some(url) = url {
            found.insert(rel, url);
        }
    }
    if is_named("library.json") {
        if let Some(bytes) = read(&library.dir.join("library.json")) {
            found.insert("library.json".to_string(), data_url("library.json", &bytes));
        }
    }
    found
}

/// A stylesheet with everything it refers to. A `data:` URL has no folder, so the browser could not
/// find these files.
fn style_url(
    library: &InstalledLibrary,
    rel: &str,
    path: &Path,
    in_styles: &mut HashSet<String>,
) -> Option<String> {
    let text = patched(library, rel, &read(path)?);
    let css = process_stylesheet(
        &library.dir,
        rel,
        text.trim_start_matches('\u{feff}'),
        in_styles,
    );
    Some(data_url(rel, css.as_bytes()))
}

/// Whether the library ships a build in `dist/` together with the sources in `src/`, which nothing
/// in the page mentions.
fn has_sources_only_in_src(preloaded: &HashSet<String>, scripts: &[String]) -> bool {
    preloaded.iter().any(|rel| rel.starts_with("dist/"))
        && !preloaded.iter().any(|rel| rel.starts_with("src/"))
        && !scripts.iter().any(|code| code.contains("src/"))
}

/// Decides by the name. Unknown files count as needed.
fn may_be_asked_for(rel: &str) -> bool {
    let lower = rel.to_lowercase();
    let (folder, name) = lower.rsplit_once('/').unwrap_or(("", lower.as_str()));
    if folder.is_empty() && FORMAT_FILES.contains(&name) {
        return false;
    }
    if lower.starts_with("language/") || is_hidden(&lower) {
        return false;
    }
    !SKIPPED_EXTENSIONS.contains(&extension(name).as_str())
        && !is_build_file(name)
        && !is_document(name)
}

fn is_hidden(rel: &str) -> bool {
    rel.split('/')
        .any(|part| part.starts_with('.') || part == "node_modules")
}

fn is_font(rel: &str) -> bool {
    FONT_EXTENSIONS.contains(&extension(rel).as_str()) && !is_hidden(rel)
}

fn is_build_file(name: &str) -> bool {
    BUILD_FILES.contains(&name)
        || (matches!(extension(name).as_str(), "js" | "cjs" | "mjs")
            && BUILD_TOOLS.iter().any(|tool| {
                name.strip_prefix(tool)
                    .is_some_and(|rest| rest.starts_with(".config."))
            }))
}

/// Matches `LICENSE`, `readme.txt`, `app.js.LICENSE.txt` and the like. A text file with any other
/// name may be data.
fn is_document(name: &str) -> bool {
    let stem = match name.rsplit_once('.') {
        Some((stem, "txt" | "rst")) => stem,
        Some(_) => return false,
        None => name,
    };
    let topic = stem.rsplit('.').next().unwrap_or(stem);
    topic.starts_with("license") || topic.starts_with("licence") || DOCUMENTS.contains(&topic)
}

/// Whether an SVG file holds a font and no picture. Drawing programs also store the fonts of a
/// picture's texts in it, so a `<font>` element alone decides nothing.
fn is_svg_font(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    let mut tail = text.as_str();
    let mut outside = String::new();
    let mut has_font = false;
    while let Some(start) = find_element(tail, "font") {
        has_font = true;
        outside.push_str(&tail[..start]);
        let font = &tail[start..];
        tail = font.find("</font>").map_or("", |end| &font[end..]);
    }
    outside.push_str(tail);
    has_font
        && !DRAWING
            .iter()
            .any(|name| find_element(&outside, name).is_some())
}

/// Position of the first start tag with exactly this name.
fn find_element(text: &str, name: &str) -> Option<usize> {
    text.match_indices('<').map(|(at, _)| at).find(|at| {
        text[at + 1..].strip_prefix(name).is_some_and(|rest| {
            rest.starts_with(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
        })
    })
}

/// `/`-separated path below `dir`, or `None` for a name that is not Unicode: no script can ask for
/// it.
fn relative_name(dir: &Path, path: &Path) -> Option<String> {
    let mut names = Vec::new();
    for component in path.strip_prefix(dir).ok()?.components() {
        match component {
            Component::Normal(name) => names.push(name.to_str()?),
            _ => return None,
        }
    }
    Some(names.join("/"))
}

fn extension(rel: &str) -> String {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

fn read(path: &Path) -> Option<Vec<u8>> {
    match fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(e) => {
            tracing::warn!(file = %path.display(), "Skipping a library file: {e}");
            None
        }
    }
}

/// Text of a script or stylesheet with our fixes. Like a browser, it replaces bytes that are not
/// UTF-8.
fn patched(library: &InstalledLibrary, rel: &str, bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    compat::apply_library(&library.id.machine_name, rel, &text).unwrap_or_else(|| text.into_owned())
}

fn data_url(rel: &str, bytes: &[u8]) -> String {
    let mime = mime_guess::from_path(rel)
        .first_raw()
        .unwrap_or("application/octet-stream");
    format!("data:{mime};base64,{}", B64.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_decide_what_a_script_may_ask_for() {
        for rel in [
            "sounds/ok.mp3",
            "js/locale/de.js",
            "js/language/de.json",
            "images/icon.svg",
            "templates/export.docx",
            "data/words.txt",
            "app.config.js",
            "data/semantics.json",
        ] {
            assert!(may_be_asked_for(rel), "{rel}");
        }
        for rel in [
            "semantics.json",
            "upgrades.js",
            "presave.js",
            "icon.svg",
            "language/de.json",
            "README.md",
            "LICENSE",
            "dist/app.js.LICENSE.txt",
            "fonts/lato/OFL.txt",
            "dist/app.js.map",
            "fix.patch",
            "package-lock.json",
            "webpack.config.js",
            "fonts/a.WOFF2",
            ".eslintrc.json",
            "node_modules/a/index.js",
        ] {
            assert!(!may_be_asked_for(rel), "{rel}");
        }
    }

    #[test]
    fn svg_fonts_are_told_from_pictures() {
        assert!(is_svg_font(
            b"<svg><metadata>x</metadata><defs><font id='a'><font-face/><glyph d='M0'/></font></defs></svg>"
        ));
        assert!(!is_svg_font(b"<svg><path d='M0'/></svg>"));
        assert!(!is_svg_font(
            b"<svg><defs><font id='a'><glyph d='M0'/></font></defs><text>Hi</text></svg>"
        ));
    }
}
