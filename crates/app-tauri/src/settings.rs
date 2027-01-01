use h5p_core::{replaced_hub_url, LibrarySet, OFFICIAL_HUB_URL};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const MAX_RECENT_FILES: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WindowBounds {
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub library_set: LibrarySet,
    pub default_view_mode: String,
    pub editor_width: String,
    pub editor_language: String,
    pub library_import_policy: String,
    pub hub_url: String,
    pub hub_site_uuid: String,
    pub auto_check_updates: bool,
    pub window_bounds: Option<WindowBounds>,
    pub recent_files: Vec<String>,
    pub split_ratio: f64,
    /// 0 in files written before the official hub got its current address, see [`HUB_URL_VERSION`].
    #[serde(default = "first_hub_url_version")]
    pub hub_url_version: u32,
}

/// Raised when the address of the official hub changes: a file with a lower number gets the current
/// address once if it names a former official one.
const HUB_URL_VERSION: u32 = 1;

fn first_hub_url_version() -> u32 {
    0
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            library_set: LibrarySet::V128,
            default_view_mode: "edit".to_string(),
            editor_width: "1240px".to_string(),
            editor_language: "auto".to_string(),
            library_import_policy: "ask".to_string(),
            hub_url: OFFICIAL_HUB_URL.to_string(),
            hub_site_uuid: String::new(),
            auto_check_updates: true,
            window_bounds: None,
            recent_files: Vec::new(),
            split_ratio: 0.5,
            hub_url_version: HUB_URL_VERSION,
        }
    }
}

impl AppSettings {
    /// Loads settings from `path`. If the file exists but cannot be read or parsed,
    /// renames it to `settings.json.bad` in the same directory and returns defaults.
    pub fn load_or_default(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        match fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<AppSettings>(&raw).ok())
        {
            Some(mut s) => {
                if !(0.2..=0.8).contains(&s.split_ratio) {
                    s.split_ratio = 0.5;
                }
                if s.hub_url_version < HUB_URL_VERSION {
                    if let Some(current) = replaced_hub_url(&s.hub_url) {
                        s.hub_url = current.to_string();
                    }
                    s.hub_url_version = HUB_URL_VERSION;
                    if let Err(e) = s.save_atomic(path) {
                        tracing::warn!("Could not save the address of the official Hub: {e}");
                    }
                }
                s
            }
            None => {
                let bad_path = path.with_file_name("settings.json.bad");
                if let Err(err) = fs::rename(path, &bad_path) {
                    tracing::warn!(
                        path = %path.display(),
                        error = %err,
                        "Failed to rename unreadable settings file to settings.json.bad"
                    );
                } else {
                    tracing::warn!(
                        bad_path = %bad_path.display(),
                        "Renamed unreadable settings.json to settings.json.bad; using defaults"
                    );
                }
                Self::default()
            }
        }
    }

    /// Writes settings atomically via temp file + rename.
    pub fn save_atomic(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_file_name(".settings.json.tmp");
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp, bytes)?;
        if let Err(err) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(err);
        }
        Ok(())
    }

    pub fn record_recent_file(&mut self, path: &Path) {
        let s = path.to_string_lossy().to_string();
        self.recent_files.retain(|p| p != &s);
        self.recent_files.insert(0, s);
        self.recent_files.truncate(MAX_RECENT_FILES);
    }

    /// Drops recent entries that no longer exist on disk and returns the pruned list.
    pub fn prune_missing_recents(&mut self) -> Vec<String> {
        self.recent_files.retain(|p| Path::new(p).is_file());
        self.recent_files.truncate(MAX_RECENT_FILES);
        self.recent_files.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_save_and_load() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("settings.json");

        let original = AppSettings {
            library_set: LibrarySet::Classic,
            default_view_mode: "split".into(),
            editor_width: "1000px".into(),
            editor_language: "de".into(),
            library_import_policy: "auto".into(),
            hub_url: "https://catharsis.example.org".into(),
            hub_site_uuid: "11111111-2222-4333-8444-555555555555".into(),
            auto_check_updates: false,
            window_bounds: Some(WindowBounds {
                width: 1280.0,
                height: 820.0,
                x: 120.0,
                y: 80.0,
            }),
            recent_files: vec!["/tmp/a.h5p".into(), "/tmp/b.h5p".into()],
            split_ratio: 0.6,
            hub_url_version: 1,
        };
        original.save_atomic(&path).unwrap();
        let loaded = AppSettings::load_or_default(&path);
        assert_eq!(loaded, original);
    }

    /// Writes a settings file as an app without `hubUrlVersion` does, and loads it.
    fn load_with_hub_url(url: &str) -> (tempfile::TempDir, AppSettings) {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("settings.json");
        fs::write(
            &path,
            serde_json::json!({ "hubUrl": url, "hubSiteUuid": "u-1" }).to_string(),
        )
        .unwrap();
        let loaded = AppSettings::load_or_default(&path);
        (tmp, loaded)
    }

    #[test]
    fn former_official_hub_address_moves_to_the_current_one() {
        for url in [
            "https://api.h5p.org/v1",
            "https://api.h5p.org/v1/",
            " https://api.h5p.org/v1/content-types ",
        ] {
            let (_tmp, s) = load_with_hub_url(url);
            assert_eq!(s.hub_url, OFFICIAL_HUB_URL, "{url}");
            assert_eq!(s.hub_site_uuid, "u-1");
        }
    }

    #[test]
    fn own_hub_address_and_offline_stay() {
        for url in [
            "https://catharsis.example.org",
            "https://api.h5p.org/v2",
            "",
        ] {
            let (_tmp, s) = load_with_hub_url(url);
            assert_eq!(s.hub_url, url);
        }
    }

    #[test]
    fn hub_address_moves_only_once() {
        let (tmp, mut s) = load_with_hub_url("https://api.h5p.org/v1");
        let path = tmp.path().join("settings.json");
        // The move is on disk at once, without any other change of the settings.
        assert_eq!(AppSettings::load_or_default(&path), s);
        // Whoever enters the former address afterwards keeps it.
        s.hub_url = "https://api.h5p.org/v1".into();
        s.save_atomic(&path).unwrap();
        assert_eq!(
            AppSettings::load_or_default(&path).hub_url,
            "https://api.h5p.org/v1"
        );
    }

    #[test]
    fn broken_settings_file_is_renamed_to_bad_and_defaults_used() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("settings.json");
        fs::write(&path, "{ not valid json !!!").unwrap();

        let loaded = AppSettings::load_or_default(&path);
        assert_eq!(loaded, AppSettings::default());
        assert!(!path.exists());
        assert!(tmp.path().join("settings.json.bad").is_file());
    }

    #[test]
    fn recent_files_dedupes_caps_at_ten_and_prunes_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let mut settings = AppSettings::default();
        let mut created = Vec::new();
        for i in 0..12 {
            let p = tmp.path().join(format!("doc-{i}.h5p"));
            fs::write(&p, b"zip").unwrap();
            settings.record_recent_file(&p);
            created.push(p);
        }
        assert_eq!(settings.recent_files.len(), MAX_RECENT_FILES);
        assert_eq!(settings.recent_files[0], created[11].to_string_lossy());

        // Delete one existing file and verify prune drops it
        fs::remove_file(&created[11]).unwrap();
        let pruned = settings.prune_missing_recents();
        assert_eq!(pruned.len(), MAX_RECENT_FILES - 1);
        assert_eq!(pruned[0], created[10].to_string_lossy());
    }
}
