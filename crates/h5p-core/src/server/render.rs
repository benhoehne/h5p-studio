use crate::defaults::{
    default_client_l10n, default_copyright_semantics, default_metadata_semantics,
};
use crate::libraries::LibraryStore;
use crate::package::{find_libraries_in_params, find_missing_addons};
use crate::server::AppState;
use crate::types::LibraryId;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;

#[derive(Debug, Deserialize, Default)]
pub struct RenderQuery {
    pub lang: Option<String>,
}

fn escape_json_for_script(raw: &str) -> String {
    raw.replace("</", "<\\/")
}

fn build_content_user_data(
    user_data: &std::collections::HashMap<(String, String), crate::session::UserDataEntry>,
) -> serde_json::Value {
    let preloaded: Vec<(usize, &str, &str)> = user_data
        .iter()
        .filter(|(_, entry)| entry.preload)
        .map(|((sub_id, data_type), entry)| {
            let idx = sub_id.parse::<usize>().unwrap_or(0);
            (idx, data_type.as_str(), entry.data.as_str())
        })
        .collect();

    if preloaded.is_empty() {
        return json!([{ "state": "{}" }]);
    }

    let max_idx = preloaded.iter().map(|(idx, _, _)| *idx).max().unwrap_or(0);
    let mut slots: Vec<serde_json::Map<String, serde_json::Value>> =
        vec![serde_json::Map::new(); max_idx + 1];
    for (idx, data_type, data) in preloaded {
        slots[idx].insert(
            data_type.to_string(),
            serde_json::Value::String(data.to_string()),
        );
    }
    serde_json::Value::Array(slots.into_iter().map(serde_json::Value::Object).collect())
}

fn client_error_reporter_script(url_prefix: &str, session_id: &str, source: &str) -> String {
    format!(
        r#"<script>(function(){{var endpoint="{url_prefix}/h5p/client-log/{session_id}";function send(msg,url,line){{try{{fetch(endpoint,{{method:"POST",headers:{{"Content-Type":"application/json"}},body:JSON.stringify({{source:"{source}",message:String(msg||"Unknown error"),url:url?String(url):null,line:typeof line==="number"?line:null}}),keepalive:true}}).catch(function(){{}});}}catch(_){{}}}}window.__h5pReportClientError=send;window.addEventListener("error",function(e){{var targetUrl=e.target&&(e.target.src||e.target.href);var msg=e.message||(e.error&&e.error.message)||(targetUrl?"Failed to load "+targetUrl:"Script error");send(msg,e.filename||targetUrl||location.href,typeof e.lineno==="number"?e.lineno:null);}},true);window.addEventListener("unhandledrejection",function(e){{var r=e.reason;var m=r&&r.message?r.message:String(r||"Unhandled promise rejection");send(m,location.href,null);}});}})();</script>"#
    )
}

fn resolve_editor_language(editor_dir: &std::path::Path, requested: &str) -> String {
    let norm = requested.trim().replace('_', "-").to_ascii_lowercase();
    if !norm.is_empty() && norm.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        if editor_dir.join(format!("language/{norm}.js")).is_file() {
            return norm;
        }
        if let Some((base, _)) = norm.split_once('-') {
            if editor_dir.join(format!("language/{base}.js")).is_file() {
                return base.to_string();
            }
        }
    }
    "en".to_string()
}

/// Default MathJax 2 settings of the legacy `H5P.MathDisplay` (<= 1.0.x, `scripts/mathdisplay.js`).
/// Legacy versions do not merge their defaults into a supplied renderer config, so it must be complete.
/// MathJax 2 reads `ignoreClass` as a regular expression. In the editor, CKEditor 5 edits text in a
/// `.ck-editor__editable` element next to the hidden `.ckeditor` field, so both are ignored there:
/// formulas in a text field being edited must stay plain LaTeX.
fn legacy_math_display_mathjax_config(for_editor: bool) -> serde_json::Value {
    let ignore_class = if for_editor {
        "ckeditor|ck-editor__editable"
    } else {
        "ckeditor"
    };
    json!({
        "extensions": ["tex2jax.js"],
        "showMathMenu": false,
        "jax": ["input/TeX", "output/CommonHTML"],
        "tex2jax": { "ignoreClass": ignore_class },
        "messageStyle": "none"
    })
}

