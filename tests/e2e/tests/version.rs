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
    let release = env!("CARGO_PKG_VERSION");
    let revision = option_env!("GITREGISTER_REV").filter(|id| !id.is_empty());
    let extra = revision.map_or_else(String::new, |id| format!(" ({id})"));
    assert_eq!(
        output.stdout,
        format!("gitregister {release}{extra}\n").as_bytes()
    );
    assert!(output.stderr.is_empty());
}
