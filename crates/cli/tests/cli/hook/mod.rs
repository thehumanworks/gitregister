//! The hooks: what Git and the agents call. Most of it runs the built program from hooks of real Git, wired by hand.

mod agent;
mod antigravity;
mod failing;
mod git;
mod inside;
mod message;

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use register_core::event::{Body, Event, EventName, Parsed, parse};

use register_host::{Host, Locked, RealHost};

use crate::{Fixture, TempDir, git, processes, real};

const PROGRAM: &str = env!("CARGO_BIN_EXE_gitregister");

/// The hooks of Git that call the program.
const HOOKS: [&str; 4] = [
    "post-commit",
    "post-rewrite",
    "pre-push",
    "prepare-commit-msg",
];

/// The native ID of an invented session of Claude Code.
const SESSION: &str = "0f8e1c52-6a3b-4d7e-9b10-2c4d5e6f7a8b";

/// The environment of a command that Claude Code runs.
const AGENT: [(&str, &str); 2] = [("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", SESSION)];

/// A repository whose hooks call the program.
struct Wired {
    fixture: Fixture,
    /// It has the lock of the store, so that a drain that a hook starts leaves the events to the test.
    _locked: RealHost,
    /// When it was made, in seconds. Every event is from then or later.
    since: u64,
}

impl Wired {
    /// With a register.
    fn new(object_format: &str) -> Wired {
        let since = seconds();
        let fixture = Fixture::with_store(object_format);
        wire(&fixture.code);
        let mut host = real(&fixture.code);
        let locked = host.try_lock(&fixture.layout().lock()).unwrap();
        assert_ne!(locked, Locked::Busy);
        Wired {
            fixture,
            _locked: host,
            since,
        }
    }

    fn code(&self) -> &str {
        &self.fixture.code
    }

    /// A path in the register.
    fn at(&self, name: &str) -> String {
        format!("{}/.git/register/{name}", self.code())
    }

    /// Runs Git as a user does, in a directory below that of the fixture.
    fn git(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        git_in(self.code(), args, env)
    }

    /// Calls a hook directly, with nothing on standard input.
    fn hook(&self, args: &[&str], env: &[(&str, &str)]) {
        call(self.code(), args, env, b"");
    }

    /// The events in the queue, in the order of their names. Each file has a name and a content as FORMATS section 6
    /// says, and a time since this was made.
    fn events(&self) -> Vec<Event> {
        let Ok(entries) = fs::read_dir(self.at("events")) else {
            return Vec::new();
        };
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<String> = names.collect();
        names.sort();
        names.iter().map(|name| self.event(name)).collect()
    }

    fn event(&self, name: &str) -> Event {
        assert!(EventName::parse(name).is_some(), "{name}");
        let bytes = fs::read(self.at(&format!("events/{name}"))).unwrap();
        let Ok(Parsed::Known(event)) = parse(&bytes) else {
            panic!("{name}: {}", String::from_utf8_lossy(&bytes));
        };
        assert_eq!(event.encode(), bytes);
        let at = match event.body() {
            Body::Commit(commit) => commit.at,
            Body::Rewrite(rewrite) => rewrite.at,
            Body::Session(session) => session.at,
            Body::Pushed(pushed) => pushed.at,
        };
        let nanoseconds: u64 = name[..20].parse().unwrap();
        assert_eq!(at.seconds(), nanoseconds / 1_000_000_000, "{name}");
        assert!((self.since..=seconds()).contains(&at.seconds()), "{name}");
        event
    }

    /// The events since the last look, which are then gone.
    fn take(&self) -> Vec<Event> {
        let events = self.events();
        let _ = fs::remove_dir_all(self.at("events"));
        events
    }

    /// The operation and what follows it in each line of the log. Every line has the form of ARCHITECTURE section 4.5.
    fn log(&self) -> Vec<String> {
        let log = fs::read_to_string(self.at("log")).unwrap_or_default();
        let rest = |line: &str| {
            let (seconds, rest) = line.split_once(' ').unwrap();
            assert!(seconds.parse::<u64>().unwrap() > 1_700_000_000, "{line}");
            let words: Vec<&str> = rest.split(' ').collect();
            let (operation, kind) = (words[0], words[1]);
            assert!(
                operation == "hook" || operation.starts_with("hook-"),
                "{line}"
            );
            let kinds = ["input", "io", "no-store", "repository", "program-failed"];
            assert!(kinds.contains(&kind), "{line}");
            for number in &words[2..] {
                let (_, number) = number.split_once('=').unwrap();
                assert!(number.parse::<u64>().is_ok(), "{line}");
            }
            rest.to_string()
        };
        log.lines().map(rest).collect()
    }

    /// That a text is in no file under `.git`, but for the events.
    fn assert_nowhere(&self, planted: &str) {
        let files = crate::everything(&format!("{}/.git", self.code()));
        for (path, content) in files {
            if path.starts_with(self.at("events")) {
                continue;
            }
            let is_there = contains(&content, planted.as_bytes());
            assert!(!is_there, "{planted} in {}", path.display());
        }
    }
}

/// The time now, in whole seconds since 1970.
fn seconds() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap().as_secs()
}