/// `H5PIntegration.libraryConfig` that points a legacy `H5P.MathDisplay` at the bundled local
/// MathJax 2 instead of cdnjs, so formulas render offline. A MathDisplay counts as legacy only when
/// it preloads `scripts/mathdisplay.js` (the script that reads `renderer.mathjax.src`). Newer
/// versions (`dist/h5p-math-display.js`) bundle MathJax 3 and must be left alone: they would merge
/// a MathJax 2 config into their MathJax 3 config. Any unknown layout is left alone too. Returns
/// `None` when the content has no legacy MathDisplay or no local MathJax is available.
fn math_display_library_config<'a>(
    state: &AppState,
    libs: impl IntoIterator<Item = &'a crate::libraries::InstalledLibrary>,
    for_editor: bool,
) -> Option<serde_json::Value> {
    state.workspace.assets.mathjax_dir.as_ref()?;
    let legacy = libs.into_iter().any(|l| {
        l.id.machine_name == "H5P.MathDisplay"
            && l.meta
                .preloaded_js
                .iter()
                .any(|js| js.path == "scripts/mathdisplay.js")
    });
    legacy.then(|| {
        json!({ "H5P.MathDisplay": { "renderer": { "mathjax": {
            "src": state.prefixed("/h5p/mathjax/MathJax.js"),
            "config": legacy_math_display_mathjax_config(for_editor)
        } } } })
    })
}

