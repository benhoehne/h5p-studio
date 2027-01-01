//! Checks content against the libraries it uses: are they installed, and do the values fit their
//! `semantics.json`?
//!
//! Two parts of H5P define what is right. The validator of the PHP core (`H5PContentValidator`)
//! removes or rewrites what it doesn't accept when content is saved on a site: unknown fields,
//! wrong types, unknown options, other libraries, HTML tags. It says nothing about values that are
//! missing. That, and the lower limit of lists, is decided by the widgets of the editor. A problem
//! reported here is something that one of the two would reject, remove or change.
//!
//! Nothing is changed, and nothing is decided about the content: the caller does that.

use crate::defaults::{default_copyright_semantics, default_metadata_semantics};
use crate::error::Result;
use crate::libraries::{InstalledLibrary, LibraryStore};
use crate::package::php_regex_to_rust;
use crate::paths::is_plain_relative_path;
use crate::session::{DocumentSession, WorkspaceManager};
use crate::types::{LibraryDependency, LibraryId};
use parking_lot::RwLock;
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ContentProblemKind as Kind;

/// What is wrong at one place of the content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ContentProblemKind {
    /// A library name in the content is not of the form `H5P.Name 1.2`.
    InvalidLibraryName,
    /// The content uses a library that is not installed in any usable version.
    LibraryMissing,
    /// The content asks for one minor version of a library and would get another one.
    LibraryVersionReplaced,
    /// A library needs another library that is not installed in any usable version.
    DependencyMissing,
    /// A library asks for one minor version of another library and would get another one.
    DependencyVersionReplaced,
    /// The `semantics.json` of a library can't be read, so its fields were not checked.
    SemanticsUnreadable,
    /// The library may not be used in this field (or not in this version).
    LibraryNotAllowed,
    /// The library has no such field.
    UnknownField,
    /// The field has a type that H5P doesn't know.
    UnknownFieldType,
    /// The value doesn't fit the type of the field.
    WrongType,
    /// A required field has no value and no default.
    RequiredMissing,
    /// The value is not one of the options of the field.
    InvalidChoice,
    TooFewItems,
    TooManyItems,
    NumberOutOfRange,
    NumberOffStep,
    TooManyDecimals,
    TextTooLong,
    /// The text doesn't match the pattern of the field.
    TextPatternMismatch,
    /// The text contains HTML tags that the field doesn't allow.
    TagNotAllowed,
    /// The file is not in the content folder.
    MediaFileMissing,
    /// The path is neither a plain path inside the content folder nor a web address.
    UnsafeMediaPath,
}

/// One problem found in the content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentProblem {
    pub kind: ContentProblemKind,
    /// Place in `content.json`, such as `assets.interactions[3].action.params.text`. Empty for the
    /// content as a whole.
    pub path: String,
    /// The library whose field it is, such as `H5P.Text 1.1`.
    pub library: String,
    /// Short English description. Never quotes texts of the content.
    pub message: String,
}

/// Checks the parameters of `main_library` (the value of `content.json`) against the libraries in
/// `view`. Media files are looked up in `content_dir`.
pub fn check_content(
    main_library: &LibraryId,
    params: &Value,
    content_dir: &Path,
    view: &HashMap<LibraryId, InstalledLibrary>,
) -> Vec<ContentProblem> {
    let mut checker = Checker {
        view,
        content_dir,
        semantics: HashMap::new(),
        patterns: HashMap::new(),
        seen_dependencies: HashSet::new(),
        metadata: Rc::new(metadata_semantics()),
        copyright: Rc::new(default_copyright_semantics(None, "en")),
        problems: Vec::new(),
    };
    checker.library_use(main_library, params, "", "", false);
    checker.problems
}

impl WorkspaceManager {
    /// Checks the content of an open document, see [`check_content`]. A document without a content
    /// type has no problems.
    pub fn check_session_content(&self, session_id: &str) -> Result<Vec<ContentProblem>> {
        let session = self.get_session(session_id)?;
        Ok(check_session(&session))
    }

