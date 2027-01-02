//! The command line: what it accepts, what it prints, how it exits, and what it leaves alone.

mod antigravity;
mod apart;
mod binary;
mod blame;
mod changes;
mod counting;
mod disturbed;
mod doctor;
mod drain;
mod excluded;
mod exported;
mod family;
mod fetch;
mod forge;
mod held;
mod hook;
mod import;
mod init;
mod install;
mod interrupted;
mod kept_private;
mod link;
mod links;
mod log;
mod machines;
#[path = "../../../host/tests/store/make.rs"]
#[allow(dead_code)] // allow: shared with the tests of the host, which use more of it
mod make;
mod measure;
mod measure_verify;
mod messages;
mod naming;
mod outcome;
#[path = "../../../host/tests/support/outer.rs"]
mod outer;
mod parsing;
mod partial;
mod pause;
#[path = "../../../host/tests/support/person.rs"]
mod person;
#[path = "../../../host/tests/store/plant.rs"]
#[allow(dead_code)] // allow: shared with the tests of the host, which use more of it
mod plant;
mod private;
mod processes;
mod purge;
#[path = "../../../core/tests/support/mod.rs"]
mod random;
mod ranges;
mod recorded;
mod redact;
mod repair;
mod resolve;
#[path = "../../../host/tests/support/running.rs"]
mod running;
mod scope;
mod secrets;
mod serve;
mod sessions;
mod shapes;
mod share;
mod show;
mod status;
#[path = "../../../host/tests/support/mod.rs"]
mod support;
mod sync;
mod table;
mod transcript;
mod typed;
mod verify;
mod waiting;
mod went;
mod why;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use register_cli::{Machine, Start, run};
use register_core::json::{Json, Limits, parse};
use register_host::{Host, HostError, Layout, Locked, Mode, RealHost};
use support::{Footprint, TempDir, collect, git, make_repository, plain_env};

/// What a command did.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ran {
    status: u8,
    out: String,
    err: String,
}