pub async fn render_player(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
    Query(q): Query<RenderQuery>,
) -> Response {
    let Ok(session_arc) = state.workspace.get_session(&session_id) else {
        return (StatusCode::NOT_FOUND, "Session not found").into_response();
    };
    let manifest = &state.workspace.manifest;
    let ver = &manifest.h5p_version;
    let l10n_dir = state
        .workspace
        .assets
        .core_dir
        .parent()
        .map(|p| p.join("l10n"));
    let lang = resolve_editor_language(
        &state.workspace.assets.editor_dir,
        q.lang.as_deref().unwrap_or("en"),
    );

    let (h5p_json, content_json, view, user_data) = {
        let s = session_arc.read();
        (
            s.h5p_json.clone(),
            s.content_json.clone(),
            std::sync::Arc::clone(&s.library_view),
            s.user_data.clone(),
        )
    };

    let Some(main_id) = h5p_json.main_library_id() else {
        return Html(
            "<!doctype html><html><body style='font-family:-apple-system,sans-serif;padding:2rem;color:#666'>\
            <p>Select a content type in the Editor to preview it here.</p></body></html>"
                .to_string(),
        )
        .into_response();
    };

    let mut roots: HashSet<LibraryId> = h5p_json
        .preloaded_dependencies
        .iter()
        .map(|d| d.id())
        .collect();
    find_libraries_in_params(&content_json, &mut roots);
    let addons = find_missing_addons(&content_json, &view, &roots);
    roots.extend(addons);
    let mut root_vec: Vec<LibraryId> = roots.into_iter().collect();
    root_vec.push(main_id.clone());

    let (ordered_libs, missing_libs) =
        LibraryStore::collect_dependencies(&view, &root_vec, false, false);
    for id in &missing_libs {
        tracing::warn!(session_id = %session_id, library = %id, "Missing library while rendering player");
    }
    let main_lib_meta = LibraryStore::resolve(&view, &main_id);
    let resolved_main_id = main_lib_meta
        .map(|l| l.id.clone())
        .unwrap_or_else(|| main_id.clone());
    let supports_fullscreen = main_lib_meta
        .map(|l| l.meta.supports_fullscreen())
        .unwrap_or(false);

    let core_styles: Vec<String> = manifest
        .core_styles
        .iter()
        .map(|s| state.prefixed(&format!("/h5p/core/{s}?version={ver}")))
        .collect();
    let core_scripts: Vec<String> = manifest
        .player_core_scripts
        .iter()
        .map(|s| state.prefixed(&format!("/h5p/core/{s}?version={ver}")))
        .collect();

    let mut content_styles = Vec::new();
    let mut content_scripts = Vec::new();
    for lib in &ordered_libs {
        let dir = lib.id.folder_name();
        let lv = format!(
            "{}.{}.{}",
            lib.id.major_version, lib.id.minor_version, lib.meta.patch_version
        );
        for css in &lib.meta.preloaded_css {
            let url = state.prefixed(&format!(
                "/h5p/libraries/{session_id}/{dir}/{}?version={lv}",
                css.path
            ));
            if !content_styles.contains(&url) {
                content_styles.push(url);
            }
        }
        for js in &lib.meta.preloaded_js {
            let url = state.prefixed(&format!(
                "/h5p/libraries/{session_id}/{dir}/{}?version={lv}",
                js.path
            ));
            if !content_scripts.contains(&url) {
                content_scripts.push(url);
            }
        }
    }

    let content_user_data = build_content_user_data(&user_data);
    let content_key = format!("cid-{session_id}");
    let mut integration = json!({
        "url": state.prefixed("/h5p"),
        "urlLibraries": state.prefixed(&format!("/h5p/libraries/{session_id}")),
        "user": { "name": "H5P Studio", "mail": "studio@localhost" },
        "postUserStatistics": false,
        "saveFreq": 10,
        "hubIsEnabled": true,
        "fullscreenDisabled": 0,
        "ajaxPath": state.prefixed(&format!("/h5p/ajax/{session_id}?action=")),
        "ajax": {
            "contentUserData": state.prefixed(&format!("/h5p/content-user-data/{session_id}/:contentId/:dataType/:subContentId")),
            "setFinished": state.prefixed(&format!("/h5p/ajax/{session_id}?action=set-finished"))
        },
        "core": { "styles": core_styles, "scripts": core_scripts },
        "l10n": { "H5P": default_client_l10n(l10n_dir.as_deref(), &lang) },
        "contents": {
            content_key: {
                "library": resolved_main_id.ubername(),
                "jsonContent": serde_json::to_string(&content_json).unwrap_or_else(|_| "{}".into()),
                "fullScreen": if supports_fullscreen { "1" } else { "0" },
                "contentUrl": state.prefixed(&format!("/h5p/content/{session_id}")),
                "url": format!("http://h5p-studio.local/content/{session_id}"),
                "styles": content_styles,
                "scripts": content_scripts,
                "metadata": h5p_json.to_editor_metadata(),
                "contentUserData": content_user_data,
                "displayOptions": {
                    "frame": true, "export": false, "embed": false,
                    "copyright": true, "icon": false, "copy": false
                }
            }
        }
    });

    if let Some(cfg) = math_display_library_config(&state, &ordered_libs, false) {
        integration["libraryConfig"] = cfg;
    }

    let all_styles: Vec<String> = core_styles.into_iter().chain(content_styles).collect();
    let all_scripts: Vec<String> = core_scripts.into_iter().chain(content_scripts).collect();
    let style_tags = all_styles
        .iter()
        .map(|u| format!(r#"<link rel="stylesheet" href="{u}">"#))
        .collect::<Vec<_>>()
        .join("\n");
    let script_tags = all_scripts
        .iter()
        .map(|u| format!(r#"<script src="{u}"></script>"#))
        .collect::<Vec<_>>()
        .join("\n");
    let integration_json =
        escape_json_for_script(&serde_json::to_string(&integration).unwrap_or_default());
    let reporter_script = client_error_reporter_script(&state.url_prefix, &session_id, "player");
    let xapi_script = r#"<script>(function(){function applyWidth(w){var val=w||'100%';document.documentElement.style.setProperty('--player-max-width',val);var root=document.getElementById('player-root');if(root){root.style.maxWidth=val;}try{window.dispatchEvent(new Event('resize'));if(window.H5P&&window.H5P.jQuery){window.H5P.jQuery(window).trigger('resize');}if(window.H5P&&Array.isArray(window.H5P.instances)){for(var i=0;i<window.H5P.instances.length;i++){window.H5P.trigger(window.H5P.instances[i],'resize');}}}catch(_){}}window.addEventListener('message',function(ev){if(ev.source!==window.parent)return;var msg=ev.data;if(msg&&typeof msg==='object'&&msg.type==='h5p-set-width'){applyWidth(msg.width);requestAnimationFrame(function(){applyWidth(msg.width);});}});function attach(){if(!window.H5P||!window.H5P.externalDispatcher)return false;window.H5P.externalDispatcher.on('xAPI',function(ev){try{if(window.parent&&window.parent!==window){var stmt=ev&&ev.data&&ev.data.statement?ev.data.statement:(ev&&ev.data?ev.data:null);window.parent.postMessage({type:'h5p-xapi-event',timestamp:Date.now(),statement:stmt},'*');}}catch(_){}});return true;}if(!attach()){window.addEventListener('DOMContentLoaded',function(){attach();});}document.addEventListener('click',function(ev){try{var el=ev.target&&ev.target.closest?ev.target.closest('a[href]'):null;if(!el)return;var href=el.href||'';if((href.indexOf('https://')===0||href.indexOf('http://')===0)&&href.indexOf('http://127.0.0.1:')!==0){ev.preventDefault();if(window.parent&&window.parent!==window){window.parent.postMessage({type:'h5p-open-external',url:href},'*');}}}catch(_){}},true);})();</script>"#;

    Html(format!(
        "<!doctype html><html class=\"h5p-iframe\" lang=\"{lang}\" style=\"--player-max-width:100%\"><head><meta charset=\"utf-8\">\
        {reporter_script}{style_tags}<style>\
        html.h5p-iframe,html.h5p-iframe>body{{margin:0;padding:14px;background:#fff;box-sizing:border-box;width:100%;}}\
        html.h5p-iframe #player-root{{width:100%;max-width:var(--player-max-width,100%);margin:0 auto;box-sizing:border-box;}}\
        html.h5p-iframe.h5p-fullscreen,html.h5p-iframe.h5p-fullscreen>body{{padding:0;background:#000;}}\
        html.h5p-iframe.h5p-fullscreen #player-root{{max-width:none;}}\
        </style>\
        <script>window.H5PIntegration={integration_json};</script>{script_tags}{xapi_script}</head>\
        <body><div id=\"player-root\"><div class=\"h5p-content\" data-content-id=\"{session_id}\"></div></div></body></html>"
    ))
    .into_response()
}

const EDITOR_BRIDGE_JS: &str = include_str!("editor_bridge.js");

pub async fn render_editor(
    State(state): State<AppState>,
    AxumPath(session_id): AxumPath<String>,
    Query(q): Query<RenderQuery>,
) -> Response {
    let Ok(session_arc) = state.workspace.get_session(&session_id) else {
        return (StatusCode::NOT_FOUND, "Session not found").into_response();
    };
    let manifest = &state.workspace.manifest;
    let ver = &manifest.h5p_version;
    let l10n_dir = state
        .workspace
        .assets
        .core_dir
        .parent()
        .map(|p| p.join("l10n"));
    let lang = resolve_editor_language(
        &state.workspace.assets.editor_dir,
        q.lang.as_deref().unwrap_or("en"),
    );
    let lang_script_rel = format!("language/{lang}.js");

    let (h5p_json, content_json, library_view) = {
        let s = session_arc.read();
        (
            s.h5p_json.clone(),
            s.content_json.clone(),
            std::sync::Arc::clone(&s.library_view),
        )
    };

    let initial_library = h5p_json
        .main_library_id()
        .map(|id| id.ubername())
        .unwrap_or_default();
    let initial_params_obj = json!({
        "params": content_json,
        "metadata": h5p_json.to_editor_metadata()
    });

    let mut iframe_css: Vec<String> = manifest
        .core_styles
        .iter()
        .map(|s| state.prefixed(&format!("/h5p/core/{s}?version={ver}")))
        .collect();
    iframe_css.extend(
        manifest
            .editor_styles
            .iter()
            .map(|s| state.prefixed(&format!("/h5p/editor/{s}?version={ver}"))),
    );

    let mut iframe_js: Vec<String> = manifest
        .editor_core_scripts
        .iter()
        .map(|s| state.prefixed(&format!("/h5p/core/{s}?version={ver}")))
        .collect();
    let mut inserted_lang = false;
    for s in &manifest.editor_scripts {
        iframe_js.push(state.prefixed(&format!("/h5p/editor/{s}?version={ver}")));
        if s == "scripts/h5peditor.js" {
            iframe_js.push(state.prefixed(&format!("/h5p/editor/{lang_script_rel}?version={ver}")));
            inserted_lang = true;
        }
    }
    if !inserted_lang {
        iframe_js.push(state.prefixed(&format!("/h5p/editor/{lang_script_rel}?version={ver}")));
    }

    let mut integration = json!({
        "url": state.prefixed("/h5p"),
        "urlLibraries": state.prefixed(&format!("/h5p/libraries/{session_id}")),
        "libraryUrl": state.prefixed("/h5p/core/js"),
        "pluginCacheBuster": format!("?version={ver}"),
        "postUserStatistics": false,
        "saveFreq": false,
        "hubIsEnabled": true,
        "fullscreenDisabled": 0,
        "ajaxPath": state.prefixed(&format!("/h5p/ajax/{session_id}?action=")),
        "ajax": {
            "contentUserData": state.prefixed(&format!("/h5p/content-user-data/{session_id}/:contentId/:dataType/:subContentId")),
            "setFinished": state.prefixed(&format!("/h5p/ajax/{session_id}?action=set-finished"))
        },
        "l10n": { "H5P": default_client_l10n(l10n_dir.as_deref(), &lang) },
        "editor": {
            "ajaxPath": state.prefixed(&format!("/h5p/ajax/{session_id}?action=")),
            "apiVersion": {
                "majorVersion": manifest.core_api_major,
                "minorVersion": manifest.core_api_minor
            },
            "assets": { "css": iframe_css, "js": iframe_js },
            "copyrightSemantics": default_copyright_semantics(l10n_dir.as_deref(), &lang),
            "metadataSemantics": default_metadata_semantics(l10n_dir.as_deref(), &lang),
            "fileIcon": {
                "path": state.prefixed(&format!("/h5p/editor/images/binary-file.png?version={ver}")),
                "width": 100,
                "height": 100
            },
            "filesPath": state.prefixed(&format!("/h5p/content/{session_id}")),
            "libraryUrl": state.prefixed("/h5p/editor/"),
            "nodeVersionId": session_id,
            "language": lang,
            "enableContentHub": false
        }
    });
    // The editors of some content types load H5P.MathDisplay as an add-on (see
    // `find_editor_addons`); a legacy version needs the local MathJax here, as in the player.
    let latest_math_display = crate::libraries::LibraryStore::latest_by_machine(&library_view)
        .into_iter()
        .filter(|l| l.id.machine_name == "H5P.MathDisplay");
    if let Some(cfg) = math_display_library_config(&state, latest_math_display, true) {
        integration["libraryConfig"] = cfg;
    }

    let host_styles: Vec<String> = manifest
        .core_styles
        .iter()
        .map(|s| {
            let u = state.prefixed(&format!("/h5p/core/{s}?version={ver}"));
            format!(r#"<link rel="stylesheet" href="{u}">"#)
        })
        .collect();
    let mut host_scripts: Vec<String> = manifest
        .editor_core_scripts
        .iter()
        .map(|s| {
            let u = state.prefixed(&format!("/h5p/core/{s}?version={ver}"));
            format!(r#"<script src="{u}"></script>"#)
        })
        .collect();
    for s in &manifest.editor_host_scripts {
        let u = state.prefixed(&format!("/h5p/editor/{s}?version={ver}"));
        host_scripts.push(format!(r#"<script src="{u}"></script>"#));
    }
    let editor_lang_js = state.prefixed(&format!("/h5p/editor/{lang_script_rel}?version={ver}"));
    host_scripts.push(format!(r#"<script src="{editor_lang_js}"></script>"#));

    let integration_json =
        escape_json_for_script(&serde_json::to_string(&integration).unwrap_or_default());
    let init_obj = json!({
        "library": initial_library,
        "params": serde_json::to_string(&initial_params_obj).unwrap_or_else(|_| "{}".into())
    });
    let init_json = escape_json_for_script(&serde_json::to_string(&init_obj).unwrap_or_default());
    let reporter_script = client_error_reporter_script(&state.url_prefix, &session_id, "editor");
    let html = format!(
        "<!doctype html><html lang=\"{lang}\" style=\"--editor-max-width:100%\"><head><meta charset=\"utf-8\">\
        {reporter_script}{styles}<style>\
        html,body{{margin:0;padding:14px;background:#fff;box-sizing:border-box;font-family:-apple-system,BlinkMacSystemFont,sans-serif;}}\
        #editor-root{{width:100%;max-width:var(--editor-max-width,100%);box-sizing:border-box;margin:0 auto;background:#fff;}}\
        </style><script>window.H5PIntegration={integration_json};window.__H5P_STUDIO_INIT__={init_json};</script>\
        {scripts}</head><body><div id=\"editor-root\"><div id=\"h5p-editor-mount\">Loading H5P Editor...</div></div>\
        <script>{EDITOR_BRIDGE_JS}</script></body></html>",
        styles = host_styles.join("\n"),
        scripts = host_scripts.join("\n"),
    );

    Html(html).into_response()
}
