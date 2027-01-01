use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;

fn deserialize_u32_flexible<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Value::deserialize(deserializer)?;
    match val {
        Value::Number(n) => n
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| serde::de::Error::custom(format!("expected u32, got {n}"))),
        Value::String(s) => s
            .trim()
            .parse::<u32>()
            .map_err(|_| serde::de::Error::custom(format!("expected u32 string, got `{s}`"))),
        other => Err(serde::de::Error::custom(format!(
            "expected u32 or numeric string, got {other}"
        ))),
    }
}

/// Identifies a specific H5P library version `(machineName, major, minor)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryId {
    pub machine_name: String,
    #[serde(deserialize_with = "deserialize_u32_flexible")]
    pub major_version: u32,
    #[serde(deserialize_with = "deserialize_u32_flexible")]
    pub minor_version: u32,
}

impl LibraryId {
    pub fn new(machine_name: impl Into<String>, major: u32, minor: u32) -> Self {
        Self {
            machine_name: machine_name.into(),
            major_version: major,
            minor_version: minor,
        }
    }

    /// Directory/URL name format: `H5P.Question-1.5`
    pub fn folder_name(&self) -> String {
        format!(
            "{}-{}.{}",
            self.machine_name, self.major_version, self.minor_version
        )
    }

    /// H5P Editor ubername format: `H5P.Question 1.5`
    pub fn ubername(&self) -> String {
        format!(
            "{} {}.{}",
            self.machine_name, self.major_version, self.minor_version
        )
    }

    /// Parses either `H5P.Question 1.5` or `H5P.Question-1.5` (with optional `.patch`).
    pub fn parse(input: &str) -> Option<Self> {
        let trimmed = input.trim();
        let (name, ver) = trimmed
            .rsplit_once(' ')
            .or_else(|| trimmed.rsplit_once('-'))?;
        if name.is_empty() {
            return None;
        }
        let mut parts = ver.split('.');
        let major: u32 = parts.next()?.parse().ok()?;
        let minor: u32 = parts.next()?.parse().ok()?;
        Some(Self {
            machine_name: name.to_string(),
            major_version: major,
            minor_version: minor,
        })
    }
}

impl fmt::Display for LibraryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.folder_name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LibrarySet {
    #[default]
    V128,
    Classic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetPath {
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryDependency {
    pub machine_name: String,
    #[serde(deserialize_with = "deserialize_u32_flexible")]
    pub major_version: u32,
    #[serde(deserialize_with = "deserialize_u32_flexible")]
    pub minor_version: u32,
}

impl LibraryDependency {
    pub fn id(&self) -> LibraryId {
        LibraryId::new(&self.machine_name, self.major_version, self.minor_version)
    }

    pub fn from_id(id: &LibraryId) -> Self {
        Self {
            machine_name: id.machine_name.clone(),
            major_version: id.major_version,
            minor_version: id.minor_version,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryJson {
    pub title: String,
    pub machine_name: String,
    #[serde(deserialize_with = "deserialize_u32_flexible")]
    pub major_version: u32,
    #[serde(deserialize_with = "deserialize_u32_flexible")]
    pub minor_version: u32,
    #[serde(default, deserialize_with = "deserialize_u32_flexible")]
    pub patch_version: u32,
    #[serde(default, deserialize_with = "deserialize_runnable")]
    pub runnable: bool,
    #[serde(default)]
    pub fullscreen: Option<Value>,
    #[serde(default)]
    pub embed_types: Vec<String>,
    #[serde(default)]
    pub preloaded_js: Vec<AssetPath>,
    #[serde(default)]
    pub preloaded_css: Vec<AssetPath>,
    #[serde(default)]
    pub preloaded_dependencies: Vec<LibraryDependency>,
    #[serde(default)]
    pub editor_dependencies: Vec<LibraryDependency>,
    #[serde(default)]
    pub dynamic_dependencies: Vec<LibraryDependency>,
    #[serde(default)]
    pub metadata_settings: Option<Value>,
    #[serde(default)]
    pub add_to: Option<Value>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    /// Lowest H5P core the library works with, `{majorVersion, minorVersion}`.
    #[serde(default)]
    pub core_api: Option<Value>,
}

fn deserialize_runnable<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Value::deserialize(deserializer)?;
    Ok(match val {
        Value::Bool(b) => b,
        Value::Number(n) => n.as_u64().unwrap_or(0) != 0,
        Value::String(s) => s == "1" || s.eq_ignore_ascii_case("true"),
        _ => false,
    })
}

impl LibraryJson {
    pub fn id(&self) -> LibraryId {
        LibraryId::new(&self.machine_name, self.major_version, self.minor_version)
    }

    /// The H5P core version (major, minor) the library needs, if it names one.
    pub fn core_api_needed(&self) -> Option<(u32, u32)> {
        let core = self.core_api.as_ref()?;
        let number = |key: &str| {
            let value = core.get(key)?;
            value
                .as_u64()
                .or_else(|| value.as_str()?.trim().parse().ok())
                .and_then(|n| u32::try_from(n).ok())
        };
        Some((number("majorVersion")?, number("minorVersion")?))
    }

    pub fn supports_fullscreen(&self) -> bool {
        match &self.fullscreen {
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_u64().unwrap_or(0) != 0,
            Some(Value::String(s)) => s == "1" || s.eq_ignore_ascii_case("true"),
            _ => false,
        }
    }
}

/// Represents `h5p.json` at the root of an `.h5p` archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct H5pJson {
    #[serde(default)]
    pub title: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default)]
    pub main_library: String,
    #[serde(default = "default_embed_types")]
    pub embed_types: Vec<String>,
    #[serde(default)]
    pub preloaded_dependencies: Vec<LibraryDependency>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dynamic_dependencies: Vec<LibraryDependency>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub editor_dependencies: Vec<LibraryDependency>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license_extras: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authors: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year_from: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year_to: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub a11y_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_comments: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_title: Option<String>,
    #[serde(flatten)]
    pub extra: HashMap<String, Value>,
}

fn default_language() -> String {
    "en".to_string()
}

fn default_embed_types() -> Vec<String> {
    vec!["iframe".to_string()]
}

impl Default for H5pJson {
    fn default() -> Self {
        Self {
            title: "Untitled H5P".to_string(),
            language: "en".to_string(),
            main_library: String::new(),
            embed_types: default_embed_types(),
            preloaded_dependencies: Vec::new(),
            dynamic_dependencies: Vec::new(),
            editor_dependencies: Vec::new(),
            license: Some("U".to_string()),
            license_version: None,
            license_extras: None,
            authors: None,
            changes: None,
            source: None,
            year_from: None,
            year_to: None,
            default_language: Some("en".to_string()),
            a11y_title: None,
            author_comments: None,
            extra_title: None,
            extra: HashMap::new(),
        }
    }
}

impl H5pJson {
    pub fn main_library_id(&self) -> Option<LibraryId> {
        if self.main_library.is_empty() {
            return None;
        }
        self.preloaded_dependencies
            .iter()
            .find(|d| d.machine_name == self.main_library)
            .map(LibraryDependency::id)
    }

