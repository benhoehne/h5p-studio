//! Serve-time fixes for known bugs in third-party H5P code.
//!
//! Library and core files are served exactly as installed, with the narrow
//! exceptions listed in [`HOTFIXES`]. Each hotfix replaces one exact snippet in
//! one file, and only in the HTTP response: nothing on disk or in saved `.h5p`
//! packages changes. When the snippet is absent (an older release, or a newer
//! one in which upstream fixed the bug), the file is served untouched, so a
//! hotfix retires itself once the fixed code is installed.

/// The file a hotfix applies to.
pub enum HotfixTarget {
    /// A file of an installed library (any version), by machine name and the
    /// path inside the library directory, e.g. `H5PEditor.DragQuestion.js`.
    Library {
        machine_name: &'static str,
        file: &'static str,
    },
    /// A file of the bundled H5P core, by its path below `/h5p/core/`, e.g.
    /// `js/h5p-content-upgrade-process.js`.
    Core { file: &'static str },
}

/// A replacement of one snippet in one file.
pub struct Hotfix {
    pub target: HotfixTarget,
    /// Exact text to replace.
    pub find: &'static str,
    /// Replacement text.
    pub replace: &'static str,
    /// Why the hotfix exists, with upstream references.
    pub reason: &'static str,
}

/// All hotfixes. Keep each one as small as possible and link upstream.
pub const HOTFIXES: &[Hotfix] = &[
    Hotfix {
        target: HotfixTarget::Library {
            machine_name: "H5PEditor.DragQuestion",
            file: "H5PEditor.DragQuestion.js",
        },
        find: "H5PEditor.findField('behaviour/dragHandleVisibility', parent.parent).$item.find('input');",
        replace: "(H5PEditor.findField('behaviour/dragHandleVisibility', parent.parent) || { $item: H5P.jQuery('<div><input type=\"checkbox\"></div>') }).$item.find('input');",
        reason: "H5PEditor.DragQuestion 1.10.23+ assumes the `behaviour/dragHandleVisibility` field \
                 that only H5P.DragQuestion 1.15+ has. Editing Drag and Drop content made with \
                 DragQuestion 1.14 or older throws a TypeError: the task area stays empty and \
                 further Drag and Drop editors never load. Without the field, the editor now gets \
                 an unchecked stand-in checkbox (no drag handles, as in the old player). \
                 https://github.com/h5p/h5p-editor-drag-question/issues/65 \
                 (upstream fix pending: https://github.com/h5p/h5p-editor-drag-question/pull/66)",
    },
    Hotfix {
        target: HotfixTarget::Core {
            file: "js/h5p-content-upgrade-process.js",
        },
        find: "      // We need to use a real async function in order for the stack to clear.\n      setTimeout(function () {",
        replace: "      // We need to use a real async function in order for the stack to clear.\n      // H5P Studio: a MessageChannel task clears it too, without the 4 ms minimum delay\n      // browsers impose on nested zero-delay timers.\n      (asyncSerial.yieldTask = asyncSerial.yieldTask || (function () {\n        if (typeof MessageChannel !== 'function') {\n          return function (fn) { setTimeout(fn, 0); };\n        }\n        var queue = [];\n        var channel = new MessageChannel();\n        channel.port1.onmessage = function () { queue.shift()(); };\n        return function (fn) { queue.push(fn); channel.port2.postMessage(null); };\n      })())(function () {",
        reason: "The editor upgrades old content to the newest installed library versions on save, \
                 and H5P.ContentUpgradeProcess visits every field and list item with a nested \
                 setTimeout(0). Browsers clamp those to at least 4 ms each, so a Question Set with \
                 a few Drag and Drop tasks took 13 s (Chromium) to 23 s (WebKitGTK) to upgrade, past \
                 the app's 10 s save timeout. With MessageChannel tasks it takes well under a \
                 second. https://github.com/h5p/h5p-php-library/blob/master/js/h5p-content-upgrade-process.js",
    },
];

/// Whether any hotfix targets this library file, so callers can skip reading
/// files that never need patching.
pub fn has_library_hotfix(machine_name: &str, file: &str) -> bool {
    HOTFIXES
        .iter()
        .any(|h| targets_library(h, machine_name, file))
}

/// Applies every hotfix for this library file to `source`. Returns `None`
/// when nothing was replaced, so the file can be served as is.
pub fn apply_library(machine_name: &str, file: &str, source: &str) -> Option<String> {
    apply_matching(source, |h| targets_library(h, machine_name, file))
}

/// Paths below `/h5p/core/` of the core files that have hotfixes.
pub fn core_files() -> impl Iterator<Item = &'static str> {
    HOTFIXES.iter().filter_map(|h| match h.target {
        HotfixTarget::Core { file } => Some(file),
        HotfixTarget::Library { .. } => None,
    })
}

/// Applies every hotfix for this core file to `source`. Returns `None` when
/// nothing was replaced.
pub fn apply_core(file: &str, source: &str) -> Option<String> {
    apply_matching(
        source,
        |h| matches!(h.target, HotfixTarget::Core { file: f } if f == file),
    )
}

fn targets_library(hotfix: &Hotfix, machine_name: &str, file: &str) -> bool {
    matches!(
        hotfix.target,
        HotfixTarget::Library { machine_name: m, file: f } if m == machine_name && f == file
    )
}

