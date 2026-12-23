//! The tests of the shell against the real machine: real Git, real files, real processes.

mod child;
mod contract;
mod discover;
mod files;
mod git;
mod lock;
mod log;
mod process;
mod store;
#[path = "../support/mod.rs"]
mod support;

use std::path::Path;

use register_host::{Mode, RealHost};
use support::{TempDir, make_repository, plain_env};

/// A host in `cwd` of a user without configuration, with extra variables.
fn host_with(cwd: impl AsRef<Path>, extra: &[(&str, &str)]) -> RealHost {
    let cwd = cwd.as_ref();
    let mut env = plain_env(Path::new("/dev/null"));
    env.extend(
        extra
            .iter()
            .map(|(name, value)| (name.into(), value.into())),
    );
    RealHost::new(cwd.to_path_buf(), env, "/bin/sh".into(), Mode::Foreground)
}

fn host(cwd: impl AsRef<Path>) -> RealHost {
    host_with(cwd, &[])
}

/// A directory with a repository `code` in it.
fn with_repository() -> (TempDir, String) {
    let dir = TempDir::new();
    let code = dir.at("code");
    make_repository(&code, "sha1");
    (dir, code)
}

/// Puts a program `git` with this shell script as its body into `bin` below `dir`, and gives the `PATH`
/// for it. The file is written by a second process: Linux does not start a file that is open for writing,
/// and a child of another test thread could still have it open.
fn fake_git(dir: &TempDir, body: &str) -> String {
    let write = "mkdir -p bin && printf '%s' \"$1\" > bin/git && chmod +x bin/git";
    let done = std::process::Command::new("/bin/sh")
        .args(["-c", write, "sh", &format!("#!/bin/sh\n{body}\n")])
        .current_dir(dir.path())
        .status();
    assert!(done.unwrap().success());
    dir.at("bin")
}

/// Where the Git of the tests is.
fn real_git() -> String {
    let path = std::env::var_os("PATH").unwrap();
    let git = std::env::split_paths(&path).map(|dir| dir.join("git"));
    let git = git.into_iter().find(|git| git.is_file()).unwrap();
    git.to_str().unwrap().to_string()
}