    /// Writes the problems of an open document to the log. Runs in its own thread, because large
    /// contents take a while and opening a file must neither wait for this nor fail because of it.
    pub(crate) fn log_content_problems(&self, session_id: &str) {
        let Ok(session) = self.get_session(session_id) else {
            return;
        };
        let session_id = session_id.to_string();
        let started = std::thread::Builder::new()
            .name("content-check".into())
            .spawn(move || {
                let problems = check_session(&session);
                // Closing a document deletes its files, which would all be reported as missing.
                if !session.read().content_dir().is_dir() {
                    return;
                }
                for p in problems.iter().take(MAX_LOGGED) {
                    tracing::warn!(
                        session = %session_id, kind = ?p.kind, path = %p.path, library = %p.library,
                        "Content problem: {}", p.message
                    );
                }
                if problems.len() > MAX_LOGGED {
                    tracing::warn!(
                        session = %session_id, total = problems.len(),
                        "More content problems than are listed in the log"
                    );
                }
            });
        if let Err(err) = started {
            tracing::warn!(%err, "Could not start the content check");
        }
    }
}

/// Problems listed in the log when a file is opened.
const MAX_LOGGED: usize = 50;

fn check_session(session: &RwLock<DocumentSession>) -> Vec<ContentProblem> {
    // Copied, so that the document isn't locked during the check.
    let (main, name, params, content_dir, view) = {
        let s = session.read();
        (
            s.h5p_json.main_library_id(),
            s.h5p_json.main_library.clone(),
            s.content_json.clone(),
            s.content_dir(),
            Arc::clone(&s.library_view),
        )
    };
    if let Some(main) = main {
        return check_content(&main, &params, &content_dir, &view);
    }
    if name.is_empty() {
        return Vec::new();
    }
    vec![ContentProblem {
        kind: Kind::InvalidLibraryName,
        path: String::new(),
        library: name,
        message: "h5p.json doesn't list the version of the main library".into(),
    }]
}

/// Metadata fields of H5P, and those that only the editor writes.
fn metadata_semantics() -> Value {
    let mut fields = default_metadata_semantics(None, "en");
    if let Some(list) = fields.as_array_mut() {
        for field in list.iter_mut().filter(|f| f["name"] == "licenseVersion") {
            // The versions depend on the licence; H5P accepts any here.
            field["options"] = Value::Array(Vec::new());
        }
        for name in ["extraTitle", "defaultLanguage"] {
            if !list.iter().any(|f| f["name"] == name) {
                list.push(serde_json::json!({ "name": name, "type": "text", "optional": true }));
            }
        }
    }
    fields
}

/// What the surroundings of a field mean for it.
#[derive(Clone, Copy)]
struct Scope<'s> {
    /// Name of the library whose semantics apply.
    library: &'s str,
    /// The field is in an optional group, which makes it optional too.
    optional: bool,
    /// The editor doesn't insist on values here at all: the part may be hidden, is deprecated, or
    /// belongs to an optional library field.
    relaxed: bool,
}

impl<'s> Scope<'s> {
    /// Scope of the fields of the group `field`.
    fn group(self, field: &Value) -> Self {
        Scope {
            optional: self.optional || flag(field, "optional"),
            relaxed: self.relaxed || may_be_hidden(field),
            ..self
        }
    }

    /// Scope of the items of the list `field`.
    fn item(self, field: &Value) -> Self {
        Scope {
            optional: false,
            ..self.group(field)
        }
    }

    fn needs_value(self, field: &Value) -> bool {
        let scope = self.group(field);
        !scope.optional && !scope.relaxed && field.get("default").is_none_or(Value::is_null)
    }
}

/// What the check needs of a library: its fields, or why there are none.
#[derive(Clone)]
enum Semantics {
    Fields(Rc<Value>),
    /// The library has no `semantics.json`.
    None,
    Unreadable,
}

struct Checker<'a> {
    view: &'a HashMap<LibraryId, InstalledLibrary>,
    content_dir: &'a Path,
    semantics: HashMap<&'a LibraryId, Semantics>,
    /// Patterns of text fields; `None` for those that can't be evaluated here.
    patterns: HashMap<String, Option<Regex>>,
    seen_dependencies: HashSet<LibraryId>,
    metadata: Rc<Value>,
    copyright: Rc<Value>,
    problems: Vec<ContentProblem>,
}

impl<'a> Checker<'a> {
    fn report(&mut self, kind: Kind, path: &str, library: &str, message: impl Into<String>) {
        self.problems.push(ContentProblem {
            kind,
            path: path.to_string(),
            library: library.to_string(),
            message: message.into(),
        });
    }

