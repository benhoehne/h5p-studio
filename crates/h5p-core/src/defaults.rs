use serde_json::{json, Value};
use std::path::Path;

const BUILTIN_DE_L10N: &str = include_str!("l10n/de.json");
const BUILTIN_FR_L10N: &str = include_str!("l10n/fr.json");
const BUILTIN_ES_L10N: &str = include_str!("l10n/es.json");

fn normalize_lang(raw: &str) -> String {
    let norm = raw.trim().replace('_', "-").to_ascii_lowercase();
    if norm.is_empty() || !norm.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return "en".to_string();
    }
    norm
}

fn load_l10n_bundle(l10n_dir: Option<&Path>, lang: &str) -> Option<Value> {
    let norm = normalize_lang(lang);
    let base = norm.split_once('-').map(|(b, _)| b).unwrap_or(&norm);

    if let Some(dir) = l10n_dir {
        for candidate in [norm.as_str(), base] {
            let path = dir.join(format!("{candidate}.json"));
            if path.is_file() {
                if let Ok(raw) = std::fs::read_to_string(&path) {
                    if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                        return Some(val);
                    }
                }
            }
        }
    }

    let builtin = match base {
        "de" => Some(BUILTIN_DE_L10N),
        "fr" => Some(BUILTIN_FR_L10N),
        "es" => Some(BUILTIN_ES_L10N),
        _ => None,
    }?;
    serde_json::from_str::<Value>(builtin).ok()
}

fn str_from<'a>(obj: Option<&'a Value>, key: &str, fallback: &'a str) -> &'a str {
    obj.and_then(|v| v.get(key))
        .and_then(|v| v.as_str())
        .unwrap_or(fallback)
}

fn english_client_l10n() -> Value {
    json!({
        "fullscreen": "Fullscreen",
        "disableFullscreen": "Disable fullscreen",
        "download": "Download",
        "copyrights": "Rights of use",
        "embed": "Embed",
        "size": "Size",
        "showAdvanced": "Show advanced",
        "hideAdvanced": "Hide advanced",
        "advancedHelp": "Include this script on your website if you want dynamic sizing of the embedded content:",
        "copyrightInformation": "Rights of use",
        "close": "Close",
        "title": "Title",
        "author": "Author",
        "year": "Year",
        "source": "Source",
        "license": "License",
        "thumbnail": "Thumbnail",
        "noCopyrights": "No copyright information available for this content.",
        "reuse": "Reuse",
        "reuseContent": "Reuse Content",
        "reuseDescription": "Reuse this content.",
        "downloadDescription": "Download this content as a H5P file.",
        "copyrightsDescription": "View copyright information for this content.",
        "embedDescription": "View the embed code for this content.",
        "h5pDescription": "Visit H5P.org to check out more cool content.",
        "contentChanged": "This content has changed since you last used it.",
        "startingOver": "You'll be starting over.",
        "by": "by",
        "showMore": "Show more",
        "showLess": "Show less",
        "subLevel": "Sublevel",
        "confirmDialogHeader": "Confirm action",
        "confirmDialogBody": "Please confirm that you wish to proceed. This action is not reversible.",
        "cancelLabel": "Cancel",
        "confirmLabel": "Confirm",
        "licenseU": "Undisclosed",
        "licenseCCBY": "Attribution",
        "licenseCCBYSA": "Attribution-ShareAlike",
        "licenseCCBYND": "Attribution-NoDerivs",
        "licenseCCBYNC": "Attribution-NonCommercial",
        "licenseCCBYNCSA": "Attribution-NonCommercial-ShareAlike",
        "licenseCCBYNCND": "Attribution-NonCommercial-NoDerivs",
        "licenseCC40": "4.0 International",
        "licenseCC30": "3.0 Unported",
        "licenseCC25": "2.5 Generic",
        "licenseCC20": "2.0 Generic",
        "licenseCC10": "1.0 Generic",
        "licenseGPL": "General Public License",
        "licenseV3": "Version 3",
        "licenseV2": "Version 2",
        "licenseV1": "Version 1",
        "licensePD": "Public Domain",
        "licenseCC010": "CC0 1.0 Universal (CC0 1.0) Public Domain Dedication",
        "licensePDM": "Public Domain Mark",
        "licenseC": "Copyright",
        "contentType": "Content Type",
        "licenseExtras": "License Extras",
        "changes": "Changelog",
        "contentCopied": "Content is copied to the clipboard",
        "cancel": "Cancel",
        "back": "Back",
        "next": "Next",
        "saveChanges": "Save changes",
        "remove": "Remove",
        "removeImage": "Remove image",
        "add": "Add",
        "pleaseWait": "Please wait..."
    })
}

