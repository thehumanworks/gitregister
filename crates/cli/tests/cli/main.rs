//! The command line: what it accepts, what it prints, how it exits, and what it leaves alone.

mod binary;
mod counting;
mod disturbed;
mod doctor;
mod drain;
mod excluded;
mod held;
mod hook;
mod import;
mod init;
mod install;
mod interrupted;
mod link;
mod links;
mod log;
mod machines;
#[path = "../../../host/tests/store/make.rs"]
#[allow(dead_code)] // allow: shared with the tests of the host, which use more of it
mod make;
mod measure;
mod measure_verify;
mod naming;
mod outcome;
mod parsing;
mod partial;
mod pause;
#[path = "../../../host/tests/store/plant.rs"]
#[allow(dead_code)] // allow: shared with the tests of the host, which use more of it
mod plant;
mod private;
mod processes;
mod ranges;
mod recorded;
mod redact;
mod repair;
#[path = "../../../host/tests/support/running.rs"]
mod running;
mod scope;
mod secrets;
mod sessions;
mod shapes;
mod show;
mod status;
#[path = "../../../host/tests/support/mod.rs"]
mod support;
mod table;
mod transcript;
mod verify;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use register_cli::{Machine, Start, run};
use register_core::json::{Json, Limits, parse};
use register_host::{HostError, Layout, Mode, RealHost};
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
}

fn everything(path: &str) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    collect(Path::new(path), Path::new("/nothing/left/out"), &mut files);
    files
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
        .args(["-R", from, to])
        .status();
    assert!(copied.unwrap().success());
}

fn write(path: &str, content: &[u8]) {
    fs::create_dir_all(Path::new(path).parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}