    // ---- libraries

    /// Checks a library with its parameters. `path` is the place where it is named, `params_path`
    /// that of its parameters.
    fn library_use(
        &mut self,
        asked: &LibraryId,
        params: &Value,
        path: &str,
        params_path: &str,
        relaxed: bool,
    ) {
        let asked_name = asked.ubername();
        let Some(found) = LibraryStore::resolve_noting_version(self.view, asked) else {
            self.report(
                Kind::LibraryMissing,
                path,
                &asked_name,
                format!("{asked_name} is not installed"),
            );
            self.search_libraries(params, params_path);
            return;
        };
        let library = found.library;
        let name = library.id.ubername();
        if found.other_minor {
            self.report(
                Kind::LibraryVersionReplaced,
                path,
                &asked_name,
                format!("{asked_name} is not installed, {name} would be used"),
            );
        }
        self.dependencies(library, path);

        let fields = match self.semantics_of(library) {
            Semantics::Fields(fields) => fields,
            Semantics::None => return self.search_libraries(params, params_path),
            Semantics::Unreadable => {
                self.report(
                    Kind::SemanticsUnreadable,
                    path,
                    &name,
                    format!("The semantics.json of {name} can't be read"),
                );
                return self.search_libraries(params, params_path);
            }
        };
        let scope = Scope {
            library: &name,
            optional: false,
            relaxed,
        };
        let fields = fields.as_array().map_or(&[][..], Vec::as_slice);
        match as_object(params) {
            Some(values) => self.fields(fields, &values, &[], scope, params_path),
            None => self.report(
                Kind::WrongType,
                params_path,
                &name,
                "The parameters of a library must be an object",
            ),
        }
    }

    fn semantics_of(&mut self, library: &'a InstalledLibrary) -> Semantics {
        self.semantics
            .entry(&library.id)
            .or_insert_with(|| {
                if !library.has_file("semantics.json") {
                    return Semantics::None;
                }
                match library.read_semantics() {
                    Ok(fields) if fields.is_array() => Semantics::Fields(Rc::new(fields)),
                    _ => Semantics::Unreadable,
                }
            })
            .clone()
    }

    /// Reports what is missing among the libraries that `library` needs to run, each one once for
    /// the whole content.
    fn dependencies(&mut self, library: &'a InstalledLibrary, path: &str) {
        let mut open = vec![library];
        while let Some(library) = open.pop() {
            let meta = &library.meta;
            for asked in meta
                .preloaded_dependencies
                .iter()
                .chain(&meta.dynamic_dependencies)
                .map(LibraryDependency::id)
            {
                if !self.seen_dependencies.insert(asked.clone()) {
                    continue;
                }
                let (from, name) = (library.id.ubername(), asked.ubername());
                match LibraryStore::resolve_noting_version(self.view, &asked) {
                    None => self.report(
                        Kind::DependencyMissing,
                        path,
                        &from,
                        format!("{from} needs {name}, which is not installed"),
                    ),
                    Some(found) => {
                        if found.other_minor {
                            let used = found.library.id.ubername();
                            self.report(
                                Kind::DependencyVersionReplaced,
                                path,
                                &from,
                                format!(
                                    "{from} needs {name}, which is not installed, {used} would be used"
                                ),
                            );
                        }
                        open.push(found.library);
                    }
                }
            }
        }
    }

    /// Checks the libraries named in a part of the content that has no known fields.
    fn search_libraries(&mut self, value: &Value, path: &str) {
        match value {
            Value::Object(map) => {
                if let (Some(Value::String(name)), Some(params)) =
                    (map.get("library"), map.get("params"))
                {
                    if let Some(id) = LibraryId::parse(name) {
                        return self.library_use(&id, params, path, &join(path, "params"), true);
                    }
                }
                for (key, v) in map {
                    self.search_libraries(v, &join(path, key));
                }
            }
            Value::Array(items) => {
                for (i, v) in items.iter().enumerate() {
                    self.search_libraries(v, &format!("{path}[{i}]"));
                }
            }
            _ => {}
        }
    }

    // ---- fields

