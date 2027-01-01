//! Builds the page of an export: one `index.html` with core, all libraries and their files inside.
//! The media files of the content stay separate and lie next to the page.

use crate::brand::brand_css;
use crate::css::process_stylesheet;
use crate::formulas;
use crate::inline::{guard_script, guard_style, notice, script_json};
use crate::later_files::later_files;
use crate::licenses::LicenseTexts;
use crate::scorm::escape_xml;
use crate::{ExportError, ExportOptions, Result};
use h5p_core::compat;
use h5p_core::defaults::default_client_l10n;
use h5p_core::libraries::{InstalledLibrary, LibraryStore};
use h5p_core::manifest::{CoreAssetManifest, H5pAssetPaths};
use h5p_core::package::player_root_libraries;
use h5p_core::paths::is_plain_relative_path;
use h5p_core::types::{H5pJson, LibraryId};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;
use uuid::Uuid;

/// Settings that are only known where the page is open; runs before core starts the content.
const PAGE_SCRIPT: &str = include_str!("../assets/export_page.js");
/// Hands the embedded library files to the libraries.
const LIBRARY_FILES_SCRIPT: &str = include_str!("../assets/library_files.js");

const DEFAULT_MAX_WIDTH: u32 = 1200;

#[derive(Debug)]
pub struct BundledExport {
    pub html: String,
    /// Media files of the content, relative to its folder: sorted, `/` as separator.
    pub content_files: Vec<String>,
    pub title: String,
    pub language: String,
    pub author: String,
    /// New for every export.
    pub content_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateKind {
    HtmlExternal,
    Scorm12,
}

impl TemplateKind {
    /// Where the media files lie, seen from the page.
    fn media_prefix(self) -> &'static str {
        match self {
            Self::HtmlExternal => "index/",
            Self::Scorm12 => "",
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_export_bundle(
    assets: &H5pAssetPaths,
    manifest: &CoreAssetManifest,
    h5p_json: &H5pJson,
    content_json: &Value,
    content_dir: &Path,
    library_view: &HashMap<LibraryId, InstalledLibrary>,
    options: &ExportOptions,
    template: TemplateKind,
) -> Result<BundledExport> {
    let main_id = h5p_json.main_library_id().ok_or_else(|| {
        ExportError::InvalidContent("the package has no main library".to_string())
    })?;
    let roots = player_root_libraries(h5p_json, &main_id, content_json, library_view);
    let (libraries, missing) =
        LibraryStore::collect_dependencies(library_view, &roots, false, false);
    if !missing.is_empty() {
        let names: Vec<String> = missing.iter().map(LibraryId::ubername).collect();
        return Err(ExportError::MissingLibraries(names.join(", ")));
    }
    let main_library = LibraryStore::resolve(library_view, &main_id)
        .ok_or_else(|| ExportError::MissingLibraries(main_id.ubername()))?;

    let title = non_blank(&h5p_json.title).unwrap_or("Untitled H5P");
    let language = non_blank(&options.language)
        .or_else(|| non_blank(&h5p_json.language))
        .unwrap_or("en")
        .trim();
    // Starts with a letter, so it can stand in ids, selectors and names as it is.
    let content_id = format!("h5p{}", Uuid::new_v4().simple());

    let mut params = content_json.clone();
    let mut content_files = BTreeSet::new();
    link_media(
        &mut params,
        content_dir,
        template.media_prefix(),
        &mut content_files,
    );

    // Core removes the rights button by itself when the content states no rights.
    let show_embed = options.show_embed && template == TemplateKind::HtmlExternal;
    let l10n_dir = assets.core_dir.parent().map(|dir| dir.join("l10n"));
    let display_options = json!({
        "frame": options.show_rights || show_embed,
        "copyright": options.show_rights,
        "embed": show_embed,
        "export": false,
        "copy": false,
        "icon": false
    });
    let content = json!({
        "library": main_library.id.ubername(),
        "jsonContent": serde_json::to_string(&params)?,
        "metadata": h5p_json.to_editor_metadata(),
        "fullScreen": if main_library.meta.supports_fullscreen() { "1" } else { "0" },
        "styles": [],
        "scripts": [],
        // Core joins the two codes; a missing one would show up as "undefined".
        "embedCode": "",
        "resizeCode": "",
        "displayOptions": display_options
    });
    let content_key = format!("cid-{content_id}");
    // No `user`, no `saveFreq`, no statistics: core and the libraries then send and store nothing.
    // Core reads an address without protocol wrongly; the page script adds what depends on it.
    let mut integration = json!({
        "url": ".",
        "ajax": {},
        "postUserStatistics": false,
        "saveFreq": false,
        "hubIsEnabled": false,
        "fullscreenDisabled": 0,
        "core": { "styles": [], "scripts": [] },
        "loadedJs": [],
        "loadedCss": [],
        "libraryDirectories": replaced_versions(&roots, &libraries, library_view),
        "l10n": { "H5P": default_client_l10n(l10n_dir.as_deref(), language) },
        "contents": { content_key: content }
    });
    if let Some(config) = formulas::library_config(&libraries) {
        integration["libraryConfig"] = config;
    }

    let mut head = Head::default();
    head.script(&format!("H5PIntegration = {};", script_json(&integration)?));
    head.add_core(assets, manifest)?;
    let mut licenses = LicenseTexts::default();
    licenses.add_folder("H5P core", &assets.core_dir);
    let mut files = BTreeMap::new();
    for library in &libraries {
        head.add_library(library, &mut files)?;
        licenses.add_folder(&library.id.ubername(), &library.dir);
    }

    head.style(&layout_css(options, show_embed));
    if let Some(css) = options.extra_css.as_deref().and_then(non_blank) {
        head.style(css);
    }
    if let Some(css) = brand_css(
        options.brand_color.as_deref(),
        options.brand_font.as_deref(),
    )? {
        head.style(&css);
    }

    if !files.is_empty() {
        head.script(&format!(
            "var h5pStudioLibraryFiles={};",
            script_json(&files)?
        ));
        head.script(LIBRARY_FILES_SCRIPT);
    }
    head.script(PAGE_SCRIPT);
    if template == TemplateKind::Scorm12 {
        for file in ["SCORM_API_wrapper.js", "h5p-adaptor.js"] {
            head.scripts
                .push_str(&format!("<script src=\"{file}\"></script>\n"));
        }
    }

    // Core looks for `.h5p-content` in the body. The class of the root element is the one of the
    // document core writes into its own frame.
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"{lang}\" class=\"h5p-iframe\">\n<head>\n\
         <meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title}</title>\n{styles}{scripts}</head>\n<body>\n\
         <div id=\"h5p-studio-page\"><div class=\"h5p-content\" data-content-id=\"{content_id}\"></div></div>\n\
         </body>\n</html>\n{licenses}",
        lang = escape_xml(language),
        title = escape_xml(title),
        styles = head.styles,
        scripts = head.scripts,
        licenses = licenses.into_comment(),
    );

    Ok(BundledExport {
        html,
        content_files: content_files.into_iter().collect(),
        title: title.to_string(),
        language: language.to_string(),
        author: first_author(h5p_json).unwrap_or_else(|| "H5P Studio".to_string()),
        content_id,
    })
}

fn non_blank(text: &str) -> Option<&str> {
    (!text.trim().is_empty()).then_some(text)
}

fn first_author(h5p_json: &H5pJson) -> Option<String> {
    h5p_json
        .authors
        .as_ref()?
        .as_array()?
        .iter()
        .filter_map(|author| author.get("name").and_then(Value::as_str))
        .find_map(non_blank)
        .map(|name| name.trim().to_string())
}

/// The elements of the head. Every script and stylesheet gets its own element: an unfinished
/// statement, comment or rule at the end of one can't reach the next, and an `@import` stays at the
/// start of its stylesheet, where it has to be.
#[derive(Default)]
struct Head {
    styles: String,
    scripts: String,
}

impl Head {
    fn style(&mut self, css: &str) {
        self.styles.push_str("<style>\n");
        self.styles.push_str(&guard_style(css));
        self.styles.push_str("\n</style>\n");
    }

