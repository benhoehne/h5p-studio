use crate::brand::brand_css;
use crate::css::process_stylesheet;
use crate::{ExportError, ExportOptions, Result};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use h5p_core::compat;
use h5p_core::defaults::default_client_l10n;
use h5p_core::libraries::{InstalledLibrary, LibraryStore};
use h5p_core::manifest::{CoreAssetManifest, H5pAssetPaths};
use h5p_core::package::{find_libraries_in_params, find_missing_addons};
use h5p_core::paths::is_plain_relative_path;
use h5p_core::types::{H5pJson, LibraryId};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

const LOAD_FILE_OVERRIDES_JS: &str = include_str!("../assets/load_file_overrides.js");

pub struct BundledExport {
    pub html: String,
    pub content_files: Vec<String>,
    pub title: String,
    pub language: String,
    pub author: String,
    pub content_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateKind {
    HtmlExternal,
    Scorm12,
}

fn escape_script_tag(js: &str) -> String {
    js.replace("</script", "<\\/script")
        .replace("</SCRIPT", "<\\/SCRIPT")
}

fn escape_json_for_script(raw: &str) -> String {
    raw.replace("</", "<\\/")
}

fn is_local_content_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    !(lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || lower.starts_with("//"))
}

fn collect_and_prefix_content_files(
    val: &mut Value,
    content_dir: &Path,
    prefix: Option<&str>,
    collected: &mut BTreeSet<String>,
) {
    match val {
        Value::Object(map) => {
            if let Some(Value::String(p)) = map.get_mut("path") {
                if is_local_content_path(p) {
                    let trimmed = p.trim_start_matches('/');
                    let clean = trimmed.strip_suffix("#tmp").unwrap_or(trimmed);
                    if is_plain_relative_path(clean) && content_dir.join(clean).is_file() {
                        collected.insert(clean.to_string());
                        if let Some(pref) = prefix.filter(|s| !s.is_empty()) {
                            *p = format!("{pref}/{clean}");
                        } else {
                            *p = clean.to_string();
                        }
                    }
                }
            }
            for v in map.values_mut() {
                collect_and_prefix_content_files(v, content_dir, prefix, collected);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_and_prefix_content_files(v, content_dir, prefix, collected);
            }
        }
        _ => {}
    }
}

