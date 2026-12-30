//! What the app gets from the editor: runs `editor_bridge.test.cjs` with the bridge in Node.
//! Without Node there is nothing to run it with, as on some build machines.
use std::path::Path;
use std::process::Command;

#[test]
fn text_in_a_focused_field_is_part_of_the_content() {
    let node = Command::new("node").arg("--version").output();
    if !node.is_ok_and(|out| out.status.success()) {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new("node")
        .arg(root.join("tests/editor_bridge.test.cjs"))
        .arg(root.join("src/server/editor_bridge.js"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