    fn script(&mut self, code: &str) {
        self.scripts.push_str("<script>\n");
        self.scripts.push_str(&guard_script(code));
        self.scripts.push_str("\n</script>\n");
    }

    fn add_core(&mut self, assets: &H5pAssetPaths, manifest: &CoreAssetManifest) -> Result<()> {
        let read = |rel: &str| {
            let text = read_text(&assets.core_dir.join(rel), &format!("H5P core: {rel}"))?;
            Ok::<_, ExportError>(compat::apply_core(rel, &text).unwrap_or(text))
        };
        let core_notice = |rel: &str| {
            notice(
                rel,
                &format!("H5P core {}", manifest.h5p_version),
                Some("Joubel and contributors"),
                Some("GPL version 3 (GNU General Public License)"),
            )
        };
        for rel in &manifest.core_styles {
            let css = process_stylesheet(&assets.core_dir, rel, &read(rel)?, &mut HashSet::new());
            self.style(&(core_notice(rel) + &css));
        }
        for rel in &manifest.player_core_scripts {
            self.script(&(core_notice(rel) + &read(rel)?));
        }
        Ok(())
    }

    /// Adds the preloaded files of a library to the page, and to `files` what its scripts may ask
    /// for later, by folder and path.
    fn add_library(
        &mut self,
        library: &InstalledLibrary,
        files: &mut BTreeMap<String, String>,
    ) -> Result<()> {
        let folder = library.id.folder_name();
        let library_notice = |rel: &str| {
            let version = format!("{}.{}", library.id.ubername(), library.meta.patch_version);
            notice(
                rel,
                &version,
                library.meta.author.as_deref(),
                library.meta.license.as_deref(),
            )
        };
        let read = |listed: &str| {
            let name = format!("{folder}/{listed}");
            let rel = listed.trim_start_matches("./").trim_start_matches('/');
            if !is_plain_relative_path(rel) {
                return Err(ExportError::MissingAsset(name));
            }
            let text = read_text(&library.dir.join(rel), &name)?;
            let text = compat::apply_library(&library.id.machine_name, rel, &text).unwrap_or(text);
            Ok((rel.to_string(), text))
        };

        let mut preloaded = HashSet::new();
        let mut in_styles = HashSet::new();
        for asset in &library.meta.preloaded_css {
            let (rel, text) = read(&asset.path)?;
            if preloaded.insert(rel.clone()) {
                let css = process_stylesheet(&library.dir, &rel, &text, &mut in_styles);
                self.style(&(library_notice(&rel) + &css));
            }
        }
        let mut scripts = Vec::new();
        for asset in &library.meta.preloaded_js {
            let (rel, text) = read(&asset.path)?;
            if preloaded.insert(rel.clone()) {
                self.script(&(library_notice(&rel) + &text));
                scripts.push(text);
            }
        }

        for (rel, url) in later_files(library, &preloaded, in_styles, scripts) {
            files.insert(format!("{folder}/{rel}"), url);
        }
        Ok(())
    }
}

/// Text of a file the page can't do without. Bytes that are not UTF-8 are replaced, as a browser
/// does it. A byte order mark is only allowed at the start of a file, and here a comment comes
/// first.
fn read_text(path: &Path, name: &str) -> Result<String> {
    let bytes = fs::read(path).map_err(|e| {
        tracing::warn!(file = %path.display(), "Can't read a file for the export: {e}");
        ExportError::MissingAsset(name.to_string())
    })?;
    Ok(String::from_utf8_lossy(&bytes)
        .trim_start_matches('\u{feff}')
        .to_string())
}

/// Folder names of requested library versions that are not installed, with the version used instead.
/// Core looks here when a library asks for its folder.
fn replaced_versions(
    roots: &[LibraryId],
    libraries: &[InstalledLibrary],
    view: &HashMap<LibraryId, InstalledLibrary>,
) -> BTreeMap<String, String> {
    let dependencies = libraries
        .iter()
        .flat_map(|library| &library.meta.preloaded_dependencies)
        .map(|dependency| dependency.id());
    roots
        .iter()
        .cloned()
        .chain(dependencies)
        .filter_map(|id| {
            let used = LibraryStore::resolve(view, &id)?;
            (used.id != id).then(|| (id.folder_name(), used.id.folder_name()))
        })
        .collect()
}

/// Points every `path` that names an existing local file to where the export puts that file, and
/// collects the files.
fn link_media(value: &mut Value, content_dir: &Path, prefix: &str, files: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(path)) = map.get_mut("path") {
                if let Some(file) = local_media(path, content_dir) {
                    *path = format!("{prefix}{}", escape_url_path(&file));
                    files.insert(file);
                }
            }
            for child in map.values_mut() {
                link_media(child, content_dir, prefix, files);
            }
        }
        Value::Array(items) => {
            for child in items {
                link_media(child, content_dir, prefix, files);
            }
        }
        _ => {}
    }
}