fn contains(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|window| window == what)
}

/// The JSON of an event.
fn text(event: &Event) -> &str {
    std::str::from_utf8(event.encode()).unwrap()
}

/// The JSON of the events without their times.
fn timeless(events: &[Event]) -> Vec<String> {
    let timeless = |event| {
        let (_, rest) = text(event).split_once(',').unwrap();
        format!("{{{rest}")
    };
    events.iter().map(timeless).collect()
}

/// Puts two lines that call the program into each hook of a repository. A second process writes them: Linux does not
/// start a file that is open for writing, and a child of another test could still have it open.
fn wire(code: &str) {
    for name in HOOKS {
        let hook = format!("#!/bin/sh\nexec '{PROGRAM}' hook {name} \"$@\"\n");
        write_program(&format!("{code}/.git/hooks/{name}"), &hook);
    }
}

fn write_program(path: &str, text: &str) {
    let script = "mkdir -p \"${1%/*}\" && printf '%s' \"$2\" > \"$1\" && chmod +x \"$1\"";
    let done = Command::new("/bin/sh")
        .envs([crate::support::ceiling()])
        .args(["-c", script, "sh", path, text])
        .status();
    assert!(done.unwrap().success());
}

/// A command with the environment of a user without configuration.
pub fn command(program: &str, cwd: &str, args: &[&str], env: &[(&str, &str)]) -> Command {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs([crate::support::ceiling()])
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "A U Thor")
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_AUTHOR_DATE", "1700000000 +0000")
        .env("GIT_COMMITTER_NAME", "C O Mitter")
        .env("GIT_COMMITTER_EMAIL", "committer@example.com")
        .env("GIT_COMMITTER_DATE", "1700000000 +0000")
        .envs(env.iter().copied())
        .stdin(Stdio::null());
    command
}

fn git_in(cwd: &str, args: &[&str], env: &[(&str, &str)]) -> Output {
    let output = command("git", cwd, args, env).output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "git {args:?}: {errors}");
    output
}

/// Calls a hook of the built program with an input, and sees that it prints nothing and that its status is 0. Gives the ID
/// of its process.
pub fn call(cwd: &str, args: &[&str], env: &[(&str, &str)], input: &[u8]) -> u32 {
    let args = [&["hook"], args].concat();
    assert_silent(command(PROGRAM, cwd, &args, env), input)
}

fn assert_silent(mut command: Command, input: &[u8]) -> u32 {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let id = child.id();
    // A hook may end without reading. Git and the agents do not mind either.
    let _ = child.stdin.take().unwrap().write_all(input);
    let output = child.wait_with_output().unwrap();
    let said = (output.status.code(), &*output.stdout, &*output.stderr);
    assert_eq!(said, (Some(0), &b""[..], &b""[..]), "{command:?}");
    id
}

/// The `PATH` with each Git of the tests first. One that is not there would leave the test to the next Git.
fn paths() -> Vec<String> {
    let path = std::env::var("PATH").unwrap();
    let gits = processes::gits().into_iter();
    let gits = gits.inspect(|git| assert!(git.is_file(), "no {}", git.display()));
    gits.map(|git| format!("{}:{path}", git.parent().unwrap().display()))
        .collect()
}

/// The ID of a commit.
fn id(code: &str, of: &str) -> String {
    git(code, &["rev-parse", of]).trim_end().to_string()
}

/// The same repository twice, once with the hooks and once without any. Whatever Git does in both has to come out the
/// same.
struct Twins {
    wired: Wired,
    plain: Fixture,
}

impl Twins {
    fn new(object_format: &str) -> Twins {
        Twins {
            wired: Wired::new(object_format),
            plain: Fixture::new(object_format),
        }
    }

    /// Runs Git in both and compares what it printed, `HEAD` and every ref.
    fn git(&self, args: &[&str], env: &[(&str, &str)]) {
        let with = self.wired.git(args, env);
        let without = git_in(&self.plain.code, args, env);
        assert_eq!(with, without, "git {args:?}");
        for ask in [&["for-each-ref"][..], &["rev-parse", "HEAD"], &["status"]] {
            let answer = git(self.wired.code(), ask);
            assert_eq!(answer, git(&self.plain.code, ask), "git {args:?}, {ask:?}");
        }
    }
}

/// A `git` that writes down each call after the ID of the process that made it, and passes it on, and the `PATH` with it.
fn counting_git(dir: &TempDir) -> (String, String) {
    let path = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&path).map(|dir| dir.join("git"));
    let real = real.into_iter().find(|git| git.is_file()).unwrap();
    let calls = dir.at("calls");
    let body = format!(
        "#!/bin/sh\necho \"$PPID $*\" >> '{calls}'\nexec '{}' \"$@\"\n",
        real.display()
    );
    write_program(&dir.at("bin/git"), &body);
    (format!("{}:{path}", dir.at("bin")), calls)
}

/// The fixture of an agent's input, for a session that works in `cwd`.
pub fn input(name: &str, cwd: &str) -> Vec<u8> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hooks");
    let input = fs::read_to_string(dir.join(name)).unwrap();
    input.replace("@CWD@", cwd).into_bytes()
}