    /// Checks an object against a list of fields. `extra` are keys that may stand beside them.
    fn fields(
        &mut self,
        fields: &[Value],
        values: &Map<String, Value>,
        extra: &[&str],
        scope: Scope,
        path: &str,
    ) {
        for (key, value) in values {
            let place = join(path, key);
            if let Some(field) = fields.iter().find(|f| name_of(f) == key) {
                self.value(field, value, scope, &place);
            } else if !extra.contains(&key.as_str()) && !is_leftover(scope.library, key, value) {
                self.unknown(value, scope, &place);
            }
        }
        for field in fields {
            let name = name_of(field);
            if !values.contains_key(name) {
                self.absent(field, scope, &join(path, name));
            }
        }
    }

    fn unknown(&mut self, value: &Value, scope: Scope, path: &str) {
        self.report(
            Kind::UnknownField,
            path,
            scope.library,
            format!("{} has no such field", scope.library),
        );
        self.search_libraries(value, path);
    }

    fn value(&mut self, field: &Value, value: &Value, scope: Scope, path: &str) {
        if value.is_null() {
            return self.absent(field, scope, path);
        }
        match field["type"].as_str().unwrap_or_default() {
            "text" => self.text(field, value, scope, path),
            "number" => self.number(field, value, scope, path),
            "boolean" => {
                if !value.is_boolean() {
                    self.wrong_type(scope, path, "true or false");
                }
            }
            "select" => self.select(field, value, scope, path),
            "library" => self.library(field, value, scope, path),
            "image" | "file" => self.media_file(field, value, scope, path),
            "audio" | "video" => match value {
                Value::Array(sources) => {
                    for (i, source) in sources.iter().enumerate() {
                        self.media_file(field, source, scope, &format!("{path}[{i}]"));
                    }
                }
                Value::Object(map) if map.is_empty() => {}
                _ => self.wrong_type(scope, path, "a list of files"),
            },
            "group" => self.group(field, value, scope, path),
            "list" => self.list(field, value, scope, path),
            _ => {
                self.report(
                    Kind::UnknownFieldType,
                    path,
                    scope.library,
                    "The library gives this field a type that H5P doesn't know",
                );
                self.search_libraries(value, path);
            }
        }
    }

    /// Checks whether a field may be without a value. The editor accepts media fields without a
    /// file and takes a boolean without a value for false.
    fn absent(&mut self, field: &Value, scope: Scope, path: &str) {
        if !scope.needs_value(field) {
            return;
        }
        match field["type"].as_str().unwrap_or_default() {
            "text" | "number" | "select" | "library" => self.required(scope, path),
            "list" if number_of(&field["min"]).is_some_and(|min| min > 0.0) => {
                self.required(scope, path)
            }
            "group" => {
                let scope = scope.group(field);
                if let Some(only) = single_field(field) {
                    return self.absent(only, scope, path);
                }
                for child in fields_of(field) {
                    self.absent(child, scope, &join(path, name_of(child)));
                }
            }
            _ => {}
        }
    }

    fn required(&mut self, scope: Scope, path: &str) {
        self.report(
            Kind::RequiredMissing,
            path,
            scope.library,
            "The field is required but has no value",
        );
    }

    fn wrong_type(&mut self, scope: Scope, path: &str, expected: &str) {
        self.report(
            Kind::WrongType,
            path,
            scope.library,
            format!("The value must be {expected}"),
        );
    }

    fn group(&mut self, field: &Value, value: &Value, scope: Scope, path: &str) {
        let scope = scope.group(field);
        // H5P stores a group with one field as the value of that field.
        if let Some(only) = single_field(field) {
            return self.value(only, value, scope, path);
        }
        let extra: &[&str] = if field["isSubContent"] == true {
            &["subContentId"]
        } else if field["widget"] == "dimensions" {
            // In the default value, it names the image whose size the widget follows.
            &["field"]
        } else {
            &[]
        };
        match as_object(value) {
            Some(values) => self.fields(fields_of(field), &values, extra, scope, path),
            None => self.wrong_type(scope, path, "an object with the fields of the group"),
        }
    }