/// The content file a `path` names, relative to the content folder. Addresses with a protocol
/// contain a colon and are no plain relative paths.
fn local_media(path: &str, content_dir: &Path) -> Option<String> {
    if path.starts_with("//") {
        return None;
    }
    let file = path.trim_start_matches('/');
    let file = file.strip_suffix("#tmp").unwrap_or(file);
    (is_plain_relative_path(file) && content_dir.join(file).is_file()).then(|| file.to_string())
}

/// In an address these characters of a file name would mean something else. The browser escapes
/// all others by itself.
fn escape_url_path(file: &str) -> String {
    file.replace('%', "%25")
        .replace('#', "%23")
        .replace('?', "%3F")
}

/// The margins are padding: they count for the height core reports when the page is in a frame.
/// `content-box` keeps them out of the maximum width.
fn layout_css(options: &ExportOptions, show_embed: bool) -> String {
    let mut css = format!(
        "#h5p-studio-page {{ box-sizing: content-box; margin: 0 auto; padding: {}px {}px; }}\n",
        options.margin_y, options.margin_x
    );
    if options.restrict_width_and_center {
        let width = options.max_width.unwrap_or(DEFAULT_MAX_WIDTH);
        css.push_str(&format!("#h5p-studio-page {{ max-width: {width}px; }}\n"));
    }
    if show_embed {
        // The advanced part offers a script for the outer page, which an export does not have.
        css.push_str(".h5p-embed-dialog .h5p-expander { display: none; }\n");
    }
    css
}
