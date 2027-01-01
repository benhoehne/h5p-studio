//! Installing libraries: read a package, ask, then put all of its new libraries in place or none.
//!
//! The question is asked through an [`InstallApprover`] that the app sets. Without one, nothing is
//! installed.
use crate::error::{H5pError, Result};
use crate::hub::{core_too_new_message, download_hub_package, Installability, InstallableState};
use crate::libraries::InstalledLibrary;
use crate::package::{
    copy_dir_recursive, extract_h5p_package, extract_library_package, resolve_package_libraries,
};
use crate::session::WorkspaceManager;
use crate::types::{H5pJson, LibraryId, LibraryJson, LibrarySet};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::future::Future;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use tempfile::TempDir;
use uuid::Uuid;

/// Limits for each list in the question: it must fit on the screen, whatever a package contains.
const MAX_LINES: usize = 8;
const MAX_LIST_CHARS: usize = 600;
const MAX_NAME_CHARS: usize = 60;
/// Lists what an installation moves, so that an interrupted one can be undone at the next start.
const JOURNAL: &str = ".install.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallSource {
    /// Address of the hub.
    Hub(String),
    /// Name of the chosen file.
    File(String),
    /// A file uploaded in the editor.
    Upload,
    /// Title of an open document that brings the libraries along.
    Document(String),
}

/// A library the installation adds or replaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedLibrary {
    pub machine_name: String,
    /// For a library that gives way, the title of the installed one.
    pub title: String,
    pub major_version: u32,
    pub minor_version: u32,
    pub patch_version: u32,
    pub license: Option<String>,
    /// Patch number of the installed library that gives way, `None` for a new one.
    pub replaces_patch: Option<u32>,
    /// Titles of open documents that use the library that gives way.
    pub used_by: Vec<String>,
}

impl PlannedLibrary {
    pub fn id(&self) -> LibraryId {
        LibraryId::new(&self.machine_name, self.major_version, self.minor_version)
    }

    fn version(&self) -> String {
        format!(
            "{}.{}.{}",
            self.major_version, self.minor_version, self.patch_version
        )
    }

    /// Old and new version if another library gives way, else the version.
    fn change(&self) -> String {
        match self.replaces_patch {
            Some(patch) => format!(
                "{}.{}.{patch} → {}",
                self.major_version,
                self.minor_version,
                self.version()
            ),
            None => self.version(),
        }
    }
}

/// The content type the installation is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallType {
    pub machine_name: String,
    pub title: String,
    pub version: String,
    pub license: Option<String>,
}

/// What the user is asked before libraries are installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallRequest {
    /// The document whose window the request comes from.
    pub session_id: Option<String>,
    pub source: InstallSource,
    pub content_type: Option<InstallType>,
    pub libraries: Vec<PlannedLibrary>,
}

/// Names come from the package: keeps them on one line, short, and free of control characters.
fn plain_name(raw: &str) -> String {
    let is_invisible = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let clean: String = raw
        .chars()
        .map(|c| if is_invisible(c) { ' ' } else { c })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= MAX_NAME_CHARS {
        return clean;
    }
    let short: String = clean.chars().take(MAX_NAME_CHARS - 1).collect();
    format!("{short}…")
}

fn license_or_unknown(license: Option<&str>) -> String {
    match license.map(plain_name).filter(|l| !l.is_empty()) {
        Some(license) => license,
        None => "not stated".into(),
    }
}

/// One line per entry. A long list runs on, with the short form of the entries, and ends early.
fn bullet_list(entries: &[(String, String)]) -> String {
    let chars = |text: &str| text.chars().count();
    let total: usize = entries.iter().map(|(long, _)| chars(long)).sum();
    if entries.len() <= MAX_LINES && total <= MAX_LIST_CHARS {
        let lines: Vec<String> = entries
            .iter()
            .map(|(long, _)| format!("• {long}"))
            .collect();
        return lines.join("\n");
    }
    let mut text = String::new();
    for (i, (_, short)) in entries.iter().enumerate() {
        if i > 0 && chars(&text) + chars(short) > MAX_LIST_CHARS {
            return format!("{text} … and {} more", entries.len() - i);
        }
        if i > 0 {
            text.push_str(", ");
        }
        text.push_str(short);
    }
    text
}

/// The machine name is always there: a package can give a library any title.
fn library_list(libraries: &[&PlannedLibrary]) -> String {
    let entries: Vec<(String, String)> = libraries
        .iter()
        .map(|l| {
            let name = plain_name(&l.machine_name);
            (
                format!("{} ({name}) {}", plain_name(&l.title), l.change()),
                format!("{name} {}", l.change()),
            )
        })
        .collect();
    bullet_list(&entries)
}