    fn list(&mut self, field: &Value, value: &Value, scope: Scope, path: &str) {
        let items = match value {
            Value::Array(items) => items.as_slice(),
            Value::Object(map) if map.is_empty() => &[],
            _ => return self.wrong_type(scope, path, "a list"),
        };
        let count = items.len() as f64;
        let inner = scope.item(field);
        let may_be_empty = scope.optional || flag(field, "optional");
        if let Some(min) = number_of(&field["min"]) {
            if count < min && !inner.relaxed && !(items.is_empty() && may_be_empty) {
                self.report(
                    Kind::TooFewItems,
                    path,
                    scope.library,
                    format!("The list needs at least {min} items and has {count}"),
                );
            }
        }
        if let Some(max) = number_of(&field["max"]) {
            if max > 0.0 && count > max {
                self.report(
                    Kind::TooManyItems,
                    path,
                    scope.library,
                    format!("The list may have {max} items and has {count}"),
                );
            }
        }
        for (i, item) in items.iter().enumerate() {
            self.value(&field["field"], item, inner, &format!("{path}[{i}]"));
        }
    }

    // ---- single values

    fn text(&mut self, field: &Value, value: &Value, scope: Scope, path: &str) {
        let Some(raw) = value.as_str() else {
            return self.wrong_type(scope, path, "a text");
        };
        let html = field["tags"].is_array() || field["widget"] == "html";
        let blank = if html {
            is_blank_html(raw)
        } else {
            raw.trim().is_empty()
        };
        if blank {
            self.absent(field, scope, path);
        }
        if html {
            let allowed = allowed_tags(field);
            let refused: BTreeSet<String> = tags_in(raw)
                .into_iter()
                .filter(|tag| !allowed.contains(tag.as_str()))
                // A name that isn't HTML may be a word of the text.
                .map(|tag| match HTML_TAGS.contains(&tag.as_str()) {
                    true => tag,
                    false => "(unknown tag)".to_string(),
                })
                .collect();
            if !refused.is_empty() {
                let names = refused.into_iter().collect::<Vec<_>>().join(", ");
                self.report(
                    Kind::TagNotAllowed,
                    path,
                    scope.library,
                    format!("The field doesn't allow these HTML tags: {names}"),
                );
            }
        }
        if raw.is_empty() {
            return;
        }
        // Plain text is stored with entities for the special characters. The limits are meant for
        // the text as it was typed.
        let text = if html {
            raw.to_string()
        } else {
            decode_special_chars(raw)
        };
        if let Some(max) = number_of(&field["maxLength"]) {
            let length = text.chars().count();
            if length as f64 > max {
                self.report(
                    Kind::TextTooLong,
                    path,
                    scope.library,
                    format!("The text may have {max} characters and has {length}"),
                );
            }
        }
        if let Some(pattern) = field["regexp"]["pattern"].as_str() {
            let modifiers = field["regexp"]["modifiers"].as_str().unwrap_or_default();
            let full = format!("/{pattern}/{modifiers}");
            let re = self
                .patterns
                .entry(full)
                .or_insert_with_key(|full| php_regex_to_rust(full));
            if re.as_ref().is_some_and(|re| !re.is_match(&text)) {
                self.report(
                    Kind::TextPatternMismatch,
                    path,
                    scope.library,
                    "The text doesn't have the form that the field asks for",
                );
            }
        }
    }

    fn number(&mut self, field: &Value, value: &Value, scope: Scope, path: &str) {
        if value == "" {
            return self.absent(field, scope, path);
        }
        let Some(n) = number_of(value) else {
            return self.wrong_type(scope, path, "a number");
        };
        let min = number_of(&field["min"]);
        let max = number_of(&field["max"]);
        if min.is_some_and(|min| n < min) || max.is_some_and(|max| n > max) {
            let limits = match (min, max) {
                (Some(min), Some(max)) => format!("between {min} and {max}"),
                (Some(min), None) => format!("at least {min}"),
                (None, max) => format!("at most {}", max.unwrap_or_default()),
            };
            self.report(
                Kind::NumberOutOfRange,
                path,
                scope.library,
                format!("The number must be {limits}"),
            );
            return;
        }
        // The PHP core counts steps from the minimum, the editor from zero.
        if let Some(step) = number_of(&field["step"]).filter(|step| *step > 0.0) {
            if !is_whole(n / step) && !is_whole((n - min.unwrap_or_default()) / step) {
                self.report(
                    Kind::NumberOffStep,
                    path,
                    scope.library,
                    format!("The number must be a multiple of {step}"),
                );
            }
        }
        if let Some(decimals) = number_of(&field["decimals"]) {
            if !is_whole(n * 10f64.powf(decimals)) {
                self.report(
                    Kind::TooManyDecimals,
                    path,
                    scope.library,
                    format!("The number may have {decimals} decimals"),
                );
            }
        }
    }

