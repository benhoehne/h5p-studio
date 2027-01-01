#![recursion_limit = "256"]

pub mod compat;
pub mod content_check;
pub mod defaults;
pub mod error;
pub mod hub;
pub mod install;
pub mod libraries;
pub mod manifest;
pub mod package;
pub mod paths;
pub mod server;
pub mod session;
pub mod types;

pub use content_check::{check_content, ContentProblem, ContentProblemKind};
pub use error::{H5pError, Result};
pub use hub::{
    normalize_hub_base_url, replaced_hub_url, HubConfig, HubContentType, Installability,
    InstallableReason, InstallableState, OFFICIAL_HUB_URL,
};
pub use install::{InstallOutcome, InstallRequest, InstallSource};
pub use libraries::LibraryStore;
pub use manifest::{CoreAssetManifest, H5pAssetPaths};
pub use server::{start_server, ServerHandle};
pub use session::{
    DocumentSummary, InstalledLibraryInfo, RecoverableSession, SavePayload, WorkspaceManager,
};
pub use types::{H5pJson, LibraryId, LibraryJson, LibrarySet};