impl InstallRequest {
    /// The question in words.
    pub fn question(&self) -> String {
        let mut parts = Vec::new();
        let source = match &self.source {
            InstallSource::Hub(url) => format!("Content Type Hub, {}", plain_name(url)),
            InstallSource::File(name) => format!("file “{}”", plain_name(name)),
            InstallSource::Upload => "file uploaded in the editor".into(),
            InstallSource::Document(title) => format!("document “{}”", plain_name(title)),
        };
        parts.push(match &self.content_type {
            Some(t) => format!(
                "Install {} {} ({})?\nSource: {source}\nLicense: {}",
                plain_name(&t.title),
                t.version,
                plain_name(&t.machine_name),
                license_or_unknown(t.license.as_deref())
            ),
            None => format!("Install libraries?\nSource: {source}"),
        });

        let (added, replaced): (Vec<&PlannedLibrary>, Vec<&PlannedLibrary>) = self
            .libraries
            .iter()
            .partition(|l| l.replaces_patch.is_none());
        for (heading, libraries) in [("New", &added), ("Replaced", &replaced)] {
            if !libraries.is_empty() {
                let list = library_list(libraries);
                parts.push(format!("{heading} ({}):\n{list}", libraries.len()));
            }
        }

        let mut licenses: BTreeMap<String, usize> = BTreeMap::new();
        for library in &self.libraries {
            *licenses
                .entry(license_or_unknown(library.license.as_deref()))
                .or_default() += 1;
        }
        let licenses: Vec<(String, String)> = licenses
            .iter()
            .map(|(name, count)| format!("{name} ({count})"))
            .map(|entry| (entry.clone(), entry))
            .collect();
        parts.push(format!(
            "Licenses of the libraries:\n{}",
            bullet_list(&licenses)
        ));

        let mut used: BTreeMap<&str, usize> = BTreeMap::new();
        for title in self.libraries.iter().flat_map(|l| &l.used_by) {
            *used.entry(title).or_default() += 1;
        }
        if !used.is_empty() {
            let names: Vec<(String, String)> = used
                .iter()
                .map(|(title, count)| {
                    let noun = if *count == 1 { "library" } else { "libraries" };
                    format!("“{}” ({count} {noun})", plain_name(title))
                })
                .map(|entry| (entry.clone(), entry))
                .collect();
            parts.push(format!(
                "Libraries used by an open document are replaced:\n{}",
                bullet_list(&names)
            ));
        }
        if matches!(self.source, InstallSource::Document(_)) {
            parts.push("“Cancel” keeps them in the document only.".into());
        }
        parts.join("\n\n")
    }

    /// Does a yes to this question also cover `now`, the plan at the time of the installation?
    /// It may contain less, but nothing the user was not told.
    fn covers(&self, now: &InstallRequest) -> bool {
        now.libraries.iter().all(|library| {
            self.libraries.iter().any(|told| {
                told.id() == library.id()
                    && told.patch_version == library.patch_version
                    && told.replaces_patch == library.replaces_patch
                    && is_part_of(&library.used_by, &told.used_by)
            })
        })
    }
}

/// Are all `titles` in `told`, each at least as often?
fn is_part_of(titles: &[String], told: &[String]) -> bool {
    let count = |list: &[String], title: &String| list.iter().filter(|t| *t == title).count();
    titles.iter().all(|t| count(titles, t) <= count(told, t))
}

/// Asks the user; `true` means install.
pub type InstallApprover =
    Arc<dyn Fn(InstallRequest) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallOutcome {
    /// The libraries put in place; empty if the package has nothing new.
    Installed(Vec<LibraryId>),
    /// The answer was no. Nothing was changed.
    Declined,
}

/// What an uploaded package contains, after its libraries were installed.
#[derive(Debug)]
pub struct UploadedPackage {
    pub h5p_json: H5pJson,
    pub content_json: Value,
    pub installed: Vec<LibraryId>,
}

type LibraryFolder = (PathBuf, LibraryJson);

/// Reads the library folders of an unpacked package. Fails if one of them is invalid or needs a
/// newer H5P core than `core`, so that a package is taken as a whole or not at all. Such a library
/// is left out instead if `dispensable` says that it would not be installed anyway.
fn read_library_folders(
    embedded_libs_dir: &Path,
    core: (u32, u32),
    dispensable: &dyn Fn(&LibraryJson) -> bool,
) -> Result<Vec<LibraryFolder>> {
    let mut folders = Vec::new();
    if !embedded_libs_dir.is_dir() {
        return Ok(folders);
    }
    for entry in fs::read_dir(embedded_libs_dir)? {
        let entry = entry?;
        let dir = entry.path();
        let folder_name = entry.file_name().to_string_lossy().to_string();
        let json_path = dir.join("library.json");
        if folder_name.starts_with('.') || !json_path.is_file() {
            continue;
        }
        let meta: LibraryJson =
            serde_json::from_str(&fs::read_to_string(&json_path)?).map_err(|e| {
                H5pError::InvalidPackage(format!("Invalid library.json in `{folder_name}`: {e}"))
            })?;
        if let Err(error) = check_library(&folder_name, &meta, core) {
            if dispensable(&meta) {
                continue;
            }
            return Err(error);
        }
        folders.push((dir, meta));
    }
    folders.sort_by(|a, b| a.1.id().cmp(&b.1.id()));
    Ok(folders)
}

