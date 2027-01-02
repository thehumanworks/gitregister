//! The tests of the shell against the real machine: real Git, real files, real processes.

mod apart;
mod child;
mod contract;
mod deleted;
mod discover;
mod files;
mod forge;
mod git;
mod links;
mod lock;
mod log;
mod looking;
#[path = "../support/outer.rs"]
mod outer;
mod process;
mod pushing;
#[path = "../support/running.rs"]
mod running;
mod store;
#[path = "../support/mod.rs"]
mod support;
mod unpack;

use std::path::Path;
use std::time::{Duration, Instant};

use register_host::{Host, Locked, Mode, RealHost};
use support::{TempDir, make_repository, plain_env, put_program};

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

/// Waits until `is_so`. Only a test that fails waits for all of this time.
fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "waited for: {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Takes a lock that was just given up. A program that another thread of the tests is starting has every open file of
/// this process until it runs, so the lock can come a moment later.
fn take(host: &mut (impl Host + ?Sized), lock: &str) {
    wait_until("the lock", || host.try_lock(lock) == Ok(Locked::Held));
}

/// Puts a program `git` with this shell script as its body into `bin` below `dir`, and gives the `PATH`
/// for it.
fn fake_git(dir: &TempDir, body: &str) -> String {
    put_program(dir.at("bin/git"), format!("#!/bin/sh\n{body}\n"), 0o755);
    dir.at("bin")
}

/// Where the Git of the tests is.
fn real_git() -> String {
    let path = std::env::var_os("PATH").unwrap();
    let git = std::env::split_paths(&path).map(|dir| dir.join("git"));
    let git = git.into_iter().find(|git| git.is_file()).unwrap();
    git.to_str().unwrap().to_string()
}
