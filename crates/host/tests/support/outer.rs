//! A repository around the temporary directory of the tests. It uses nothing of this crate but `support`, so that the tests
//! of another crate can include it with `#[path]`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::support::{TempDir, collect, make_repository};

/// Says to the second process that it is one.
const INNER: &str = "GITREGISTER_TEST_INNER";

pub fn is_inner() -> bool {
    std::env::var_os(INNER).is_some()
}

/// Runs the test `inner` of this program in a second process whose temporary directory lies in a repository, and checks that
/// this repository has every byte that it had, and no more.
pub fn stays_as_it_is(inner: &str) {
    let dir = TempDir::new();
    let code = dir.at("code");
    make_repository(&code, "sha1");
    let temporary = dir.at("code/tmp");
    fs::create_dir(&temporary).unwrap();
    let before = files(&dir.at("code/.git"));
    let ran = Command::new(std::env::current_exe().unwrap())
        .envs([crate::support::ceiling()])
        .args(["--exact", inner, "--nocapture"])
        .env(INNER, "1")
        .env("TMPDIR", &temporary)
        .output()
        .unwrap();
    let after = files(&dir.at("code/.git"));
    let out = String::from_utf8_lossy(&ran.stdout);
    let said = format!("{out}{}", String::from_utf8_lossy(&ran.stderr));
    let differ = |path: &&PathBuf| before.get(*path) != after.get(*path);
    let mut changed: Vec<_> = before.keys().chain(after.keys()).filter(differ).collect();
    changed.dedup();
    assert!(changed.is_empty(), "changed: {changed:#?}\n{said}");
    assert!(ran.status.success(), "{said}");
    assert!(out.contains("1 passed"), "no such test: {said}");
}

fn files(path: &str) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    collect(Path::new(path), Path::new("/nothing/left/out"), &mut files);
    files
}