fn check_library(folder_name: &str, meta: &LibraryJson, core: (u32, u32)) -> Result<()> {
    // The rule of H5P for machine names.
    let name = &meta.machine_name;
    let is_valid = (1..=255).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b));
    if !is_valid {
        return Err(H5pError::InvalidPackage(format!(
            "Invalid machine name in `{}`",
            plain_name(folder_name)
        )));
    }
    let expected = meta.id().folder_name();
    if folder_name != expected {
        return Err(H5pError::InvalidPackage(format!(
            "Library folder `{}` does not match library.json `{expected}`",
            plain_name(folder_name)
        )));
    }
    match meta.core_api_needed().filter(|needed| *needed > core) {
        Some(needed) => Err(H5pError::CoreTooNew {
            library: plain_name(&meta.title),
            message: core_too_new_message(needed, core),
        }),
        None => Ok(()),
    }
}

/// Fails if `folder` is there under another spelling. File systems that ignore case take
/// `Test.Type-1.0` and `test.type-1.0` for the same folder, and one library would replace the other.
fn check_spelling(user_dir: &Path, folder: &str) -> Result<()> {
    if !user_dir.join(folder).exists() {
        return Ok(());
    }
    for entry in fs::read_dir(user_dir)? {
        if entry?.file_name() == folder {
            return Ok(());
        }
    }
    Err(H5pError::InvalidPackage(format!(
        "`{folder}` is already installed with other upper and lower case letters"
    )))
}

/// A move of the installation: `folder` gets a new library, the old one waits in `backup`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Move {
    folder: String,
    backup: Option<String>,
}

/// Goes on after an error, to restore as much as possible, and returns the first one.
fn undo_moves(user_dir: &Path, moves: &[Move]) -> io::Result<()> {
    let undo = |step: &Move| {
        let place = user_dir.join(&step.folder);
        match &step.backup {
            Some(backup) => {
                let backup = user_dir.join(backup);
                // Without a backup folder the old library was not moved yet.
                if backup.is_dir() {
                    if place.exists() {
                        fs::remove_dir_all(&place)?;
                    }
                    fs::rename(&backup, &place)?;
                }
            }
            None if place.exists() => fs::remove_dir_all(&place)?,
            None => {}
        }
        Ok(())
    };
    let mut result = Ok(());
    for step in moves.iter().rev() {
        result = result.and(undo(step));
    }
    result
}

/// Undoes what an installation left that could not be completed or undone. `true` if there was
/// something: the libraries have to be read again then.
fn finish_journal(user_dir: &Path) -> Result<bool> {
    let journal = user_dir.join(JOURNAL);
    if !journal.is_file() {
        return Ok(false);
    }
    // An unreadable journal was not written completely: no library had been moved yet.
    let moves: Vec<Move> = serde_json::from_slice(&fs::read(&journal)?).unwrap_or_default();
    undo_moves(user_dir, &moves)?;
    fs::remove_file(&journal)?;
    Ok(true)
}

/// Name of the library folder that `name` was moved away from or copied for:
/// `.<folder>.<uuid>.old` or `.tmp`.
fn leftover_of<'a>(name: &'a str, suffix: &str) -> Option<&'a str> {
    let (folder, id) = name
        .strip_prefix('.')?
        .strip_suffix(suffix)?
        .rsplit_once('.')?;
    Uuid::parse_str(id).is_ok().then_some(folder)
}

/// Deletes an installed library together with its backups, which the clean-up at start would take
/// for the only copy.
fn delete_library(user_dir: &Path, folder: &str) -> Result<()> {
    for entry in fs::read_dir(user_dir)? {
        let entry = entry?;
        if leftover_of(&entry.file_name().to_string_lossy(), ".old") == Some(folder) {
            fs::remove_dir_all(entry.path())?;
        }
    }
    fs::remove_dir_all(user_dir.join(folder))?;
    Ok(())
}

/// Writes the journal to the disk before anything is moved.
fn write_journal(journal: &Path, moves: &[Move]) -> Result<()> {
    let content = serde_json::to_vec(moves)?;
    let mut file = fs::File::create(journal)?;
    file.write_all(&content)?;
    file.sync_all()?;
    Ok(())
}

