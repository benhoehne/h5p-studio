//! H5P.MathDisplay in an exported page. Since it uses MathJax 4, a web worker makes spoken text and
//! braille for the formulas. A worker has no access to the files in the page, so it can't run there:
//! the page goes without it and without its data, which would be more than half of the page.

use h5p_core::libraries::InstalledLibrary;
use serde_json::{json, Value};

const MACHINE_NAME: &str = "H5P.MathDisplay";
const SPEECH_FOLDER: &str = "dist/sre/";

/// Whether this file is only for the worker.
pub(crate) fn is_speech_file(library: &InstalledLibrary, rel: &str) -> bool {
    library.id.machine_name == MACHINE_NAME && rel.starts_with(SPEECH_FOLDER)
}

/// `H5PIntegration.libraryConfig` that keeps MathJax from starting the worker, if a library has it.
pub(crate) fn library_config(libraries: &[InstalledLibrary]) -> Option<Value> {
    let worker = format!("{SPEECH_FOLDER}speech-worker.js");
    libraries
        .iter()
        .any(|lib| lib.id.machine_name == MACHINE_NAME && lib.has_file(&worker))
        .then(|| {
            // MathJax takes this over from the settings of its menu, also if there is no menu. Without
            // enrichment there is no speech, no braille and no stepping through a formula by keyboard.
            let options = json!({ "menuOptions": { "settings": { "enrich": false } } });
            json!({ MACHINE_NAME: { "renderer": { "mathjax": { "config": { "options": options } } } } })
        })
}
