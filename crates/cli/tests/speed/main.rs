//! How long each hook of Git takes (REQ-NFR-004). The table is always printed. The times are only asserted when it is run
//! for them, because the machine that runs the tests is often busy (ARCHITECTURE section 9):
//!
//! `GITREGISTER_SPEED_STRICT=1 cargo test --release -p gitregister --test speed -- --nocapture`
//!
//! It is a test program of its own, so that no other test of this crate runs beside it, and its two tests take turns.

#[path = "../../../host/tests/support/mod.rs"]
#[allow(dead_code)] // allow: shared with the other tests, which use more of it
mod support;

mod installed;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use support::{TempDir, git, make_repository};

const PROGRAM: &str = env!("CARGO_BIN_EXE_gitregister");
const TIMES: usize = 200;
/// What the 95th percentile stays under, on a quiet machine.
const BOUND: Duration = Duration::from_millis(20);
/// A variable of this test and not of the program. When it is set the times count.
const STRICT: &str = "GITREGISTER_SPEED_STRICT";

/// What Git sets for `prepare-commit-msg` when it opens no editor.
const PERSON: [(&str, &str); 1] = [("GIT_EDITOR", ":")];

const AGENT: [(&str, &str); 3] = [
    ("GIT_EDITOR", ":"),
    ("CLAUDECODE", "1"),
    (
        "CLAUDE_CODE_SESSION_ID",
        "0f8e1c52-6a3b-4d7e-9b10-2c4d5e6f7a8b",
    ),
];

/// Whoever measures has this.
static TURN: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The time that so many of a hundred stay under.
fn percentile(times: &[Duration], percent: usize) -> Duration {
    let mut times = times.to_vec();
    times.sort();
    times[(times.len() - 1) * percent / 100]
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

/// On a count mismatch, distinguish a whole missing call from a partly written group.
/// All the events of one call have the same time and process ID (FORMATS section 6).
fn queue_groups(code: &str) -> std::io::Result<BTreeMap<usize, usize>> {
    let mut groups = BTreeMap::new();
    for file in fs::read_dir(format!("{code}/.git/register/events"))? {
        let name = file?.file_name();
        if let Some((group, _)) = name.to_string_lossy().rsplit_once('-') {
            *groups.entry(group.to_owned()).or_insert(0) += 1;
        }
    }
    let mut sizes = BTreeMap::new();
    for size in groups.into_values() {
        *sizes.entry(size).or_insert(0) += 1;
    }
    Ok(sizes)
}

fn command(code: &str, args: &[&str], env: &[(&str, &str)]) -> Command {
    let mut command = Command::new(PROGRAM);
    command
        .args(args)
        .current_dir(code)
        .env_clear()
        .envs([support::ceiling()])
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .envs(env.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

// REQ-NFR-004
#[test]
fn each_hook_returns_quickly() {
    let _turn = turn();
    let dir = TempDir::new();
    let code = &dir.at("code");
    make_repository(code, "sha1");
    assert!(command(code, &["init"], &[]).status().unwrap().success());

    // A rebase is under way, so the drains that the hooks start leave every event, and the test can count them.
    fs::create_dir(format!("{code}/.git/rebase-merge")).unwrap();

    let pairs = |number: usize| {
        let file = dir.at(&format!("pairs-{number}"));
        let pair = |number| format!("{number:040x} {:040x}\n", number + (1 << 40));
        fs::write(&file, (0..number).map(pair).collect::<String>()).unwrap();
        Some(file)
    };
    let prepare = ["prepare-commit-msg", ".git/COMMIT_EDITMSG", "message"];
    let amend = ["post-rewrite", "amend"];
    let message = format!("{code}/.git/COMMIT_EDITMSG");
    let trailer = |value| {
        git(code, &["config", "register.trailer", value]);
    };
    let events = || fs::read_dir(format!("{code}/.git/register/events")).map_or(0, Iterator::count);

    let mut slow = Vec::new();
    // The name, the arguments, the environment, the input, and how many events each call leaves.
    let mut measure = |name: &str, args: &[&str], env: &[_], input: Option<String>, leaves| {
        let args = [&["hook"], args].concat();
        let before = events();
        let one = |_| {
            fs::write(&message, "one\n").unwrap();
            let mut command = command(code, &args, env);
            if let Some(input) = &input {
                command.stdin(File::open(input).unwrap());
            }
            let start = Instant::now();
            let status = command.status().unwrap();
            let time = start.elapsed();
            assert!(status.success());
            time
        };
        let times: Vec<Duration> = (0..TIMES).map(one).collect();
        assert_eq!(
            events() - before,
            TIMES * leaves,
            "{name}, longest call {:?}, {before} earlier events, whole queue (group size: calls) {:?}, log exists {:?}",
            times.iter().max().unwrap(),
            queue_groups(code),
            fs::exists(format!("{code}/.git/register/log")),
        );
        let of = |percent| percentile(&times, percent);
        let ms = |percent| milliseconds(of(percent));
        println!(
            "{name}: median {:.1} ms, 95th percentile {:.1} ms",
            ms(50),
            ms(95)
        );
        if of(95) >= BOUND {
            slow.push((name.to_string(), of(95)));
        }
        fs::read(&message).unwrap() != b"one\n"
    };

    measure("post-commit, no marker", &["post-commit"], &PERSON, None, 1);
    measure("post-commit, a marker", &["post-commit"], &AGENT, None, 1);
    measure("post-rewrite, 1 pair", &amend, &PERSON, pairs(1), 1);
    measure("post-rewrite, 1,000 pairs", &amend, &PERSON, pairs(1000), 4);
    let push = ["pre-push", "origin", "x"];
    measure("pre-push", &push, &PERSON, None, 1);
    trailer("true");
    let name = "prepare-commit-msg, no marker";
    assert!(!measure(name, &prepare, &PERSON, None, 0));
    let name = "prepare-commit-msg, the trailer";
    assert!(measure(name, &prepare, &AGENT, None, 0));
    trailer("false");
    let name = "prepare-commit-msg, register.trailer false";
    assert!(!measure(name, &prepare, &AGENT, None, 0));

    assert!(!fs::exists(format!("{code}/.git/register/log")).unwrap());
    if std::env::var_os(STRICT).is_some() {
        assert_eq!(slow, [], "not under {BOUND:?}");
    }
}