/// Puts all `folders` into `user_dir`, or none: after an error everything is as before.
fn install_folders(
    folders: &[LibraryFolder],
    user_dir: &Path,
    rename: &dyn Fn(&Path, &Path) -> io::Result<()>,
) -> Result<()> {
    if folders.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(user_dir)?;
    // Its backups may be the only copy of a library, and a new journal would forget them.
    finish_journal(user_dir)?;
    // On the same volume as the target, so that the second step only has to rename.
    let staging = tempfile::Builder::new()
        .prefix(".install-")
        .tempdir_in(user_dir)?;
    let mut moves = Vec::new();
    for (source, meta) in folders {
        let folder = meta.id().folder_name();
        check_spelling(user_dir, &folder)?;
        copy_dir_recursive(source, &staging.path().join(&folder))?;
        let backup = user_dir
            .join(&folder)
            .exists()
            .then(|| format!(".{folder}.{}.old", Uuid::new_v4()));
        moves.push(Move { folder, backup });
    }

    let journal = user_dir.join(JOURNAL);
    if let Err(error) = write_journal(&journal, &moves) {
        let _ = fs::remove_file(&journal);
        return Err(error);
    }
    let moved = moves.iter().try_for_each(|step| {
        let place = user_dir.join(&step.folder);
        if let Some(backup) = &step.backup {
            rename(&place, &user_dir.join(backup))?;
        }
        rename(&staging.path().join(&step.folder), &place)
    });
    // Without the journal the installation counts as complete.
    if let Err(error) = moved.and_then(|()| fs::remove_file(&journal)) {
        // If this fails as well, the journal stays, and the next installation or start tries again.
        undo_moves(user_dir, &moves)?;
        let _ = fs::remove_file(&journal);
        return Err(H5pError::Io(error));
    }
    for backup in moves.iter().filter_map(|step| step.backup.as_ref()) {
        let _ = fs::remove_dir_all(user_dir.join(backup));
    }
    Ok(())
}