    /// The `h5p.json` written into a saved `.h5p` package. Optional properties whose value is
    /// `null`, `""`, `[]` or `{}` are left out, as H5P's own export does (`H5PExport::createExportFile`).
    /// H5P's validator checks every optional property that is present: an empty `authors` or
    /// `changes` list is read as one entry without `name`/`role` or `date`/`author`/`log`, and an
    /// empty string fails the property's pattern. Drupal, Moodle and WordPress then reject the
    /// package.
    pub fn to_package_json(&self) -> serde_json::Result<Value> {
        const REQUIRED: [&str; 5] = [
            "title",
            "language",
            "mainLibrary",
            "embedTypes",
            "preloadedDependencies",
        ];
        let mut value = serde_json::to_value(self)?;
        if let Value::Object(map) = &mut value {
            map.retain(|key, v| {
                REQUIRED.contains(&key.as_str())
                    || !match v {
                        Value::Null => true,
                        Value::String(s) => s.is_empty(),
                        Value::Array(a) => a.is_empty(),
                        Value::Object(o) => o.is_empty(),
                        Value::Bool(_) | Value::Number(_) => false,
                    }
            });
        }
        Ok(value)
    }

    pub fn to_editor_metadata(&self) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("title".into(), Value::String(self.title.clone()));
        map.insert(
            "license".into(),
            Value::String(self.license.clone().unwrap_or_else(|| "U".into())),
        );
        map.insert(
            "defaultLanguage".into(),
            Value::String(
                self.default_language
                    .clone()
                    .unwrap_or_else(|| self.language.clone()),
            ),
        );
        for (k, opt) in [
            ("licenseVersion", &self.license_version),
            ("licenseExtras", &self.license_extras),
            ("source", &self.source),
            ("a11yTitle", &self.a11y_title),
            ("authorComments", &self.author_comments),
            ("extraTitle", &self.extra_title),
        ] {
            if let Some(v) = opt {
                map.insert(k.into(), Value::String(v.clone()));
            }
        }
        for (k, opt) in [
            ("authors", &self.authors),
            ("changes", &self.changes),
            ("yearFrom", &self.year_from),
            ("yearTo", &self.year_to),
        ] {
            if let Some(v) = opt {
                map.insert(k.into(), v.clone());
            }
        }
        Value::Object(map)
    }
}
