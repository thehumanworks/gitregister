//! Support for the end-to-end tests, which run the built `gitregister` as a user does.
//!
//! A test takes a [`Sandbox`], makes a [`Repo`] in it, runs commands and looks at the result with plain Git:
//!
//! ```no_run
//! use e2e::{Sandbox, Transcript};
//! let sandbox = Sandbox::new();
//! let repo = sandbox.repo("code");
//! let before = repo.picture();
//! let file = Transcript::new("my-agent", "run_1").cwd(&repo.dir).prompt("Hello").save(&sandbox.path("t.jsonl"));
//! repo.register(&["import", &file]).ok();
//! repo.store().assert_sound();
//! before.assert_same(&repo.picture());
//! ```
//!
//! Nothing here uses code of the product: the hash, the JSON reader and the rules for reading a store are
//! written again from `docs/spec/FORMATS.md`, so that a mistake in the product is not repeated here.

#![forbid(unsafe_code)]

use std::path::PathBuf;

mod agent;
pub mod fake;
pub mod forge;
pub mod html;
pub mod json;
pub mod killing;
pub mod notes;
mod picture;
mod program;
pub mod reading;
pub mod removal;
mod repo;
mod run;
mod sandbox;
pub mod scene;
pub mod scan;
pub mod sha256;
mod sound;
mod store;
mod transcript;
pub mod transport;
pub mod viewer;
mod watch;

pub use agent::{
    Agent, Call, NO_HOOKS, Program, eventually, hook_commands, next_second, now_ms, rfc3339,
};
pub use json::Json;
pub use picture::Picture;
pub use program::{copy_program, kill_group, put_program};
pub use repo::{Format, Repo};
pub use run::{Run, Started};
pub use sandbox::{Env, Sandbox, ceiling};
pub use store::{Change, Files, LEDGER, Snapshot, Store, link_record, session_id, void_record};
pub use transcript::Transcript;
pub use viewer::Viewer;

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

/// A path as the text of a command-line argument.
pub fn text(path: &std::path::Path) -> &str {
    path.to_str().expect("test paths are UTF-8")
}