    fn select(&mut self, field: &Value, value: &Value, scope: Scope, path: &str) {
        let mut options = Vec::new();
        collect_options(&field["options"], &mut options);
        // Without options in the semantics, a widget of the editor provides them.
        let open = options.is_empty();
        if flag(field, "multiple") {
            let Some(chosen) = value.as_array() else {
                return self.wrong_type(scope, path, "a list of options");
            };
            for (i, one) in chosen.iter().enumerate() {
                if !open && !options.contains(&option_key(one)) {
                    self.invalid_choice(scope, &format!("{path}[{i}]"));
                }
            }
            return;
        }
        if open {
            return;
        }
        if value.is_array() || value.is_object() {
            return self.wrong_type(scope, path, "one of the options");
        }
        let nothing_chosen = value == "" && (scope.group(field).optional || scope.relaxed);
        // The editor stores the default without looking at the options.
        let is_default = field.get("default") == Some(value);
        if !nothing_chosen && !is_default && !options.contains(&option_key(value)) {
            self.invalid_choice(scope, path);
        }
    }

    fn invalid_choice(&mut self, scope: Scope, path: &str) {
        self.report(
            Kind::InvalidChoice,
            path,
            scope.library,
            "The value is not one of the options of the field",
        );
    }

    fn library(&mut self, field: &Value, value: &Value, scope: Scope, path: &str) {
        let Some(map) = as_object(value) else {
            return self.wrong_type(scope, path, "an object with a library and its parameters");
        };
        // The editor stores `{"params": {}}` while no library is chosen.
        let name = match map.get("library") {
            None | Some(Value::Null) => "",
            Some(Value::String(name)) => name.as_str(),
            Some(_) => return self.wrong_type(scope, &join(path, "library"), "a library name"),
        };
        if name.is_empty() {
            return self.absent(field, scope, path);
        }
        let Some(id) = LibraryId::parse(name) else {
            return self.report(
                Kind::InvalidLibraryName,
                path,
                scope.library,
                "The library name must have the form `H5P.Name 1.2`",
            );
        };
        let allowed: Vec<&str> = field["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|o| o.as_str().or_else(|| o["name"].as_str()))
            .collect();
        if !allowed.is_empty() && !allowed.contains(&name) {
            let other_version = allowed.iter().find(|option| {
                LibraryId::parse(option).is_some_and(|o| o.machine_name == id.machine_name)
            });
            let message = match other_version {
                Some(option) => format!("The field takes {option}, not {}", id.ubername()),
                None => format!("The field doesn't take {}", id.ubername()),
            };
            self.report(Kind::LibraryNotAllowed, path, scope.library, message);
        }

        let inner = scope.group(field);
        let empty = Value::Null;
        self.library_use(
            &id,
            map.get("params").unwrap_or(&empty),
            path,
            &join(path, "params"),
            inner.optional || inner.relaxed,
        );
        let library = id.ubername();
        let own = Scope {
            library: &library,
            optional: true,
            relaxed: true,
        };
        if let Some(metadata) = map.get("metadata") {
            let place = join(path, "metadata");
            match as_object(metadata) {
                Some(values) => {
                    let semantics = Rc::clone(&self.metadata);
                    self.fields(list_of(&semantics), &values, &[], own, &place);
                }
                None => self.wrong_type(own, &place, "an object"),
            }
        }
        for (key, value) in map.iter() {
            let known = ["library", "params", "metadata", "subContentId"].contains(&key.as_str());
            if !known && !is_extra_attribute(field, key) {
                self.unknown(value, scope, &join(path, key));
            }
        }
    }

    /// Checks a file object of an image, file, audio or video field.
    fn media_file(&mut self, field: &Value, value: &Value, scope: Scope, path: &str) {
        if value.is_null() {
            return;
        }
        let Some(file) = as_object(value) else {
            return self.wrong_type(scope, path, "an object with the path of a file");
        };
        self.media_path(&file, scope, path);
        for (key, value) in file.iter() {
            let place = join(path, key);
            match key.as_str() {
                "copyright" => {
                    let scope = Scope {
                        optional: true,
                        relaxed: true,
                        ..scope
                    };
                    let semantics = Rc::clone(&self.copyright);
                    self.value(&semantics, value, scope, &place);
                }
                "originalImage" => {
                    if let Some(original) = value.as_object() {
                        self.media_path(original, scope, &place);
                    }
                }
                _ if MEDIA_ATTRIBUTES.contains(&key.as_str()) => {}
                _ if is_extra_attribute(field, key) => {}
                _ => self.unknown(value, scope, &place),
            }
        }
    }

    fn media_path(&mut self, file: &Map<String, Value>, scope: Scope, path: &str) {
        let place = join(path, "path");
        let file_path = match file.get("path") {
            None | Some(Value::Null) => return,
            Some(Value::String(p)) => p.strip_suffix("#tmp").unwrap_or(p),
            Some(_) => return self.wrong_type(scope, &place, "a path"),
        };
        if file_path.is_empty() || is_web_address(file_path) {
            return;
        }
        if !is_plain_relative_path(file_path) {
            self.report(
                Kind::UnsafeMediaPath,
                &place,
                scope.library,
                "The path is neither a plain path in the content folder nor a web address",
            );
        } else if !self.content_dir.join(file_path).is_file() {
            self.report(
                Kind::MediaFileMissing,
                &place,
                scope.library,
                "The file is not in the content folder",
            );
        }
    }
}

/// Whether the official tools leave this field behind although the library doesn't have it. The
/// players ignore these, and the next save on a site with the PHP core removes them.
fn is_leftover(library: &str, key: &str, value: &Value) -> bool {
    if !library.starts_with("H5P.DragQuestion ") {
        return false;
    }
    match key {
        // The editor marks drop zones with a made-up library for copy and paste.
        "type" => value["library"]
            .as_str()
            .is_some_and(|name| name.starts_with("H5P.DragQuestionDropzone ")),
        // Removed after version 1.13; the content upgrade keeps the value.
        "showSolutionsRequiresInput" => true,
        _ => false,
    }
}

/// Attributes that H5P knows for files: those its validator keeps, and `aspectRatio` and
/// `metadata` (the name of a video quality), which the editor writes.
const MEDIA_ATTRIBUTES: [&str; 9] = [
    "path",
    "mime",
    "width",
    "height",
    "codecs",
    "quality",
    "bitrate",
    "aspectRatio",
    "metadata",
];

/// Names that may be repeated in a message about refused tags.
#[rustfmt::skip]
const HTML_TAGS: &[&str] = &[
    "a", "abbr", "acronym", "address", "applet", "area", "article", "aside", "audio", "b", "base", "bdi", "bdo",
    "big", "blockquote", "body", "br", "button", "canvas", "caption", "center", "cite", "code", "col", "colgroup",
    "data", "datalist", "dd", "del", "details", "dfn", "dialog", "div", "dl", "dt", "em", "embed", "fieldset",
    "figcaption", "figure", "font", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "head", "header", "hr",
    "html", "i", "iframe", "img", "input", "ins", "kbd", "label", "legend", "li", "link", "main", "map", "mark",
    "math", "menu", "meta", "meter", "nav", "noscript", "object", "ol", "optgroup", "option", "output", "p", "param",
    "picture", "pre", "progress", "q", "ruby", "s", "samp", "script", "section", "select", "small", "source", "span",
    "strike", "strong", "style", "sub", "summary", "sup", "svg", "table", "tbody", "td", "template", "textarea",
    "tfoot", "th", "thead", "time", "title", "tr", "track", "tt", "u", "ul", "var", "video", "wbr",
];

/// The tags a text field allows, with those that the PHP core and the editor add to the list in
/// the semantics.
fn allowed_tags(field: &Value) -> HashSet<&str> {
    let mut tags: HashSet<&str> = match field["tags"].as_array() {
        Some(tags) => tags.iter().filter_map(Value::as_str).collect(),
        // What the editor offers when the semantics name no tags.
        None => HashSet::from([
            "strong", "em", "del", "h2", "h3", "a", "ul", "ol", "table", "hr",
        ]),
    };
    tags.extend(["div", "span", "p", "br"]);
    for (any_of, added) in [
        (
            &["table"][..],
            &[
                "tr",
                "td",
                "th",
                "colgroup",
                "col",
                "thead",
                "tbody",
                "tfoot",
                "figure",
                "figcaption",
            ][..],
        ),
        (&["b"], &["strong"]),
        (&["i"], &["em"]),
        (&["ul", "ol"], &["li"]),
        (&["del", "strike"], &["s"]),
    ] {
        if any_of.iter().any(|tag| tags.contains(tag)) {
            tags.extend(added);
        }
    }
    tags
}

/// Names of the opening and closing tags in `html`, in lower case. Like the PHP core, this takes
/// `<` for the start of a tag only before a letter, `/` or `!`, and passes over comments.
fn tags_in(html: &str) -> HashSet<String> {
    let mut found = HashSet::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            if let Some(end) = comment.find("-->") {
                rest = &comment[end + 3..];
                continue;
            }
        }
        if !rest.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') {
            continue;
        }
        let end = rest.find('>').unwrap_or(rest.len());
        let inner = rest[..end].trim_start_matches('/').trim_start();
        let length = inner
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .unwrap_or(inner.len());
        if length > 0 {
            found.insert(inner[..length].to_ascii_lowercase());
        }
        rest = &rest[end..];
    }
    found
}

