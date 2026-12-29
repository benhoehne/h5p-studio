//! What an LMS gets from `h5p-adaptor.js`: runs `scorm_adaptor.test.cjs` with the wrapper in Node.
//! Without Node there is nothing to run it with, as on some build machines.
use std::path::Path;
use std::process::Command;

#[test]
fn results_reach_a_scorm12_lms() {
    let node = Command::new("node").arg("--version").output();
    if !node.is_ok_and(|out| out.status.success()) {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Command::new("node")
        .arg(root.join("tests/scorm_adaptor.test.cjs"))
        .arg(root.join("assets/scorm12/SCORM_API_wrapper.js"))
        .arg(root.join("assets/scorm12/h5p-adaptor.js"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