/// Undoes an installation that was interrupted (the app was ended) and removes its leftovers. To be
/// called once at start, before the libraries are read.
pub fn clean_up_interrupted_install(user_dir: &Path) -> Result<()> {
    if !user_dir.is_dir() {
        return Ok(());
    }
    finish_journal(user_dir)?;
    for entry in fs::read_dir(user_dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        let backup_of = leftover_of(&name, ".old").map(|folder| user_dir.join(folder));
        let is_leftover = name.starts_with(".install-")
            || backup_of.is_some()
            || leftover_of(&name, ".tmp").is_some();
        let only_copy_of = backup_of.filter(|folder| !folder.exists());
        if !entry.path().is_dir() {
            continue;
        }
        if let Some(folder) = only_copy_of {
            fs::rename(entry.path(), folder)?;
        } else if is_leftover {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Ok(())
}

/// An unpacked package. What of it would be installed is decided by [`WorkspaceManager::plan`].
struct StagedInstall {
    /// All libraries of the package.
    folders: Vec<LibraryFolder>,
    session_id: Option<String>,
    source: InstallSource,
    content_type: Option<InstallType>,
    /// Removes the unpacked files when the installation is over or given up.
    _dir: Option<TempDir>,
}

/// Says that a document has a request of its editor open, see
/// [`WorkspaceManager::begin_install_request`].
pub(crate) struct OpenInstallRequest {
    workspace: Arc<WorkspaceManager>,
    session_id: String,
}

impl Drop for OpenInstallRequest {
    fn drop(&mut self) {
        let mut open = self.workspace.install_requests.lock();
        open.remove(&self.session_id);
    }
}

fn temp_dir(prefix: &str) -> Result<TempDir> {
    Ok(tempfile::Builder::new().prefix(prefix).tempdir()?)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| H5pError::Io(io::Error::other(e)))?
}

impl WorkspaceManager {
    /// Sets who is asked before libraries are installed.
    pub fn set_install_approver(&self, approver: InstallApprover) {
        *self.install_approver.write() = Some(approver);
    }

    fn core_version(&self) -> (u32, u32) {
        (self.manifest.core_api_major, self.manifest.core_api_minor)
    }

    /// Can this content type be installed freely? The only place that decides it, for the type list
    /// of the editor, the installation and other parts of the app.
    pub fn installability(&self, machine_name: &str) -> Installability {
        let Some(entry) = self
            .hub_cached_content_types()
            .into_iter()
            .find(|t| t.id == machine_name)
        else {
            return Installability::not_in_catalog();
        };
        let answer = entry.installability(self.core_version());
        match self.refused_types.read().get(machine_name) {
            Some(message) if answer.state != InstallableState::No => {
                Installability::core_too_new(message.clone(), answer.license)
            }
            _ => answer,
        }
    }

    /// Titles of open documents by the installed libraries they use.
    fn documents_by_library(&self) -> HashMap<LibraryId, Vec<String>> {
        let installed = self.libraries().prepared_view(LibrarySet::V128);
        let mut users: HashMap<LibraryId, Vec<String>> = HashMap::new();
        for session in self.open_sessions() {
            let (title, main, content, view) = {
                let s = session.read();
                let Some(main) = s.h5p_json.main_library_id() else {
                    continue;
                };
                (
                    s.h5p_json.title.clone(),
                    main,
                    s.content_json.clone(),
                    Arc::clone(&s.library_view),
                )
            };
            let (_, libraries, _) = resolve_package_libraries(&main, &content, &view);
            for library in libraries {
                // A document can carry a newer copy of its own.
                let uses_installed = installed
                    .get(&library.id)
                    .is_some_and(|i| i.dir == library.dir);
                if uses_installed {
                    users.entry(library.id).or_default().push(title.clone());
                }
            }
        }
        users
    }

    fn stage(
        &self,
        embedded_libs_dir: &Path,
        dir: Option<TempDir>,
        source: InstallSource,
        session_id: Option<&str>,
        main_library: Option<&str>,
    ) -> Result<StagedInstall> {
        let installed = self.libraries().prepared_view(LibrarySet::V128);
        // A document stays as it is: only what it would add to the app has to be right.
        let is_document = matches!(source, InstallSource::Document(_));
        let folders = read_library_folders(embedded_libs_dir, self.core_version(), &|meta| {
            is_document && !is_newer(meta, &installed)
        })?;
        let content_type = main_library.and_then(|name| {
            folders
                .iter()
                .rev()
                .map(|(_, meta)| meta)
                .find(|meta| meta.machine_name == name)
                .map(|meta| InstallType {
                    machine_name: meta.machine_name.clone(),
                    title: meta.title.clone(),
                    version: format!(
                        "{}.{}.{}",
                        meta.major_version, meta.minor_version, meta.patch_version
                    ),
                    license: meta
                        .license
                        .clone()
                        .or_else(|| self.installability(name).license),
                })
        });
        Ok(StagedInstall {
            folders,
            session_id: session_id.map(str::to_string),
            source,
            content_type,
            _dir: dir,
        })
    }

    /// Undoes what an earlier installation left. Needed before a plan is made: until then an
    /// installed library can be missing. The caller holds `install_lock`.
    fn finish_earlier_install(&self, user_dir: &Path) -> Result<()> {
        if finish_journal(user_dir)? {
            self.rescan_libraries()?;
        }
        Ok(())
    }

    /// Deletes a library from the user's folder.
    pub fn delete_user_library(&self, folder_name: &str) -> Result<()> {
        let user_dir = self.user_libraries_dir()?;
        if folder_name.is_empty()
            || folder_name.contains('/')
            || folder_name.contains('\\')
            || folder_name.contains("..")
            || folder_name.starts_with('.')
        {
            return Err(H5pError::UnsafeArchivePath(PathBuf::from(folder_name)));
        }
        let _guard = self.install_lock.lock();
        self.finish_earlier_install(user_dir)?;
        if !user_dir.join(folder_name).is_dir() {
            return Err(H5pError::LibraryNotFound(format!(
                "User-installed library `{folder_name}` not found (bundled libraries cannot be deleted)"
            )));
        }
        let deleted = delete_library(user_dir, folder_name);
        self.rescan_libraries()?;
        deleted
    }

    /// What of the package is new or newer than the installed libraries right now.
    fn plan(&self, staged: &StagedInstall) -> Result<(Vec<LibraryFolder>, InstallRequest)> {
        let installed = self.libraries().prepared_view(LibrarySet::V128);
        let folders: Vec<LibraryFolder> = staged
            .folders
            .iter()
            .filter(|(_, meta)| is_newer(meta, &installed))
            .cloned()
            .collect();
        let users = if folders.is_empty() {
            HashMap::new()
        } else {
            self.documents_by_library()
        };
        let user_dir = self.user_libraries_dir()?;
        let mut libraries = Vec::new();
        for (_, meta) in &folders {
            check_spelling(user_dir, &meta.id().folder_name())?;
            let replaced = installed.get(&meta.id());
            libraries.push(PlannedLibrary {
                machine_name: meta.machine_name.clone(),
                title: replaced.map_or(&meta.title, |i| &i.meta.title).clone(),
                major_version: meta.major_version,
                minor_version: meta.minor_version,
                patch_version: meta.patch_version,
                license: meta.license.clone(),
                replaces_patch: replaced.map(|i| i.meta.patch_version),
                used_by: users.get(&meta.id()).cloned().unwrap_or_default(),
            });
        }
        let request = InstallRequest {
            session_id: staged.session_id.clone(),
            source: staged.source.clone(),
            content_type: staged.content_type.clone(),
            libraries,
        };
        Ok((folders, request))
    }

    /// Registers a request of a document's editor until the returned value is dropped. `None` if
    /// the document has one already: a page could open any number of them.
    pub(crate) fn begin_install_request(
        self: &Arc<Self>,
        session_id: &str,
    ) -> Option<OpenInstallRequest> {
        let is_first = self.install_requests.lock().insert(session_id.to_string());
        is_first.then(|| OpenInstallRequest {
            workspace: Arc::clone(self),
            session_id: session_id.to_string(),
        })
    }

    /// Asks (unless `ask` is off) and installs. One question at a time. Asks again if something
    /// changed meanwhile that the question didn't say.
    async fn ask_and_install(
        self: &Arc<Self>,
        staged: StagedInstall,
        ask: bool,
    ) -> Result<InstallOutcome> {
        let staged = Arc::new(staged);
        let plan = || {
            let (ws, staged) = (Arc::clone(self), Arc::clone(&staged));
            blocking(move || {
                let _guard = ws.install_lock.lock();
                ws.finish_earlier_install(ws.user_libraries_dir()?)?;
                Ok(ws.plan(&staged)?.1)
            })
        };
        // Don't wait for the answer to another question if there is nothing to ask.
        if plan().await?.libraries.is_empty() {
            return Ok(InstallOutcome::Installed(Vec::new()));
        }
        let _one_question = match ask {
            true => Some(self.install_question.lock().await),
            false => None,
        };
        loop {
            let mut approved = None;
            if ask {
                let request = plan().await?;
                if request.libraries.is_empty() {
                    return Ok(InstallOutcome::Installed(Vec::new()));
                }
                let approver = self.install_approver.read().clone();
                let answer = match approver {
                    Some(approver) => approver(request.clone()).await,
                    None => false,
                };
                if !answer {
                    return Ok(InstallOutcome::Declined);
                }
                approved = Some(request);
            }
            let (ws, staged) = (Arc::clone(self), Arc::clone(&staged));
            let installed = blocking(move || ws.install_staged(&staged, approved.as_ref())).await?;
            if let Some(ids) = installed {
                return Ok(InstallOutcome::Installed(ids));
            }
        }
    }

    /// `None` if the package would now do something that `approved` doesn't cover.
    fn install_staged(
        &self,
        staged: &StagedInstall,
        approved: Option<&InstallRequest>,
    ) -> Result<Option<Vec<LibraryId>>> {
        let user_dir = self.user_libraries_dir()?;
        let _guard = self.install_lock.lock();
        self.finish_earlier_install(user_dir)?;
        let (folders, request) = self.plan(staged)?;
        if approved.is_some_and(|approved| !approved.covers(&request)) {
            return Ok(None);
        }
        if folders.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let result = install_folders(&folders, user_dir, &|from, to| fs::rename(from, to));
        // After an error too: undoing it may have failed in part.
        let rescanned = self.rescan_libraries();
        result?;
        rescanned?;
        Ok(Some(folders.iter().map(|(_, meta)| meta.id()).collect()))
    }

    /// Downloads a content type from the configured hub and installs its libraries.
    pub async fn install_library_from_hub(
        self: &Arc<Self>,
        session_id: Option<&str>,
        machine_name: &str,
    ) -> Result<InstallOutcome> {
        let Some(base_url) = self.hub_config().base_url else {
            return Err(H5pError::InvalidPackage(
                "No Content Type Hub configured (offline mode)".into(),
            ));
        };
        let answer = self.installability(machine_name);
        if answer.state == InstallableState::No {
            return Err(H5pError::NotInstallable(answer.message));
        }
        let dir = temp_dir("h5p-hub-dl-")?;
        let package = dir.path().join("package.h5p");
        download_hub_package(&base_url, machine_name, &package).await?;
        let staged = self
            .stage_package(
                package,
                InstallSource::Hub(base_url.clone()),
                session_id,
                Some(machine_name),
            )
            .await;
        if let Err(H5pError::CoreTooNew { message, .. }) = &staged {
            // Another hub may have been chosen during the download.
            if self.hub_config().base_url.as_ref() == Some(&base_url) {
                self.refused_types
                    .write()
                    .insert(machine_name.to_string(), message.clone());
            }
        }
        self.ask_and_install(staged?, true).await
    }

    /// Installs the libraries of an `.h5p` file the user has chosen.
    pub async fn install_libraries_from_file(
        self: &Arc<Self>,
        session_id: Option<&str>,
        path: &Path,
    ) -> Result<InstallOutcome> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let source = InstallSource::File(name);
        let staged = self
            .stage_package(path.to_path_buf(), source, session_id, None)
            .await?;
        self.ask_and_install(staged, true).await
    }

    /// Unpacks a package for its libraries only. `main_library` defaults to the one in h5p.json.
    async fn stage_package(
        self: &Arc<Self>,
        package: PathBuf,
        source: InstallSource,
        session_id: Option<&str>,
        main_library: Option<&str>,
    ) -> Result<StagedInstall> {
        self.user_libraries_dir()?;
        let ws = Arc::clone(self);
        let session_id = session_id.map(str::to_string);
        let main_library = main_library.map(str::to_string);
        blocking(move || {
            let dir = temp_dir("h5p-lib-import-")?;
            extract_library_package(&package, dir.path())?;
            let main_library = main_library.or_else(|| {
                let raw = fs::read_to_string(dir.path().join("h5p.json")).ok()?;
                let h5p: H5pJson = serde_json::from_str(&raw).ok()?;
                Some(h5p.main_library)
            });
            ws.stage(
                &dir.path().join("embedded_libs"),
                Some(dir),
                source,
                session_id.as_deref(),
                main_library.as_deref(),
            )
        })
        .await
    }

    /// Takes over a package uploaded in the editor: installs its libraries and copies its media
    /// into the document. `None` if the answer was no; the document stays as it is then.
    pub async fn install_uploaded_h5p(
        self: &Arc<Self>,
        session_id: &str,
        archive_path: &Path,
    ) -> Result<Option<UploadedPackage>> {
        let content_dir = self.get_session(session_id)?.read().content_dir();
        let unpacked = temp_dir("h5p-upload-stage-")?;
        let root = unpacked.path().to_path_buf();
        let archive = archive_path.to_path_buf();
        let ws = Arc::clone(self);
        let id = session_id.to_string();
        let (package, staged) = blocking(move || {
            let package = extract_h5p_package(&archive, &root)?;
            let staged = ws.stage(
                &root.join("embedded_libs"),
                None,
                InstallSource::Upload,
                Some(&id),
                Some(&package.h5p_json.main_library),
            )?;
            Ok((package, staged))
        })
        .await?;

        let installed = match self.ask_and_install(staged, true).await? {
            InstallOutcome::Installed(ids) => ids,
            InstallOutcome::Declined => return Ok(None),
        };
        let ws = Arc::clone(self);
        let id = session_id.to_string();
        blocking(move || {
            // The document may have been closed while the question was open.
            ws.get_session(&id)?;
            copy_media(&unpacked.path().join("content"), &content_dir)?;
            Ok(Some(UploadedPackage {
                h5p_json: package.h5p_json,
                content_json: package.content_json,
                installed,
            }))
        })
        .await
    }

    /// The libraries an open document brings along that are new or newer than the installed ones.
    pub fn document_install_request(&self, session_id: &str) -> Result<InstallRequest> {
        Ok(self.plan(&self.stage_document(session_id)?)?.1)
    }

    fn stage_document(&self, session_id: &str) -> Result<StagedInstall> {
        let session = self.get_session(session_id)?;
        let (dir, title, main) = {
            let s = session.read();
            (
                s.work_dir.join("embedded_libs"),
                s.h5p_json.title.clone(),
                s.h5p_json.main_library.clone(),
            )
        };
        self.stage(
            &dir,
            None,
            InstallSource::Document(title),
            Some(session_id),
            Some(&main),
        )
    }

    /// Installs the libraries an open document brings along. `ask` is off if the user has chosen in
    /// the settings that this happens without a question.
    pub async fn install_document_libraries(
        self: &Arc<Self>,
        session_id: &str,
        ask: bool,
    ) -> Result<InstallOutcome> {
        let ws = Arc::clone(self);
        let id = session_id.to_string();
        let staged = blocking(move || ws.stage_document(&id)).await?;
        self.ask_and_install(staged, ask).await
    }
}

