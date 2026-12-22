//! Support for the end-to-end tests, which run the built `gitregister` as a user does.

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// The `gitregister` that `cargo build --workspace` made, in the same profile as the running test.
///
/// This package doesn't depend on the binary's, so `cargo test -p e2e` alone doesn't build it.
pub fn binary() -> PathBuf {
    // The test is target/PROFILE/deps/NAME, and the binary is target/PROFILE/gitregister.
    let test = std::env::current_exe().expect("the running test has a path");
    let profile = test
        .parent()
        .and_then(|deps| deps.parent())
        .expect("a test is in target/PROFILE/deps");
    let path = profile.join(format!("gitregister{}", std::env::consts::EXE_SUFFIX));
    assert!(
        path.is_file(),
        "{} is missing: run `cargo build --workspace` first, or use scripts/qa/test.sh full",
        path.display()
    );
    path
}
