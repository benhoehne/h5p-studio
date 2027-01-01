use crate::error::{H5pError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const EMBEDDED_CORE_128_MANIFEST: &str = include_str!("../../../assets/h5p/core-1.28.toml");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreAssetManifest {
    pub core_api_major: u32,
    pub core_api_minor: u32,
    pub h5p_version: String,
    pub core_styles: Vec<String>,
    pub player_core_scripts: Vec<String>,
    pub editor_core_scripts: Vec<String>,
    pub editor_styles: Vec<String>,
    pub editor_scripts: Vec<String>,
    pub editor_host_scripts: Vec<String>,
}

impl CoreAssetManifest {
    pub fn embedded_v128() -> Result<Self> {
        Ok(toml::from_str(EMBEDDED_CORE_128_MANIFEST)?)
    }

    pub fn load_from_file(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)?;
        Ok(toml::from_str(&content)?)
    }
}

/// Resolved filesystem layout for H5P Core, Editor, and read-only Library layers.
#[derive(Debug, Clone)]
pub struct H5pAssetPaths {
    pub core_dir: PathBuf,
    pub editor_dir: PathBuf,
    /// Its sibling `bundled-libraries` is a layer of its own, see [`Self::bundled_libraries_dir`].
    pub classic_libraries_dir: PathBuf,
    pub v128_libraries_dir: Option<PathBuf>,
    pub user_libraries_dir: Option<PathBuf>,
    /// Optional local MathJax 2 copy (`<root>/mathjax`, see `scripts/fetch-mathjax.sh`), served at
    /// `/h5p/mathjax/` so legacy `H5P.MathDisplay` works offline.
    pub mathjax_dir: Option<PathBuf>,
}

impl H5pAssetPaths {
    /// Libraries that ship with the app. They are part of every library set, unless the same or a
    /// newer patch is installed. The folder lies next to `classic_libraries_dir` (`<root>/bundled-libraries`, see
    /// `scripts/fetch-mathdisplay.sh`) and may be missing.
    pub fn bundled_libraries_dir(&self) -> PathBuf {
        self.classic_libraries_dir
            .with_file_name("bundled-libraries")
    }

    /// Auto-discovers H5P assets from:
    /// 1. `H5P_STUDIO_ASSETS_DIR` env var
    /// 2. Explicit candidate root directories (e.g. bundled Resources or repo `./assets/h5p`)
    pub fn discover(
        extra_candidates: &[PathBuf],
        user_libraries_dir: Option<PathBuf>,
    ) -> Result<Self> {
        let mut candidates = Vec::new();
        if let Ok(env_dir) = std::env::var("H5P_STUDIO_ASSETS_DIR") {
            candidates.push(PathBuf::from(env_dir));
        }
        candidates.extend(extra_candidates.iter().cloned());

        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("assets/h5p"));
        }

        if let Ok(exe) = std::env::current_exe() {
            if let Some(macos_dir) = exe.parent() {
                // Inside macOS .app bundle: Contents/MacOS/<bin> -> Contents/Resources/assets/h5p
                candidates.push(macos_dir.join("../Resources/assets/h5p"));
                candidates.push(macos_dir.join("assets/h5p"));
            }
        }

        for root in candidates {
            let core_dir = root.join("core");
            let editor_dir = root.join("editor");
            let v128_candidate = root.join("libraries-v128");
            if core_dir.join("js/h5p.js").is_file()
                && editor_dir.join("scripts/h5peditor.js").is_file()
            {
                let v128_libraries_dir = v128_candidate.is_dir().then_some(v128_candidate);
                let mathjax_candidate = root.join("mathjax");
                let mathjax_dir = mathjax_candidate
                    .join("MathJax.js")
                    .is_file()
                    .then_some(mathjax_candidate);
                return Ok(Self {
                    core_dir: core_dir.canonicalize().unwrap_or(core_dir),
                    editor_dir: editor_dir.canonicalize().unwrap_or(editor_dir),
                    // Only the root is resolved: `libraries` may be a link, and the bundled
                    // libraries are found next to it.
                    classic_libraries_dir: root
                        .canonicalize()
                        .unwrap_or_else(|_| root.clone())
                        .join("libraries"),
                    v128_libraries_dir: v128_libraries_dir.map(|p| p.canonicalize().unwrap_or(p)),
                    user_libraries_dir,
                    mathjax_dir: mathjax_dir.map(|p| p.canonicalize().unwrap_or(p)),
                });
            }
        }

        Err(H5pError::AssetsNotFound(
            "Could not find H5P assets (core/, editor/). Set H5P_STUDIO_ASSETS_DIR.".into(),
        ))
    }
}