/// Whether `html` shows nothing: no text and no image.
fn is_blank_html(html: &str) -> bool {
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag && !c.is_ascii_whitespace() => return false,
            _ => {}
        }
    }
    !tags_in(html).contains("img")
}

/// Turns the entities that H5P stores for special characters of plain text back into them.
fn decode_special_chars(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = text.to_string();
    // `&amp;` last, so that nothing is decoded twice.
    for (entity, c) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#039;", "'"),
        ("&#39;", "'"),
        ("&amp;", "&"),
    ] {
        out = out.replace(entity, c);
    }
    out
}

fn is_web_address(path: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        path.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

/// The value as an object. PHP writes an empty object as `[]`, which counts as one, and so does a
/// missing value.
fn as_object(value: &Value) -> Option<std::borrow::Cow<'_, Map<String, Value>>> {
    use std::borrow::Cow;
    match value {
        Value::Object(map) => Some(Cow::Borrowed(map)),
        Value::Array(items) if items.is_empty() => Some(Cow::Owned(Map::new())),
        Value::Null => Some(Cow::Owned(Map::new())),
        _ => None,
    }
}

fn list_of(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn fields_of(group: &Value) -> &[Value] {
    list_of(&group["fields"])
}

/// The field of a group that H5P stores without the group around it.
fn single_field(group: &Value) -> Option<&Value> {
    match fields_of(group) {
        [only] if group["isSubContent"] != true => Some(only),
        _ => None,
    }
}

fn name_of(field: &Value) -> &str {
    field["name"].as_str().unwrap_or_default()
}

fn flag(field: &Value, key: &str) -> bool {
    field[key] == true
}

/// Whether the editor may not show the field: it has no widget, it depends on another field
/// (`showWhen` and widgets like it), or it is there for old content only.
fn may_be_hidden(field: &Value) -> bool {
    let widget = field["widget"].as_str().unwrap_or_default();
    widget == "none"
        || widget.to_ascii_lowercase().ends_with("showwhen")
        || !field["showWhen"].is_null()
        || flag(field, "deprecated")
}

fn is_extra_attribute(field: &Value, key: &str) -> bool {
    list_of(&field["extraAttributes"]).iter().any(|a| a == key)
}

/// A number, or a text that is one: H5P accepts both in content, and semantics have both.
fn number_of(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok().filter(|n: &f64| n.is_finite()),
        _ => None,
    }
}

/// Whether `n` is a whole number, apart from the rounding of binary fractions.
fn is_whole(n: f64) -> bool {
    (n - n.round()).abs() <= 1e-9 * n.abs().max(1.0)
}

/// The values of a select field, those of option groups included.
fn collect_options(options: &Value, out: &mut Vec<String>) {
    for option in list_of(options) {
        if option["type"] == "optgroup" {
            collect_options(&option["options"], out);
        } else if let Some(value) = option.get("value") {
            out.push(option_key(value));
        }
    }
}

/// Options are compared as texts, as PHP does: `2` and `"2"` are the same.
fn option_key(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