fn apply_matching(source: &str, selects: impl Fn(&Hotfix) -> bool) -> Option<String> {
    let mut patched: Option<String> = None;
    for hotfix in HOTFIXES.iter().filter(|h| selects(h)) {
        let current = patched.as_deref().unwrap_or(source);
        if current.contains(hotfix.find) {
            tracing::debug!("applying hotfix: {}", hotfix.reason);
            patched = Some(current.replacen(hotfix.find, hotfix.replace, 1));
        }
    }
    patched
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The relevant lines of H5PEditor.DragQuestion 1.10.27 as shipped.
    const DRAG_QUESTION_EDITOR_1_10_27: &str = r#"
    parent.ready(() => {
      const backgroundOpacityInput = H5PEditor.findField('../behaviour/backgroundOpacity', parent).$item.find('input');
      const dragHandleCheckbox = H5PEditor.findField('behaviour/dragHandleVisibility', parent.parent).$item.find('input');

      // Initialize values
      this.setDragHandleVisibility(dragHandleCheckbox.get(0).checked);
    });
"#;

    /// `asyncSerial` from js/h5p-content-upgrade-process.js of H5P core 1.28.
    const UPGRADE_PROCESS_ASYNC_SERIAL: &str = r#"
    var check = function (err) {
      // We need to use a real async function in order for the stack to clear.
      setTimeout(function () {
        i++;
        if (i === (isArray ? obj.length : ids.length) || (err !== undefined && err !== null)) {
          finished(err);
        }
        else {
          next();
        }
      }, 0);
    };
"#;

    #[test]
    fn guards_drag_handle_lookup_in_drag_question_editor() {
        let patched = apply_library(
            "H5PEditor.DragQuestion",
            "H5PEditor.DragQuestion.js",
            DRAG_QUESTION_EDITOR_1_10_27,
        )
        .expect("hotfix applies");
        assert!(patched.contains(
            "const dragHandleCheckbox = (H5PEditor.findField('behaviour/dragHandleVisibility', parent.parent) || { $item: H5P.jQuery('<div><input type=\"checkbox\"></div>') }).$item.find('input');"
        ));
        assert!(!patched.contains(HOTFIXES[0].find));
        // The neighbouring lookup is valid for old content and stays as is.
        assert!(patched.contains(
            "H5PEditor.findField('../behaviour/backgroundOpacity', parent).$item.find('input');"
        ));
    }

    #[test]
    fn already_patched_or_fixed_source_is_left_alone() {
        let once = apply_library(
            "H5PEditor.DragQuestion",
            "H5PEditor.DragQuestion.js",
            DRAG_QUESTION_EDITOR_1_10_27,
        )
        .unwrap();
        assert_eq!(
            apply_library("H5PEditor.DragQuestion", "H5PEditor.DragQuestion.js", &once),
            None
        );
        // The guarded form upstream PR #66 introduces.
        let upstream_fixed = "const dragHandleCheckbox = dragHandleField?.$item?.find?.('input');";
        assert_eq!(
            apply_library(
                "H5PEditor.DragQuestion",
                "H5PEditor.DragQuestion.js",
                upstream_fixed
            ),
            None
        );

        let core_once = apply_core(
            "js/h5p-content-upgrade-process.js",
            UPGRADE_PROCESS_ASYNC_SERIAL,
        )
        .unwrap();
        assert_eq!(
            apply_core("js/h5p-content-upgrade-process.js", &core_once),
            None
        );
    }

    #[test]
    fn upgrade_process_steps_without_clamped_timers() {
        let patched = apply_core(
            "js/h5p-content-upgrade-process.js",
            UPGRADE_PROCESS_ASYNC_SERIAL,
        )
        .expect("hotfix applies");
        assert!(!patched.contains("      setTimeout(function () {\n        i++;"));
        assert!(patched.contains("channel.port2.postMessage(null);"));
        assert!(patched.contains("})())(function () {\n        i++;"));
        // The closing `}, 0);` stays; the yield function ignores the extra argument.
        assert!(patched.contains("      }, 0);\n    };"));
    }

    #[test]
    fn other_libraries_and_files_are_not_patched() {
        assert!(!has_library_hotfix(
            "H5P.DragQuestion",
            "H5PEditor.DragQuestion.js"
        ));
        assert!(!has_library_hotfix(
            "H5PEditor.DragQuestion",
            "styles/drag-question.css"
        ));
        assert_eq!(
            apply_library(
                "H5P.DragQuestion",
                "H5PEditor.DragQuestion.js",
                DRAG_QUESTION_EDITOR_1_10_27
            ),
            None
        );
        assert_eq!(
            apply_library(
                "H5PEditor.DragQuestion",
                "other.js",
                DRAG_QUESTION_EDITOR_1_10_27
            ),
            None
        );
        // Library and core hotfixes do not leak into each other.
        assert!(!has_library_hotfix(
            "H5P.Core",
            "js/h5p-content-upgrade-process.js"
        ));
        assert_eq!(apply_core("js/h5p.js", UPGRADE_PROCESS_ASYNC_SERIAL), None);
        assert_eq!(
            core_files().collect::<Vec<_>>(),
            ["js/h5p-content-upgrade-process.js"]
        );
    }

    #[test]
    fn hotfixes_are_well_formed() {
        for h in HOTFIXES {
            let file = match h.target {
                HotfixTarget::Library { file, .. } | HotfixTarget::Core { file } => file,
            };
            assert!(file.ends_with(".js"), "{file}: only JS files are patched");
            assert!(!file.starts_with('/') && !file.contains(".."), "{file}");
            assert!(
                !h.replace.contains(h.find),
                "{file}: the replacement must not contain the snippet, or it would be patched again"
            );
            assert!(h.reason.contains("https://"), "{file}: link upstream");
        }
    }
}