impl Ran {
    /// The JSON document that is the whole output.
    fn json(&self) -> Json {
        let line = self.out.strip_suffix('\n').unwrap();
        assert!(!line.contains('\n'), "one line: {line}");
        parse(line.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap()
    }
}

/// Runs the program as `called` on the machine that is given.
fn run_as<M: Machine>(called: &str, arguments: &[&str], machine: Result<M, HostError>) -> Ran {
    let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
    let start = Start {
        called: called.as_ref(),
        arguments: &arguments,
        is_terminal: false,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let status = run(&start, |_| machine, &mut out, &mut err);
    let ran = Ran {
        status,
        out: String::from_utf8(out).unwrap(),
        err: String::from_utf8(err).unwrap(),
    };
    for text in [&ran.out, &ran.err] {
        assert_is_plain(text);
    }
    ran
}

fn run_on(arguments: &[&str], machine: impl Machine) -> Ran {
    run_as("gitregister", arguments, Ok(machine))
}

/// The home directory of the user in the tests: `home` beside the repository, in the directory of the test. A drain takes
/// the transcripts of the agents only from there.
fn home_of(cwd: impl AsRef<Path>) -> PathBuf {
    let is_test = |path: &&Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with("gitregister-test-")
    };
    let cwd = fs::canonicalize(&cwd).unwrap_or(cwd.as_ref().to_path_buf());
    let home = cwd.ancestors().find(is_test).map(|path| path.join("home"));
    // Most tests make none.
    home.filter(|home| home.is_dir())
        .unwrap_or(PathBuf::from("/dev/null"))
}

/// The machine of a user without configuration in `cwd`.
fn real(cwd: impl AsRef<Path>) -> RealHost {
    let env = plain_env(&home_of(&cwd));
    let cwd = cwd.as_ref().to_path_buf();
    RealHost::new(cwd, env, "/bin/sh".into(), Mode::Foreground)
}

/// How long a test waits for what has to happen, on a machine that does much else.
const PATIENCE: Duration = Duration::from_secs(120);

/// What a command of a person says when somebody else had the lock for the ten seconds that it waits (ARCHITECTURE section
/// 5.1).
const REFUSED: &str = "gitregister: another gitregister command is running; try again.\n";
/// What it says before that, after the first second. The program writes it to standard error at once; a machine of a test keeps
/// it apart from what the command prints in the end.
const WAITS: &str = "gitregister: waiting for another gitregister command to finish, for at most 10 seconds at a time.\n";
const TEN_SECONDS: Duration = Duration::from_millis(199 * 50);

/// What a command says in the end that was run at `since` and gave `first`. While others are at work with the lock for
/// longer than it waits, it is run again as it says, which is always safe. A machine that does much else can take that long
/// for the work of a moment. The command has to wait its time before it says so, and has to have the lock in the end. Until
/// then it has done nothing, so it printed nothing, or what `init` finds before it waits. That it waited is no part of what
/// this gives.
fn in_the_end(mut since: Instant, first: Ran, mut again: impl FnMut() -> Ran) -> Ran {
    let without_the_wait = |mut ran: Ran| {
        if let Some(rest) = ran.err.strip_prefix(WAITS) {
            ran.err = rest.to_string();
        }
        ran
    };
    let start = Instant::now();
    let mut ran = without_the_wait(first);
    while ran.err == REFUSED {
        assert!(since.elapsed() >= TEN_SECONDS, "it did not wait");
        assert_eq!(ran.status, 2);
        assert!(
            ran.out.is_empty() || says_only_the_store(&ran.out),
            "{ran:?}"
        );
        assert!(start.elapsed() < PATIENCE, "nobody can have the lock");
        since = Instant::now();
        ran = without_the_wait(again());
    }
    ran
}

/// Whether an output is what `init` says about a store that was there already, and nothing about a hook.
fn says_only_the_store(out: &str) -> bool {
    let lines: Vec<&str> = out.lines().collect();
    let [first, path, format] = lines[..] else {
        return false;
    };
    first == "This repository has a register already."
        && path.starts_with("  path  ")
        && format.starts_with("  object format  ")
}

/// Takes the lock at `path`, which nobody keeps. A lock that was given back can still be found busy for a moment, because a
/// program that another test starts has every open file of this process until it runs.
fn take(host: &mut RealHost, path: &str) {
    let start = Instant::now();
    while host.try_lock(path) != Ok(Locked::Held) {
        assert!(start.elapsed() < PATIENCE, "it was not let go of");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Whether nobody has the lock of this file now. This look lets go of the lock by word and not by closing the file, so it
/// leaves nothing to the programs that other tests start, as [`take`] says.
fn is_free(path: &str) -> bool {
    let file = fs::File::open(path).unwrap();
    let is_free = file.try_lock().is_ok();
    if is_free {
        file.unlock().unwrap();
    }
    is_free
}

/// The first and the last of each range of characters that no output has, copied from ARCHITECTURE section 7.6 and not
/// from the code. The line feed is one of them inside a line.
const HIDDEN: [(u32, u32); 17] = [
    (0x00, 0x1f),
    (0x7f, 0x7f),
    (0x80, 0x9f),
    (0x2028, 0x2028),
    (0x2029, 0x2029),
    (0x061c, 0x061c),
    (0x200e, 0x200e),
    (0x200f, 0x200f),
    (0x202a, 0x202e),
    (0x2066, 0x2069),
    (0x00ad, 0x00ad),
    (0x180e, 0x180e),
    (0x200b, 0x200b),
    (0x2060, 0x2064),
    (0xfeff, 0xfeff),
    (0xfff9, 0xfffb),
    (0xe0000, 0xe007f),
];

/// Every output of every test passes here: no character of the list but the line feed at the end of a line
/// (REQ-NFR-008).
fn assert_is_plain(text: &str) {
    let is_hidden = |c: char| {
        let mut ranges = HIDDEN.iter();
        c != '\n' && ranges.any(|(first, last)| (*first..=*last).contains(&u32::from(c)))
    };
    assert!(!text.chars().any(is_hidden), "{text:?}");
}

/// A repository in a directory of its own.
struct Fixture {
    dir: TempDir,
    code: String,
}

impl Fixture {
    fn new(object_format: &str) -> Fixture {
        let dir = TempDir::new();
        let code = dir.at("code");
        make_repository(&code, object_format);
        git(&code, &["config", "gc.auto", "0"]);
        git(&code, &["config", "maintenance.auto", "false"]);
        Fixture { dir, code }
    }

    /// With a register, and without the hooks that `init` installs too.
    fn with_store(object_format: &str) -> Fixture {
        let fixture = Fixture::new(object_format);
        assert_eq!(real(&fixture.code).ensure_store(), Ok(true));
        fixture
    }

    fn run(&self, arguments: &[&str]) -> Ran {
        run_on(arguments, real(&self.code))
    }

    fn layout(&self) -> Layout {
        real(&self.code).discover().unwrap()
    }

    fn register(&self) -> String {
        self.layout().register()
    }

    fn store(&self) -> String {
        self.layout().store()
    }

    /// Every file with its content, those of the register too.
    fn everything(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        everything(&self.code)
    }

    /// The same after a command has waited for the lock: the empty file with which it said so is left, and nothing else.
    fn and_the_sign(&self, before: &BTreeMap<PathBuf, Vec<u8>>) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = before.clone();
        files.insert(format!("{}/lock.wait", self.register()).into(), Vec::new());
        files
    }

    /// Waits until the lock of the store is free, which a command before has given back. A program that another test starts
    /// has every open file of this process until it runs, so for a moment the lock can still be held: `doctor` says so, and
    /// a `repair` waits and leaves `lock.wait`.
    fn wait_for_lock(&self) {
        let lock = self.layout().lock();
        let start = Instant::now();
        while !is_free(&lock) {
            assert!(start.elapsed() < PATIENCE, "it was not let go of");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn everything(path: &str) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    collect(Path::new(path), Path::new("/nothing/left/out"), &mut files);
    files
}

/// The names of the files that two looks at a directory do not have in common, with what became of each. Never what is in
/// them: that can be a transcript.
fn differences(before: &BTreeMap<PathBuf, Vec<u8>>, after: &BTreeMap<PathBuf, Vec<u8>>) -> String {
    let names: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    let lines = names.into_iter().filter_map(|name| {
        let what = match (before.get(name), after.get(name)) {
            (None, _) => "is new",
            (_, None) => "is gone",
            (was, is) if was != is => "has other content",
            _ => return None,
        };
        Some(format!("{} {what}", name.display()))
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The row of an output that starts with a name, without the name.
fn row<'a>(out: &'a str, name: &str) -> &'a str {
    let mut lines = out.lines().filter_map(|line| line.strip_prefix(name));
    let found = lines.next().unwrap_or_else(|| panic!("no {name} in {out}"));
    found.trim_start()
}

/// Puts a copy of a directory in the place of another.
fn copy(from: &str, to: &str) {
    let _ = fs::remove_dir_all(to);
    let copied = std::process::Command::new("cp")
        .envs([support::ceiling()])
        .args(["-R", from, to])
        .status();
    assert!(copied.unwrap().success());
}

fn write(path: &str, content: &[u8]) {
    fs::create_dir_all(Path::new(path).parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}
