//! Serve-time fixes for known bugs in third-party H5P code.
//!
//! Library and core files are served exactly as installed, with the narrow
//! exceptions listed in [`HOTFIXES`]. Each hotfix replaces one exact snippet in
//! one file, and only where the file is used: in the HTTP response and in the
//! HTML and SCORM exports. Nothing on disk or in saved `.h5p` packages changes.
//! When the snippet is absent (an older release, or a newer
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

/// Appended to a `span` selector so that it no longer matches MathJax 2 output
/// (the CommonHTML, HTML-CSS and SVG renderers and the preview). `:where()` adds
/// no specificity, so the rule still wins wherever it won before.
macro_rules! not_mathjax {
    () => {
        ":not(:where(.MathJax_Preview,.MathJax_CHTML,.MathJax_CHTML *,.MathJax,.MathJax *,.MathJax_SVG,.MathJax_SVG *))"
    };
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
    // Drag and Drop styles that hit every `span` inside a draggable also hit the
    // nested spans MathJax 2 (H5P.MathDisplay 1.0) builds formulas from: typeset
    // formulas were stretched to full width, padded at every level and spilled out
    // of their element. These hotfixes exclude MathJax output from those rules.
    Hotfix {
        target: HotfixTarget::Library {
            machine_name: "H5P.Components",
            file: "dist/h5p-components.css",
        },
        find: ".h5p-theme .h5p-draggable span:not(.h5p-hidden-read){",
        replace: concat!(
            ".h5p-theme .h5p-draggable span:not(.h5p-hidden-read)",
            not_mathjax!(),
            "{"
        ),
        reason: "H5P.Components 1.0 (loaded by H5PEditor.DragQuestion 1.10 and H5P.DragQuestion \
                 1.15+) makes every span in a draggable a padded block with line-height 1, which \
                 tears typeset formulas apart. https://github.com/h5p/h5p-components",
    },
    Hotfix {
        target: HotfixTarget::Library {
            machine_name: "H5P.DragQuestion",
            file: "css/dragquestion.css",
        },
        find: ".h5p-dragquestion .h5p-draggable span:not(.h5p-hidden-read) {",
        replace: concat!(
            ".h5p-dragquestion .h5p-draggable span:not(.h5p-hidden-read)",
            not_mathjax!(),
            " {"
        ),
        reason: "H5P.DragQuestion 1.15+ makes every span in a draggable a full-width padded \
                 inline block, which stretches typeset formulas in the player. \
                 https://github.com/h5p/h5p-drag-question",
    },
    Hotfix {
        target: HotfixTarget::Library {
            machine_name: "H5PEditor.DragQuestion",
            file: "H5PEditor.DragQuestion.css",
        },
        find: ".h5p-dragquestion-editor .h5p-draggable span {",
        replace: concat!(
            ".h5p-dragquestion-editor .h5p-draggable span",
            not_mathjax!(),
            " {"
        ),
        reason: "H5PEditor.DragQuestion 1.10 makes every span in a draggable a full-width inline \
                 block with line-height 1, which stretches typeset formulas in the editor. \
                 https://github.com/h5p/h5p-editor-drag-question",
    },
    Hotfix {
        target: HotfixTarget::Library {
            machine_name: "H5PEditor.DragQuestion",
            file: "H5PEditor.DragQuestion.css",
        },
        find: ".h5p-dq-element .h5p-draggable span {",
        replace: concat!(
            ".h5p-dq-element .h5p-draggable span",
            not_mathjax!(),
            " {"
        ),
        reason: "H5PEditor.DragQuestion 1.10 pads every span in a draggable, which adds up over \
                 the nested spans of a typeset formula in the editor. \
                 https://github.com/h5p/h5p-editor-drag-question",
    },
    Hotfix {
        target: HotfixTarget::Library {
            machine_name: "H5PEditor.DragQuestion",
            file: "H5PEditor.DragQuestion.css",
        },
        find: ".h5p-dq-element span {",
        replace: concat!(".h5p-dq-element span", not_mathjax!(), " {"),
        reason: "H5PEditor.DragQuestion 1.10 sets line-height 1em on every span of an element, \
                 overriding the line heights MathJax lays formulas out with. \
                 https://github.com/h5p/h5p-editor-drag-question",
    },
    Hotfix {
        target: HotfixTarget::Library {
            machine_name: "H5P.DragNBar",
            file: "styles/drag-n-bar.css",
        },
        find: "/* Display outline on label for h5p nil */\n",
        replace: "/* H5P Studio: formulas on the editor canvas pass clicks on to their element. */\n\
                  .h5peditor .h5p-dragnbar-element mjx-container {\n  pointer-events: none;\n}\n\n\
                  /* Display outline on label for h5p nil (DragNBar) */\n",
        reason: "H5P.MathDisplay builds with MathJax 4 (1.0.40 and 1.0.50 tested), whose accessibility explorer \
                 stops click and dblclick events at the formula. In the Drag and Drop, Course \
                 Presentation and Interactive Video editors (H5P.DragNBar elements), double-clicking \
                 a formula then no longer opened the element for editing. MathJax 2 output is not \
                 affected. https://github.com/h5p/h5p-drag-n-bar",
    },
    Hotfix {
        target: HotfixTarget::Library {
            machine_name: "H5P.Video",
            file: "scripts/youtube.js",
        },
        find: "player.g.style = ",
        replace: "player.getIframe().style = ",
        reason: "H5P.Video up to 1.6.76 positions the YouTube iframe through `player.g`, a minified \
                 internal name that YouTube has since changed. The TypeError leaves the iframe below \
                 the visible video area: sound, but no picture. Same change as upstream in 1.6.79, \
                 which the official Hub at api.h5p.org does not deliver (it has 1.6.66). \
                 https://github.com/h5p/h5p-video/issues/175 \
                 (upstream fix: https://github.com/h5p/h5p-video/pull/171)",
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

    /// The span rules of H5PEditor.DragQuestion 1.10.27's H5PEditor.DragQuestion.css as
    /// shipped, with a neighbouring rule each.
    const DRAG_QUESTION_EDITOR_CSS_1_10_27: &str = ".h5p-dq-element .h5p-draggable {
  width: 100%;
  height: 100%;
}

.h5p-dq-element .h5p-draggable span {
  padding: var(--h5p-theme-spacing-xxs) 0;
}

.h5p-dq-element span {
  line-height: 1em;
}
.h5p-dq-dz {
  position: absolute;
}

.h5p-dragquestion-editor .h5p-draggable p,
.h5p-dragquestion-editor .h5p-draggable span {
  display: inline-block;
  align-content: center;
  width: 100%;
  margin: auto;
  color: var(--h5p-theme-text-primary);
  padding: 0;
  line-height: 1;
  font-size: var(--h5p-theme-font-size-m);
}
";

    /// The override rule of H5P.DragQuestion 1.15.37's css/dragquestion.css as shipped.
    const DRAG_QUESTION_CSS_1_15_37: &str = "/* Override component css */
.h5p-dragquestion .h5p-draggable p:not(.h5p-hidden-read),
.h5p-dragquestion .h5p-draggable span:not(.h5p-hidden-read) {
  display: inline-block;
  align-content: center;
  width: 100%;
}
";

    const NOT_MATHJAX: &str = not_mathjax!();

    #[test]
    fn drag_question_span_rules_skip_mathjax_output() {
        let patched = apply_library(
            "H5PEditor.DragQuestion",
            "H5PEditor.DragQuestion.css",
            DRAG_QUESTION_EDITOR_CSS_1_10_27,
        )
        .expect("hotfixes apply");
        for selector in [
            ".h5p-dq-element .h5p-draggable span",
            ".h5p-dq-element span",
            ".h5p-dragquestion-editor .h5p-draggable span",
        ] {
            assert!(
                patched.contains(&format!("\n{selector}{NOT_MATHJAX} {{\n")),
                "{selector}"
            );
        }
        // Only selectors change: the `p` rule, the declarations and other rules stay.
        assert_eq!(
            patched.replace(NOT_MATHJAX, ""),
            DRAG_QUESTION_EDITOR_CSS_1_10_27
        );
        assert!(NOT_MATHJAX.contains(".MathJax_CHTML *,") && NOT_MATHJAX.contains(".MathJax *,"));
        assert_eq!(
            apply_library(
                "H5PEditor.DragQuestion",
                "H5PEditor.DragQuestion.css",
                &patched
            ),
            None
        );
        // The JS file of the same library is not touched by the CSS hotfixes.
        assert_eq!(
            apply_library(
                "H5PEditor.DragQuestion",
                "H5PEditor.DragQuestion.js",
                DRAG_QUESTION_EDITOR_CSS_1_10_27
            ),
            None
        );

        let player = apply_library(
            "H5P.DragQuestion",
            "css/dragquestion.css",
            DRAG_QUESTION_CSS_1_15_37,
        )
        .expect("hotfix applies");
        assert!(player.contains(&format!(
            ".h5p-dragquestion .h5p-draggable span:not(.h5p-hidden-read){NOT_MATHJAX} {{"
        )));
        assert_eq!(player.replace(NOT_MATHJAX, ""), DRAG_QUESTION_CSS_1_15_37);
        assert_eq!(
            apply_library("H5P.DragQuestion", "css/dragquestion.css", &player),
            None
        );
    }

    /// The draggable rules of H5P.Components 1.0.97's minified dist/h5p-components.css.
    const COMPONENTS_CSS_1_0_97: &str = ".h5p-theme .h5p-draggable p:not(.h5p-hidden-read),.h5p-theme .h5p-draggable span:not(.h5p-hidden-read){display:block;font-size:var(--h5p-theme-font-size-m);line-height:1;margin:auto;padding:var(--h5p-theme-spacing-xxs) var(--h5p-theme-spacing-xs);width:fit-content}.h5p-theme .h5p-draggable>img{-webkit-user-drag:none;pointer-events:none}";

    #[test]
    fn components_draggable_span_rule_skips_mathjax_output() {
        let patched = apply_library(
            "H5P.Components",
            "dist/h5p-components.css",
            COMPONENTS_CSS_1_0_97,
        )
        .expect("hotfix applies");
        assert!(patched.starts_with(
            ".h5p-theme .h5p-draggable p:not(.h5p-hidden-read),.h5p-theme .h5p-draggable span:not(.h5p-hidden-read):not(:where(.MathJax_Preview,"
        ));
        assert!(patched.contains(".MathJax_CHTML *,.MathJax,.MathJax *,"));
        assert!(patched.contains(")){display:block;font-size:"));
        assert!(patched.ends_with(
            ".h5p-theme .h5p-draggable>img{-webkit-user-drag:none;pointer-events:none}"
        ));
        assert_eq!(
            apply_library("H5P.Components", "dist/h5p-components.css", &patched),
            None
        );
        assert!(!has_library_hotfix(
            "H5P.Components",
            "dist/h5p-components.js"
        ));
    }

    #[test]
    fn drag_n_bar_formulas_pass_clicks_to_their_element_in_the_editor() {
        let shipped = "  opacity: 0.6;\n}\n\n/* Display outline on label for h5p nil */\n.h5p-dragnbar-element.h5p-nil-interaction.focused,\n";
        let patched = apply_library("H5P.DragNBar", "styles/drag-n-bar.css", shipped)
            .expect("hotfix applies");
        assert!(patched.contains(
            ".h5peditor .h5p-dragnbar-element mjx-container {\n  pointer-events: none;\n}\n"
        ));
        assert!(patched.ends_with(".h5p-dragnbar-element.h5p-nil-interaction.focused,\n"));
        assert_eq!(
            apply_library("H5P.DragNBar", "styles/drag-n-bar.css", &patched),
            None
        );
    }

    /// The lines around the player set-up in scripts/youtube.js of H5P.Video 1.6.66 as shipped.
    const VIDEO_YOUTUBE_1_6_66: &str = r#"
          }
        }
      });
      player.g.style = "position:absolute;top:0;left:0;width:100%;height:100%;";
    };
"#;

    #[test]
    fn positions_the_youtube_iframe_through_the_public_api() {
        let patched = apply_library("H5P.Video", "scripts/youtube.js", VIDEO_YOUTUBE_1_6_66)
            .expect("hotfix applies");
        // Exactly what H5P.Video 1.6.79 ships.
        let fixed = VIDEO_YOUTUBE_1_6_66.replace("player.g.style", "player.getIframe().style");
        assert_eq!(patched, fixed);
        assert_eq!(
            apply_library("H5P.Video", "scripts/youtube.js", &fixed),
            None,
            "fixed releases are served as is"
        );
        assert_eq!(
            apply_library("H5P.Video", "scripts/vimeo.js", VIDEO_YOUTUBE_1_6_66),
            None
        );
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
            assert!(
                file.ends_with(".js") || file.ends_with(".css"),
                "{file}: only JS and CSS files are patched"
            );
            assert!(!file.starts_with('/') && !file.contains(".."), "{file}");
            assert!(
                !h.replace.contains(h.find),
                "{file}: the replacement must not contain the snippet, or it would be patched again"
            );
            assert!(h.reason.contains("https://"), "{file}: link upstream");
        }
    }
}