pub fn default_client_l10n(l10n_dir: Option<&Path>, lang: &str) -> Value {
    let mut base = english_client_l10n();
    if let Some(bundle) = load_l10n_bundle(l10n_dir, lang) {
        if let (Some(base_map), Some(override_map)) = (
            base.as_object_mut(),
            bundle.get("client").and_then(|v| v.as_object()),
        ) {
            for (k, v) in override_map {
                base_map.insert(k.clone(), v.clone());
            }
        }
    }
    base
}

fn cc_versions(client: &Value) -> Value {
    let c = Some(client);
    json!([
        { "value": "4.0", "label": str_from(c, "licenseCC40", "4.0 International") },
        { "value": "3.0", "label": str_from(c, "licenseCC30", "3.0 Unported") },
        { "value": "2.5", "label": str_from(c, "licenseCC25", "2.5 Generic") },
        { "value": "2.0", "label": str_from(c, "licenseCC20", "2.0 Generic") },
        { "value": "1.0", "label": str_from(c, "licenseCC10", "1.0 Generic") }
    ])
}

pub fn default_copyright_semantics(l10n_dir: Option<&Path>, lang: &str) -> Value {
    let bundle = load_l10n_bundle(l10n_dir, lang);
    if let Some(custom) = bundle.as_ref().and_then(|b| b.get("copyrightSemantics")) {
        return custom.clone();
    }
    let client = default_client_l10n(l10n_dir, lang);
    let c = Some(&client);
    let lbl = bundle.as_ref().and_then(|b| b.get("labels"));

    json!({
        "name": "copyright",
        "type": "group",
        "label": str_from(lbl, "copyrightGroup", "Copyright information"),
        "fields": [
            { "name": "title", "type": "text", "label": str_from(c, "title", "Title"), "optional": true },
            { "name": "author", "type": "text", "label": str_from(c, "author", "Author"), "optional": true },
            { "name": "year", "type": "text", "label": str_from(lbl, "years", "Year(s)"), "optional": true },
            { "name": "source", "type": "text", "label": str_from(c, "source", "Source"), "optional": true },
            {
                "name": "license",
                "type": "select",
                "label": str_from(c, "license", "License"),
                "default": "U",
                "options": [
                    { "value": "U", "label": str_from(c, "licenseU", "Undisclosed") },
                    { "value": "CC BY", "label": str_from(c, "licenseCCBY", "Attribution"), "versions": cc_versions(&client) },
                    { "value": "CC BY-SA", "label": str_from(c, "licenseCCBYSA", "Attribution-ShareAlike"), "versions": cc_versions(&client) },
                    { "value": "CC BY-ND", "label": str_from(c, "licenseCCBYND", "Attribution-NoDerivs"), "versions": cc_versions(&client) },
                    { "value": "CC BY-NC", "label": str_from(c, "licenseCCBYNC", "Attribution-NonCommercial"), "versions": cc_versions(&client) },
                    { "value": "CC BY-NC-SA", "label": str_from(c, "licenseCCBYNCSA", "Attribution-NonCommercial-ShareAlike"), "versions": cc_versions(&client) },
                    { "value": "CC BY-NC-ND", "label": str_from(c, "licenseCCBYNCND", "Attribution-NonCommercial-NoDerivs"), "versions": cc_versions(&client) },
                    { "value": "GNU GPL", "label": str_from(c, "licenseGPL", "General Public License"), "versions": [
                        { "value": "v3", "label": str_from(c, "licenseV3", "Version 3") },
                        { "value": "v2", "label": str_from(c, "licenseV2", "Version 2") },
                        { "value": "v1", "label": str_from(c, "licenseV1", "Version 1") }
                    ]},
                    { "value": "PD", "label": str_from(c, "licensePD", "Public Domain"), "versions": [
                        { "value": "-", "label": "-" },
                        { "value": "CC0 1.0", "label": "CC0 1.0 Universal" },
                        { "value": "CC PDM", "label": str_from(c, "licensePDM", "Public Domain Mark") }
                    ]},
                    { "value": "C", "label": str_from(c, "licenseC", "Copyright") }
                ]
            },
            { "name": "version", "type": "select", "label": str_from(lbl, "licenseVersion", "License Version"), "options": [] }
        ]
    })
}

