//! The place of a test is no part of a repository that the temporary directory lies in.

use std::fs;
use std::path::Path;

use register_host::{Host, HostError};

use crate::support::{TempDir, git};
use crate::{host_with, outer, real_git};

// REQ-CAPTURE-008: on 2026-12-23 the tests made a register and hooks in the repository of this project.
#[test]
fn a_repository_around_the_tests_stays_as_it_is() {
    outer::stays_as_it_is("apart::inner");
}

/// Not a test of its own: the body of the second process. Otherwise it does nothing.
#[test]
fn inner() {
    if !outer::is_inner() {
        return;
    }
    let old = std::env::var("GITREGISTER_OLD_GIT").expect("GITREGISTER_OLD_GIT is not set");
    let mut found = Vec::new();
    for program in [real_git(), old] {
        let dir = TempDir::new();
        let below = dir.at("below");
        fs::create_dir(&below).unwrap();
        // The directory of the test itself is such a place too.
        for place in [Path::new(&below), dir.path()] {
            let path = program.rsplit_once('/').unwrap().0;
            let named = place.to_str().unwrap();
            let host = |cwd: &Path| host_with(cwd, &[("PATH", path)]);
            let is_nowhere = |error: Option<HostError>| {
                error.is_some_and(|error| matches!(error, HostError::NotARepository { .. }))
            };
            let set = ["config", "register.inner", "x"];
            let ran = host(place).run("git", &set, b"").unwrap();
            for (what, is_apart) in [
                ("discover", is_nowhere(host(place).discover().err())),
                ("ensure_store", is_nowhere(host(place).ensure_store().err())),
                ("hook", host(place).discover_for_hook(None, false).is_err()),
                (
                    "hook of an agent",
                    host(Path::new("/"))
                        .discover_for_hook(Some(named), false)
                        .is_err(),
                ),
                ("run", ran.status != 0),
                (
                    "git",
                    std::panic::catch_unwind(|| git(named, &set)).is_err(),
                ),
            ] {
                if !is_apart {
                    found.push(format!("{what} in {named} with {program}"));
                }
            }
        }
    }
    assert!(found.is_empty(), "found a repository: {found:#?}");
}
