//! On Linux a double click on an .h5p file finds the app only if the package defines the file type
//! and the menu entry names it.
use serde_json::Value;
use std::fs;
use std::path::Path;

const TYPE: &str = "application/x-h5p";

#[test]
fn linux_packages_define_the_file_type_of_the_menu_entry() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let config: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("tauri.conf.json")).unwrap()).unwrap();
    let bundle = &config["bundle"];
    assert_eq!(bundle["fileAssociations"][0]["mimeType"], TYPE);

    // Named after the app: two packages must not own the same file.
    let target = format!(
        "/usr/share/mime/packages/{}.xml",
        config["identifier"].as_str().unwrap()
    );
    for package in ["deb", "appimage"] {
        let source = bundle["linux"][package]["files"][&target]
            .as_str()
            .unwrap_or_else(|| panic!("{package}: {target} is missing"));
        let xml = fs::read_to_string(dir.join(source)).unwrap();
        assert!(xml.contains(&format!("<mime-type type=\"{TYPE}\">")));
        assert!(xml.contains("<glob pattern=\"*.h5p\"/>"));
    }
}
