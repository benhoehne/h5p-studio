use serde_json::{json, Value};

pub fn default_client_l10n() -> Value {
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

fn cc_versions() -> Value {
    json!([
        { "value": "4.0", "label": "4.0 International" },
        { "value": "3.0", "label": "3.0 Unported" },
        { "value": "2.5", "label": "2.5 Generic" },
        { "value": "2.0", "label": "2.0 Generic" },
        { "value": "1.0", "label": "1.0 Generic" }
    ])
}

pub fn default_copyright_semantics() -> Value {
    json!({
        "name": "copyright",
        "type": "group",
        "label": "Copyright information",
        "fields": [
            { "name": "title", "type": "text", "label": "Title", "optional": true },
            { "name": "author", "type": "text", "label": "Author", "optional": true },
            { "name": "year", "type": "text", "label": "Year(s)", "optional": true },
            { "name": "source", "type": "text", "label": "Source", "optional": true },
            {
                "name": "license",
                "type": "select",
                "label": "License",
                "default": "U",
                "options": [
                    { "value": "U", "label": "Undisclosed" },
                    { "value": "CC BY", "label": "Attribution", "versions": cc_versions() },
                    { "value": "CC BY-SA", "label": "Attribution-ShareAlike", "versions": cc_versions() },
                    { "value": "CC BY-ND", "label": "Attribution-NoDerivs", "versions": cc_versions() },
                    { "value": "CC BY-NC", "label": "Attribution-NonCommercial", "versions": cc_versions() },
                    { "value": "CC BY-NC-SA", "label": "Attribution-NonCommercial-ShareAlike", "versions": cc_versions() },
                    { "value": "CC BY-NC-ND", "label": "Attribution-NonCommercial-NoDerivs", "versions": cc_versions() },
                    { "value": "GNU GPL", "label": "General Public License", "versions": [
                        { "value": "v3", "label": "Version 3" },
                        { "value": "v2", "label": "Version 2" },
                        { "value": "v1", "label": "Version 1" }
                    ]},
                    { "value": "PD", "label": "Public Domain", "versions": [
                        { "value": "-", "label": "-" },
                        { "value": "CC0 1.0", "label": "CC0 1.0 Universal" },
                        { "value": "CC PDM", "label": "Public Domain Mark" }
                    ]},
                    { "value": "C", "label": "Copyright" }
                ]
            },
            { "name": "version", "type": "select", "label": "License Version", "options": [] }
        ]
    })
}

pub fn default_metadata_semantics() -> Value {
    json!([
        { "name": "title", "type": "text", "label": "Title", "placeholder": "Used for searching, reports and copyright information" },
        { "name": "a11yTitle", "type": "text", "label": "Assistive Technologies label", "optional": true },
        {
            "name": "license",
            "type": "select",
            "label": "License",
            "default": "U",
            "options": [
                { "value": "U", "label": "Undisclosed" },
                {
                    "type": "optgroup",
                    "label": "Creative Commons",
                    "options": [
                        { "value": "CC BY", "label": "Attribution (CC BY)", "versions": cc_versions() },
                        { "value": "CC BY-SA", "label": "Attribution-ShareAlike (CC BY-SA)", "versions": cc_versions() },
                        { "value": "CC BY-ND", "label": "Attribution-NoDerivs (CC BY-ND)", "versions": cc_versions() },
                        { "value": "CC BY-NC", "label": "Attribution-NonCommercial (CC BY-NC)", "versions": cc_versions() },
                        { "value": "CC BY-NC-SA", "label": "Attribution-NonCommercial-ShareAlike (CC BY-NC-SA)", "versions": cc_versions() },
                        { "value": "CC BY-NC-ND", "label": "Attribution-NonCommercial-NoDerivs (CC BY-NC-ND)", "versions": cc_versions() },
                        { "value": "CC0 1.0", "label": "CC0 1.0 Universal" },
                        { "value": "CC PDM", "label": "Public Domain Mark" }
                    ]
                },
                { "value": "GNU GPL", "label": "General Public License v3" },
                { "value": "PD", "label": "Public Domain" },
                { "value": "ODC PDDL", "label": "Public Domain Dedication and Licence" },
                { "value": "C", "label": "Copyright" }
            ]
        },
        { "name": "licenseVersion", "type": "select", "label": "License Version", "options": cc_versions(), "optional": true },
        { "name": "yearFrom", "type": "number", "label": "Year (from)", "min": "-9999", "max": "9999", "optional": true },
        { "name": "yearTo", "type": "number", "label": "Year (to)", "min": "-9999", "max": "9999", "optional": true },
        { "name": "source", "type": "text", "label": "Source", "optional": true },
        {
            "name": "authors",
            "type": "list",
            "field": {
                "name": "author",
                "type": "group",
                "fields": [
                    { "name": "name", "type": "text", "label": "Author's name", "optional": true },
                    {
                        "name": "role",
                        "type": "select",
                        "label": "Author's role",
                        "default": "Author",
                        "options": [
                            { "value": "Author", "label": "Author" },
                            { "value": "Editor", "label": "Editor" },
                            { "value": "Licensee", "label": "Licensee" },
                            { "value": "Originator", "label": "Originator" }
                        ]
                    }
                ]
            }
        },
        { "name": "licenseExtras", "type": "text", "widget": "textarea", "label": "License Extras", "optional": true },
        {
            "name": "changes",
            "type": "list",
            "field": {
                "name": "change",
                "type": "group",
                "label": "Changelog",
                "fields": [
                    { "name": "date", "type": "text", "label": "Date", "optional": true },
                    { "name": "author", "type": "text", "label": "Changed by", "optional": true },
                    { "name": "log", "type": "text", "widget": "textarea", "label": "Description of change", "optional": true }
                ]
            }
        },
        { "name": "authorComments", "type": "text", "widget": "textarea", "label": "Author comments", "optional": true },
        { "name": "contentType", "type": "text", "widget": "none" }
    ])
}