fn is_newer(meta: &LibraryJson, installed: &HashMap<LibraryId, InstalledLibrary>) -> bool {
    installed
        .get(&meta.id())
        .is_none_or(|i| meta.patch_version > i.meta.patch_version)
}

/// Copies everything but `content.json`.
fn copy_media(from: &Path, to: &Path) -> Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == "content.json" {
            continue;
        }
        let (source, target) = (entry.path(), to.join(&name));
        if source.is_dir() {
            copy_dir_recursive(&source, &target)?;
        } else if source.is_file() {
            fs::copy(&source, &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::Cell;

    fn folder(root: &Path, name: &str, patch: u32) -> LibraryFolder {
        let meta: LibraryJson = serde_json::from_value(json!({
            "title": name, "machineName": name, "majorVersion": 1, "minorVersion": 0,
            "patchVersion": patch
        }))
        .unwrap();
        let dir = root.join(format!("{patch}")).join(meta.id().folder_name());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("library.json"), patch.to_string()).unwrap();
        (dir, meta)
    }

    /// Names below `dir`, hidden ones included, with the patch written into the library.
    fn state(dir: &Path) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = fs::read_dir(dir)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                let patch = fs::read_to_string(e.path().join("library.json")).unwrap_or_default();
                (e.file_name().to_string_lossy().to_string(), patch)
            })
            .collect();
        found.sort();
        found
    }

    fn pair(name: &str, patch: &str) -> (String, String) {
        (name.into(), patch.into())
    }

    #[test]
    fn an_error_at_any_step_leaves_everything_as_before() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("user");
        let old = [folder(tmp.path(), "A", 1), folder(tmp.path(), "C", 1)];
        install_folders(&old, &user, &|a, b| fs::rename(a, b)).unwrap();
        let before = state(&user);
        assert_eq!(before, [pair("A-1.0", "1"), pair("C-1.0", "1")]);

        let new = [
            folder(tmp.path(), "A", 2),
            folder(tmp.path(), "B", 2),
            folder(tmp.path(), "C", 2),
        ];
        // A and C are replaced (two renames each), B is new (one).
        for failing in 0..5 {
            let count = Cell::new(0);
            let result = install_folders(&new, &user, &|a, b| {
                let n = count.replace(count.get() + 1);
                if n == failing {
                    return Err(io::Error::other("disk error"));
                }
                fs::rename(a, b)
            });
            assert!(result.is_err(), "rename {failing}");
            assert_eq!(state(&user), before, "rename {failing}");
        }
        install_folders(&new, &user, &|a, b| fs::rename(a, b)).unwrap();
        assert_eq!(
            state(&user),
            [pair("A-1.0", "2"), pair("B-1.0", "2"), pair("C-1.0", "2")]
        );
    }

    #[test]
    fn an_unreadable_library_in_the_package_installs_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("user");
        let good = folder(tmp.path(), "A", 1);
        let mut missing = folder(tmp.path(), "B", 1);
        missing.0 = tmp.path().join("gone");
        assert!(install_folders(&[good, missing], &user, &|a, b| fs::rename(a, b)).is_err());
        assert!(state(&user).is_empty());
    }

    #[test]
    fn an_interrupted_installation_is_undone_at_the_next_start() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("user");
        fs::create_dir_all(&user).unwrap();
        let write = |name: &str, patch: &str| {
            fs::create_dir_all(user.join(name)).unwrap();
            fs::write(user.join(name).join("library.json"), patch).unwrap();
        };
        // A was replaced, B added, C not reached yet when the app ended.
        let backup = format!(".A-1.0.{}.old", Uuid::new_v4());
        write("A-1.0", "2");
        write(&backup, "1");
        write("B-1.0", "2");
        write("C-1.0", "1");
        write(".install-abc", "");
        let moves = json!([
            {"folder": "A-1.0", "backup": backup},
            {"folder": "B-1.0", "backup": null},
            {"folder": "C-1.0", "backup": ".C-1.0.x.old"}
        ]);
        fs::write(user.join(JOURNAL), moves.to_string()).unwrap();

        clean_up_interrupted_install(&user).unwrap();
        assert_eq!(state(&user), [pair("A-1.0", "1"), pair("C-1.0", "1")]);
        clean_up_interrupted_install(&user).unwrap();
        clean_up_interrupted_install(&tmp.path().join("none")).unwrap();
    }

    #[test]
    fn a_failed_rollback_is_finished_before_the_next_installation() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path().join("user");
        let rename = |a: &Path, b: &Path| fs::rename(a, b);
        install_folders(&[folder(tmp.path(), "A", 1)], &user, &rename).unwrap();
        // What a failed rollback leaves: A moved away, its journal still there.
        let backup = format!(".A-1.0.{}.old", Uuid::new_v4());
        fs::rename(user.join("A-1.0"), user.join(&backup)).unwrap();
        let moves = [Move {
            folder: "A-1.0".into(),
            backup: Some(backup),
        }];
        write_journal(&user.join(JOURNAL), &moves).unwrap();

        install_folders(&[folder(tmp.path(), "B", 1)], &user, &rename).unwrap();
        clean_up_interrupted_install(&user).unwrap();
        assert_eq!(state(&user), [pair("A-1.0", "1"), pair("B-1.0", "1")]);
    }

    #[test]
    fn undoing_goes_on_after_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let user = tmp.path();
        fs::create_dir_all(user.join("a.old")).unwrap();
        fs::write(user.join("a.old/library.json"), "1").unwrap();
        // A file in place of the folder can't be removed as one.
        fs::create_dir_all(user.join("b.old")).unwrap();
        fs::write(user.join("B-1.0"), "").unwrap();
        let step = |folder: &str, backup: &str| Move {
            folder: folder.into(),
            backup: Some(backup.into()),
        };
        let moves = [step("A-1.0", "a.old"), step("B-1.0", "b.old")];
        assert!(undo_moves(user, &moves).is_err());
        assert!(user.join("A-1.0/library.json").is_file());
    }

    #[test]
    fn the_clean_up_puts_back_the_only_copy_of_a_library() {
        let tmp = tempfile::tempdir().unwrap();
        let write = |name: String, patch: &str| {
            fs::create_dir_all(tmp.path().join(&name)).unwrap();
            fs::write(tmp.path().join(name).join("library.json"), patch).unwrap();
        };
        write(format!(".A-1.0.{}.old", Uuid::new_v4()), "1");
        write(format!(".B-1.0.{}.old", Uuid::new_v4()), "1");
        write("B-1.0".into(), "2");
        write(format!(".C-1.0.{}.tmp", Uuid::new_v4()), "1");
        clean_up_interrupted_install(tmp.path()).unwrap();
        assert_eq!(state(tmp.path()), [pair("A-1.0", "1"), pair("B-1.0", "2")]);
    }

    #[test]
    fn the_question_stays_short_whatever_the_package_contains() {
        let library = |i: usize, replaces_patch| PlannedLibrary {
            machine_name: format!("Test.{i}.{}", "x".repeat(200)),
            title: "y, z ".repeat(50),
            major_version: u32::MAX,
            minor_version: u32::MAX,
            patch_version: u32::MAX,
            license: Some(format!("{i} {}", "l".repeat(200))),
            replaces_patch,
            used_by: vec![format!("{i} {}", "t".repeat(200))],
        };
        for count in [8, 60] {
            let request = InstallRequest {
                session_id: None,
                source: InstallSource::Document("d".repeat(500)),
                content_type: None,
                libraries: (0..count)
                    .flat_map(|i| [library(i, None), library(i + 100, Some(1))])
                    .collect(),
            };
            let text = request.question();
            assert!(text.chars().count() < 3000, "{}", text.chars().count());
            assert!(text.lines().count() < 50);
            assert!(text.contains("more"));
        }
    }
}
