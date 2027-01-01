use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum H5pError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("ZIP archive error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("TOML manifest error: {0}")]
    Toml(#[from] toml::de::Error),

    #[error("Library not found: {0}")]
    LibraryNotFound(String),

    #[error("Invalid library identifier: {0}")]
    InvalidLibraryName(String),

    #[error("Session not found: {0}")]
    SessionNotFound(String),

    #[error("Invalid H5P package: {0}")]
    InvalidPackage(String),

    #[error("Unsafe archive path rejected: {0}")]
    UnsafeArchivePath(PathBuf),

    #[error("Assets directory not found: {0}")]
    AssetsNotFound(String),

    #[error("{library}: {message} Nothing was installed.")]
    CoreTooNew { library: String, message: String },

    #[error("Can't be installed: {0}")]
    NotInstallable(String),

    #[error("Save failed: {0}")]
    SaveFailed(String),
}

pub type Result<T> = std::result::Result<T, H5pError>;