pub fn default_metadata_semantics(l10n_dir: Option<&Path>, lang: &str) -> Value {
    let bundle = load_l10n_bundle(l10n_dir, lang);
    if let Some(custom) = bundle.as_ref().and_then(|b| b.get("metadataSemantics")) {
        return custom.clone();
    }
    let client = default_client_l10n(l10n_dir, lang);
    let c = Some(&client);
    let lbl = bundle.as_ref().and_then(|b| b.get("labels"));

    json!([
        {
            "name": "title",
            "type": "text",
            "label": str_from(c, "title", "Title"),
            "placeholder": str_from(lbl, "titlePlaceholder", "Used for searching, reports and copyright information")
        },
        { "name": "a11yTitle", "type": "text", "label": str_from(lbl, "a11yTitle", "Assistive Technologies label"), "optional": true },
        {
            "name": "license",
            "type": "select",
            "label": str_from(c, "license", "License"),
            "default": "U",
            "options": [
                { "value": "U", "label": str_from(c, "licenseU", "Undisclosed") },
                {
                    "type": "optgroup",
                    "label": "Creative Commons",
                    "options": [
                        { "value": "CC BY", "label": format!("{} (CC BY)", str_from(c, "licenseCCBY", "Attribution")), "versions": cc_versions(&client) },
                        { "value": "CC BY-SA", "label": format!("{} (CC BY-SA)", str_from(c, "licenseCCBYSA", "Attribution-ShareAlike")), "versions": cc_versions(&client) },
                        { "value": "CC BY-ND", "label": format!("{} (CC BY-ND)", str_from(c, "licenseCCBYND", "Attribution-NoDerivs")), "versions": cc_versions(&client) },
                        { "value": "CC BY-NC", "label": format!("{} (CC BY-NC)", str_from(c, "licenseCCBYNC", "Attribution-NonCommercial")), "versions": cc_versions(&client) },
                        { "value": "CC BY-NC-SA", "label": format!("{} (CC BY-NC-SA)", str_from(c, "licenseCCBYNCSA", "Attribution-NonCommercial-ShareAlike")), "versions": cc_versions(&client) },
                        { "value": "CC BY-NC-ND", "label": format!("{} (CC BY-NC-ND)", str_from(c, "licenseCCBYNCND", "Attribution-NonCommercial-NoDerivs")), "versions": cc_versions(&client) },
                        { "value": "CC0 1.0", "label": "CC0 1.0 Universal" },
                        { "value": "CC PDM", "label": str_from(c, "licensePDM", "Public Domain Mark") }
                    ]
                },
                { "value": "GNU GPL", "label": format!("{} v3", str_from(c, "licenseGPL", "General Public License")) },
                { "value": "PD", "label": str_from(c, "licensePD", "Public Domain") },
                { "value": "ODC PDDL", "label": "Public Domain Dedication and Licence" },
                { "value": "C", "label": str_from(c, "licenseC", "Copyright") }
            ]
        },
        { "name": "licenseVersion", "type": "select", "label": str_from(lbl, "licenseVersion", "License Version"), "options": cc_versions(&client), "optional": true },
        { "name": "yearFrom", "type": "number", "label": str_from(lbl, "yearFrom", "Year (from)"), "min": "-9999", "max": "9999", "optional": true },
        { "name": "yearTo", "type": "number", "label": str_from(lbl, "yearTo", "Year (to)"), "min": "-9999", "max": "9999", "optional": true },
        { "name": "source", "type": "text", "label": str_from(c, "source", "Source"), "optional": true },
        {
            "name": "authors",
            "type": "list",
            "field": {
                "name": "author",
                "type": "group",
                "fields": [
                    { "name": "name", "type": "text", "label": str_from(lbl, "authorName", "Author's name"), "optional": true },
                    {
                        "name": "role",
                        "type": "select",
                        "label": str_from(lbl, "authorRole", "Author's role"),
                        "default": "Author",
                        "options": [
                            { "value": "Author", "label": str_from(lbl, "roleAuthor", "Author") },
                            { "value": "Editor", "label": str_from(lbl, "roleEditor", "Editor") },
                            { "value": "Licensee", "label": str_from(lbl, "roleLicensee", "Licensee") },
                            { "value": "Originator", "label": str_from(lbl, "roleOriginator", "Originator") }
                        ]
                    }
                ]
            }
        },
        { "name": "licenseExtras", "type": "text", "widget": "textarea", "label": str_from(c, "licenseExtras", "License Extras"), "optional": true },
        {
            "name": "changes",
            "type": "list",
            "field": {
                "name": "change",
                "type": "group",
                "label": str_from(c, "changes", "Changelog"),
                "fields": [
                    { "name": "date", "type": "text", "label": str_from(lbl, "changeDate", "Date"), "optional": true },
                    { "name": "author", "type": "text", "label": str_from(lbl, "changedBy", "Changed by"), "optional": true },
                    { "name": "log", "type": "text", "widget": "textarea", "label": str_from(lbl, "changeLog", "Description of change"), "optional": true }
                ]
            }
        },
        { "name": "authorComments", "type": "text", "widget": "textarea", "label": str_from(lbl, "authorComments", "Author comments"), "optional": true },
        { "name": "contentType", "type": "text", "widget": "none" }
    ])
}
