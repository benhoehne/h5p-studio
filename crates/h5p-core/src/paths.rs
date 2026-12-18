//! Checks for relative paths that come from content, library metadata or requests.

use std::path::{Component, Path};

/// Whether `rel` is a plain relative path: one or more `/`-separated names, none of them empty,
/// `.` or `..`, and no backslash, colon or NUL anywhere.
///
/// Such a path stays inside any directory it is joined to, on every platform. `Path::join`
/// replaces the base when the joined path is absolute, and on Windows that also covers drive
/// paths (`C:/…`, `C:x`), UNC and verbatim paths (`\\server\…`, `\\?\C:\…`) and rooted paths
/// (`\…`), which a check for `..` alone lets through. Callers strip a leading `/` and a `#tmp`
/// suffix first where those are allowed.
pub fn is_plain_relative_path(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains(['\\', ':', '\0'])
        && rel
            .split('/')
            .all(|name| !name.is_empty() && name != "." && name != "..")
        && Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::is_plain_relative_path;

    #[test]
    fn accepts_plain_relative_paths() {
        for p in [
            "images/photo.png",
            "photo.png",
            "videos/a b (1).mp4",
            "dist/h5p-components.css",
            "files/ünïcode-ñame.pdf",
            ".hidden/file",
        ] {
            assert!(is_plain_relative_path(p), "{p}");
        }
    }

    #[test]
    fn rejects_paths_that_can_leave_the_base_directory() {
        for p in [
            "",
            "../secret.txt",
            "images/../../secret.txt",
            "images/./photo.png",
            "..",
            ".",
            "/etc/passwd",
            "images//photo.png",
            "images/",
            "C:/Windows/win.ini",
            "C:\\Windows\\win.ini",
            "C:win.ini",
            "d:\\eubuild\\secret.txt",
            "\\Windows\\win.ini",
            "/\\eubuild\\secret.txt",
            "\\\\localhost\\C$\\Windows\\win.ini",
            "\\\\?\\C:\\Windows\\win.ini",
            "//localhost/C$/Windows/win.ini",
            "images\\..\\..\\secret.txt",
            "photo.png\0.txt",
        ] {
            assert!(!is_plain_relative_path(p), "{p:?}");
        }
    }
}