fn collect_unused_library_resources(
    deps: &[InstalledLibrary],
    used_by_lib: &HashMap<LibraryId, HashSet<String>>,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for lib in deps {
        let folder = lib.id.folder_name();
        let used = used_by_lib.get(&lib.id);
        for entry in WalkDir::new(&lib.dir).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(rel_path) = entry.path().strip_prefix(&lib.dir) else {
                continue;
            };
            let rel = rel_path.to_string_lossy().replace('\\', "/");
            if used.is_some_and(|s| s.contains(&rel)) {
                continue;
            }
            if rel.starts_with("language/")
                || rel == "semantics.json"
                || rel == "icon.svg"
                || rel == "upgrades.js"
                || rel == "presave.js"
                || (rel == "library.json" && !folder.starts_with("H5P.Timeline-"))
            {
                continue;
            }
            let mime = mime_guess::from_path(entry.path())
                .first_or_octet_stream()
                .essence_str()
                .to_string();
            let keep = rel.ends_with(".js")
                || rel.ends_with(".css")
                || rel.ends_with(".json")
                || ((mime.starts_with("audio/")
                    || mime.starts_with("video/")
                    || mime.starts_with("image/"))
                    && !rel.to_ascii_lowercase().contains("font"));
            if !keep {
                continue;
            }
            if let Ok(bytes) = fs::read(entry.path()) {
                out.insert(
                    format!("{folder}/{rel}"),
                    format!("data:{mime};base64,{}", B64.encode(bytes)),
                );
            }
        }
    }
    out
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
    let main_id = h5p_json
        .main_library_id()
        .ok_or_else(|| ExportError::InvalidContent("Package has no mainLibrary".into()))?;

    let mut roots: HashSet<LibraryId> = h5p_json
        .preloaded_dependencies
        .iter()
        .map(|d| d.id())
        .collect();
    find_libraries_in_params(content_json, &mut roots);
    let addons = find_missing_addons(content_json, library_view, &roots);
    roots.extend(addons);
    let mut root_vec: Vec<LibraryId> = roots.into_iter().collect();
    root_vec.push(main_id.clone());

    let (ordered_deps, missing) =
        LibraryStore::collect_dependencies(library_view, &root_vec, false, false);
    if !missing.is_empty() {
        let names = missing
            .iter()
            .map(|id| id.folder_name())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(ExportError::MissingLibraries(names));
    }

    let resolved_main = LibraryStore::resolve(library_view, &main_id)
        .map(|l| l.id.clone())
        .unwrap_or(main_id.clone());
    let supports_fullscreen =
        LibraryStore::resolve(library_view, &resolved_main).is_some_and(|l| {
            matches!(
                l.meta.fullscreen,
                Some(Value::Number(ref n)) if n.as_u64() == Some(1)
            ) || matches!(l.meta.fullscreen, Some(Value::Bool(true)))
        });

    let mut used_by_lib: HashMap<LibraryId, HashSet<String>> = HashMap::new();
    let mut core_used: HashSet<String> = HashSet::new();

    let mut scripts_bundle = String::new();
    for rel in &manifest.player_core_scripts {
        let p = assets.core_dir.join(rel);
        let text = fs::read_to_string(&p).map_err(|e| {
            ExportError::MissingAsset(format!("Core script `{rel}` ({}): {e}", p.display()))
        })?;
        scripts_bundle.push_str(&format!(
            "/*!@license {rel} by Joubel and other contributors, licensed under GNU GENERAL PUBLIC LICENSE Version 3*/\n"
        ));
        scripts_bundle.push_str(&escape_script_tag(&text));
        scripts_bundle.push_str(";\n");
    }

    for dep in &ordered_deps {
        let folder = dep.id.folder_name();
        let author = dep.meta.author.as_deref().unwrap_or("unknown");
        let license = dep.meta.license.as_deref().unwrap_or("unknown license");
        let used = used_by_lib.entry(dep.id.clone()).or_default();
        for js in &dep.meta.preloaded_js {
            used.insert(js.path.clone());
            let p = dep
                .safe_file_path(&js.path)
                .map_err(|e| ExportError::MissingAsset(format!("{folder}/{}: {e}", js.path)))?;
            let text = fs::read_to_string(&p)
                .map_err(|e| ExportError::MissingAsset(format!("{folder}/{}: {e}", js.path)))?;
            let text = compat::apply_library(&dep.id.machine_name, &js.path, &text).unwrap_or(text);
            scripts_bundle.push_str(&format!(
                "/*!@license {folder}/{} by {author} licensed under {license}*/\n",
                js.path
            ));
            scripts_bundle.push_str(&escape_script_tag(&text));
            scripts_bundle.push_str(";\n");
        }
    }
    scripts_bundle.push_str("H5P.getPath=function(path){return path;};\n");

    let mut styles_bundle = String::new();
    for rel in &manifest.core_styles {
        let p = assets.core_dir.join(rel);
        let text = fs::read_to_string(&p).map_err(|e| {
            ExportError::MissingAsset(format!("Core style `{rel}` ({}): {e}", p.display()))
        })?;
        styles_bundle.push_str(&format!(
            "/*!@license {rel} by Joubel and other contributors, licensed under GNU GENERAL PUBLIC LICENSE Version 3*/\n"
        ));
        styles_bundle.push_str(&process_stylesheet(
            &assets.core_dir,
            rel,
            &text,
            &mut core_used,
        ));
        styles_bundle.push('\n');
    }

    for dep in &ordered_deps {
        let folder = dep.id.folder_name();
        let author = dep.meta.author.as_deref().unwrap_or("unknown");
        let license = dep.meta.license.as_deref().unwrap_or("unknown license");
        let used = used_by_lib.entry(dep.id.clone()).or_default();
        for css in &dep.meta.preloaded_css {
            used.insert(css.path.clone());
            let p = dep
                .safe_file_path(&css.path)
                .map_err(|e| ExportError::MissingAsset(format!("{folder}/{}: {e}", css.path)))?;
            let text = fs::read_to_string(&p)
                .map_err(|e| ExportError::MissingAsset(format!("{folder}/{}: {e}", css.path)))?;
            // The same serve-time fixes the app's player gets (see `h5p_core::compat`).
            let text =
                compat::apply_library(&dep.id.machine_name, &css.path, &text).unwrap_or(text);
            styles_bundle.push_str(&format!(
                "/*!@license {folder}/{} by {author} licensed under {license}*/\n",
                css.path
            ));
            styles_bundle.push_str(&process_stylesheet(&dep.dir, &css.path, &text, used));
            styles_bundle.push('\n');
        }
    }

    let unused_resources = collect_unused_library_resources(&ordered_deps, &used_by_lib);
    if !unused_resources.is_empty() {
        let json_map = escape_json_for_script(&serde_json::to_string(&unused_resources)?);
        scripts_bundle.push_str(&format!(
            "var furtherH5PInlineResources={json_map};\n{LOAD_FILE_OVERRIDES_JS}\n"
        ));
    }

    render_export_html(
        assets,
        h5p_json,
        content_json,
        content_dir,
        &resolved_main,
        supports_fullscreen,
        &scripts_bundle,
        &styles_bundle,
        options,
        template,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_export_html(
    assets: &H5pAssetPaths,
    h5p_json: &H5pJson,
    content_json: &Value,
    content_dir: &Path,
    resolved_main: &LibraryId,
    supports_fullscreen: bool,
    scripts_bundle: &str,
    styles_bundle: &str,
    options: &ExportOptions,
    template: TemplateKind,
) -> Result<BundledExport> {
    let mut patched_params = content_json.clone();
    let mut content_files_set = BTreeSet::new();
    let media_prefix = match template {
        TemplateKind::HtmlExternal => Some("index"),
        TemplateKind::Scorm12 => None,
    };
    collect_and_prefix_content_files(
        &mut patched_params,
        content_dir,
        media_prefix,
        &mut content_files_set,
    );
    let content_files: Vec<String> = content_files_set.into_iter().collect();

    let mut custom_css = String::new();
    if let Some(extra) = options
        .extra_css
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        custom_css.push_str(extra);
        custom_css.push('\n');
    }
    if let Some(brand) = brand_css(
        options.brand_color.as_deref(),
        options.brand_font.as_deref(),
    )? {
        custom_css.push_str(&brand);
    }

    let content_id = uuid::Uuid::new_v4().simple().to_string();
    let content_key = format!("cid-{content_id}");
    let l10n_dir = assets.core_dir.parent().map(|p| p.join("l10n"));
    let lang = if options.language.trim().is_empty() {
        h5p_json.language.clone()
    } else {
        options.language.trim().to_string()
    };
    let show_embed = matches!(template, TemplateKind::HtmlExternal) && options.show_embed;
    let show_frame = options.show_rights || show_embed;

    let integration = json!({
        "baseUrl": ".",
        "url": ".",
        "libraryUrl": "",
        "postUserStatistics": false,
        "saveFreq": false,
        "ajax": { "setFinished": "", "contentUserData": "" },
        "l10n": { "H5P": default_client_l10n(l10n_dir.as_deref(), &lang) },
        "contents": {
            content_key: {
                "library": resolved_main.ubername(),
                "jsonContent": serde_json::to_string(&patched_params)?,
                "fullScreen": if supports_fullscreen { "1" } else { "0" },
                "contentUrl": ".",
                "url": ".",
                "metadata": h5p_json.to_editor_metadata(),
                "displayOptions": {
                    "frame": show_frame,
                    "export": false,
                    "embed": show_embed,
                    "copyright": options.show_rights,
                    "icon": false,
                    "copy": false
                }
            }
        }
    });
    let integration_json = escape_json_for_script(&serde_json::to_string(&integration)?);

    let html = format_document_html(
        template,
        &lang,
        &content_id,
        &integration_json,
        scripts_bundle,
        styles_bundle,
        &custom_css,
        options,
    );

    let author = h5p_json
        .authors
        .as_ref()
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .and_then(|a| a.get("name"))
        .and_then(|n| n.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("H5P Studio")
        .to_string();
    let title = if h5p_json.title.trim().is_empty() {
        "Untitled H5P".to_string()
    } else {
        h5p_json.title.clone()
    };

    Ok(BundledExport {
        html,
        content_files,
        title,
        language: lang,
        author,
        content_id,
    })
}

#[allow(clippy::too_many_arguments)]
fn format_document_html(
    template: TemplateKind,
    lang: &str,
    content_id: &str,
    integration_json: &str,
    scripts_bundle: &str,
    styles_bundle: &str,
    custom_css: &str,
    options: &ExportOptions,
) -> String {
    let margin_style = format!("margin: {}px {}px;", options.margin_y, options.margin_x);
    let (flex_style, width_style) = if options.restrict_width_and_center {
        let max_w = options.max_width.unwrap_or(1200);
        (
            "display: flex; justify-content: center;".to_string(),
            format!("max-width:{max_w}px;width:100%;"),
        )
    } else {
        (String::new(), "width:100%;".to_string())
    };
    let custom_style_tag = if custom_css.trim().is_empty() {
        String::new()
    } else {
        format!(
            "\n  <style>{}</style>",
            custom_css.replace("</style", "<\\/style")
        )
    };

    match template {
        TemplateKind::HtmlExternal => format!(
            "<!doctype html>\n<html class=\"h5p-iframe\" lang=\"{lang}\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <script>H5PIntegration = {integration_json};\n  if (new URLSearchParams(window.location.search).get('embed') === 'true') {{ H5PIntegration.contents['cid-{content_id}'].displayOptions.embed = false; }} else {{ H5PIntegration.contents['cid-{content_id}'].embedCode = '<iframe src=\"' + window.location.protocol + '//' + window.location.host + window.location.pathname + '?embed=true' + '\" width=\":w\" height=\":h\" frameborder=\"0\" allowfullscreen=\"allowfullscreen\"></iframe>'; H5PIntegration.contents['cid-{content_id}'].resizeCode = ''; }}\n  {scripts_bundle}</script>\n  <style>{styles_bundle}</style>{custom_style_tag}\n</head>\n<body>\n  <div style=\"{margin_style}{flex_style}\">\n    <div style=\"{width_style}\" class=\"h5p-content lag\" data-content-id=\"{content_id}\"></div>\n  </div>\n</body>\n</html>"
        ),
        TemplateKind::Scorm12 => format!(
            "<!doctype html>\n<html class=\"h5p-iframe\" lang=\"{lang}\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <script>H5PIntegration = {integration_json};\n  {scripts_bundle}</script>\n  <script type=\"text/javascript\" src=\"SCORM_API_wrapper.js\"></script>\n  <script type=\"text/javascript\" src=\"h5p-adaptor.js\"></script>\n  <style>{styles_bundle}</style>{custom_style_tag}\n</head>\n<body>\n  <div style=\"{margin_style}{flex_style}\">\n    <div style=\"{width_style}\" class=\"h5p-content lag\" data-content-id=\"{content_id}\"></div>\n  </div>\n</body>\n</html>"
        ),
    }
}
