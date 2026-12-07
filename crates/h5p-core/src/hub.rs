use crate::error::{H5pError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

pub const OFFICIAL_HUB_URL: &str = "https://api.h5p.org/v1";
const MAX_HUB_PACKAGE_BYTES: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct HubConfig {
    /// Normalized Hub API base URL (e.g. `https://api.h5p.org/v1` or `https://catharsis.example.org`).
    /// `None` means offline mode (local libraries only).
    pub base_url: Option<String>,
    /// Site UUID v4 used in `POST /content-types` requests (required by both official Hub & Catharsis).
    pub site_uuid: String,
}

fn deserialize_u32_flex<'de, D>(deserializer: D) -> std::result::Result<u32, D::Error>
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

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HubVersion {
    #[serde(default, deserialize_with = "deserialize_u32_flex")]
    pub major: u32,
    #[serde(default, deserialize_with = "deserialize_u32_flex")]
    pub minor: u32,
    #[serde(default, deserialize_with = "deserialize_u32_flex")]
    pub patch: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HubApiVersion {
    #[serde(
        default = "default_api_major",
        deserialize_with = "deserialize_u32_flex"
    )]
    pub major: u32,
    #[serde(default, deserialize_with = "deserialize_u32_flex")]
    pub minor: u32,
}

fn default_api_major() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HubContentType {
    pub id: String,
    #[serde(default)]
    pub version: HubVersion,
    #[serde(default)]
    pub core_api_version_needed: HubApiVersion,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub is_recommended: bool,
    #[serde(default)]
    pub popularity: u64,
    #[serde(default)]
    pub screenshots: Vec<Value>,
    #[serde(default)]
    pub license: Option<Value>,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub example: String,
    #[serde(default)]
    pub tutorial: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub categories: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct HubRegistryResponse {
    #[serde(rename = "contentTypes", default)]
    content_types: Vec<HubContentType>,
}

#[derive(Debug, Deserialize)]
struct SiteRegisterResponse {
    uuid: Option<String>,
}

/// Validates and normalizes an H5P Content Type Hub base URL (supporting both the official
/// `https://api.h5p.org/v1` and custom Catharsis servers like `https://catharsis.example.org`).
/// Empty/whitespace input returns `Ok(None)` (offline mode).
pub fn normalize_hub_base_url(raw: &str) -> Result<Option<String>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://"))
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(H5pError::InvalidPackage(format!(
            "Invalid Hub URL `{trimmed}`: must start with https:// or http://"
        )));
    }
    let mut base = trimmed.trim_end_matches('/').to_string();
    if let Some(stripped) = base.strip_suffix("/content-types") {
        base = stripped.trim_end_matches('/').to_string();
    }
    if base == "https:" || base == "http:" || base.ends_with("://") {
        return Err(H5pError::InvalidPackage(format!(
            "Invalid Hub URL `{trimmed}`: missing host"
        )));
    }
    Ok(Some(base))
}

pub fn validate_machine_name(machine_name: &str) -> Result<&str> {
    let s = machine_name.trim();
    if s.is_empty()
        || s.contains("..")
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(H5pError::InvalidPackage(format!(
            "Invalid H5P machineName `{machine_name}`"
        )));
    }
    Ok(s)
}

fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("H5P-Studio/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(reqwest::redirect::Policy::limited(8))
        .build()
        .map_err(|e| H5pError::InvalidPackage(format!("HTTP client error: {e}")))
}

/// Fetches the content-type registry from an official H5P Hub or Catharsis server.
/// Returns `(site_uuid, content_types)`.
pub async fn fetch_hub_registry(
    base_url: &str,
    existing_uuid: &str,
) -> Result<(String, Vec<HubContentType>)> {
    let client = build_http_client(20)?;
    let base = base_url.trim_end_matches('/');

    // Ensure a valid UUID (try POST /sites once if none stored; fall back to local v4 UUID).
    let site_uuid = if Uuid::parse_str(existing_uuid.trim()).is_ok() {
        existing_uuid.trim().to_string()
    } else {
        let registered = client
            .post(format!("{base}/sites"))
            .send()
            .await
            .ok()
            .filter(|r| r.status().is_success());
        let remote_uuid = match registered {
            Some(resp) => resp
                .json::<SiteRegisterResponse>()
                .await
                .ok()
                .and_then(|s| s.uuid)
                .filter(|u| Uuid::parse_str(u).is_ok()),
            None => None,
        };
        remote_uuid.unwrap_or_else(|| Uuid::new_v4().to_string())
    };

    let url = format!("{base}/content-types");
    let resp = client
        .post(&url)
        .form(&[("uuid", site_uuid.as_str())])
        .send()
        .await
        .map_err(|e| H5pError::InvalidPackage(format!("Failed to reach Hub `{url}`: {e}")))?;

    if !resp.status().is_success() {
        return Err(H5pError::InvalidPackage(format!(
            "Hub `{url}` returned HTTP {}",
            resp.status()
        )));
    }

    let parsed: HubRegistryResponse = resp.json().await.map_err(|e| {
        H5pError::InvalidPackage(format!("Invalid Hub registry JSON from `{url}`: {e}"))
    })?;
    Ok((site_uuid, parsed.content_types))
}

/// Downloads a content-type `.h5p` package from `<base_url>/content-types/<machine_name>`
/// (following redirects such as Catharsis `referToOrigin`) into `dst_path`.
pub async fn download_hub_package(
    base_url: &str,
    machine_name: &str,
    dst_path: &Path,
) -> Result<()> {
    let clean_name = validate_machine_name(machine_name)?;
    let client = build_http_client(90)?;
    let url = format!(
        "{}/content-types/{clean_name}",
        base_url.trim_end_matches('/')
    );

    let mut resp =
        client.get(&url).send().await.map_err(|e| {
            H5pError::InvalidPackage(format!("Failed to download `{clean_name}`: {e}"))
        })?;

    if !resp.status().is_success() {
        return Err(H5pError::InvalidPackage(format!(
            "Hub returned HTTP {} for `{clean_name}`",
            resp.status()
        )));
    }

    let mut file = tokio::fs::File::create(dst_path).await?;
    let mut total: u64 = 0;
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| H5pError::InvalidPackage(format!("Download stream error: {e}")))?
    {
        total = total.saturating_add(chunk.len() as u64);
        if total > MAX_HUB_PACKAGE_BYTES {
            drop(file);
            let _ = tokio::fs::remove_file(dst_path).await;
            return Err(H5pError::InvalidPackage(
                "Hub package exceeds 200 MiB download limit".into(),
            ));
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    Ok(())
}
