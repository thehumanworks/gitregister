//! The smallest end-to-end test: the built binary runs and says what it is.

use std::process::Command;

// REQ-INST-005: a person who reports a problem could not say which version they have.
#[test]
fn version_prints_the_name_and_number() {
    let output = Command::new(e2e::binary())
        .envs([e2e::ceiling()])
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"gitregister 0.1.0\n");
    assert!(output.stderr.is_empty());
}
