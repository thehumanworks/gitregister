//! The command line: what it accepts, what it prints, how it exits, and what it leaves alone.

mod binary;
mod counting;
mod disturbed;
mod doctor;
mod excluded;
mod import;
mod init;
mod interrupted;
mod machines;
#[path = "../../../host/tests/store/make.rs"]
#[allow(dead_code)] // allow: shared with the tests of the host, which use more of it
mod make;
mod measure;
mod outcome;
mod parsing;
#[path = "../../../host/tests/store/plant.rs"]
#[allow(dead_code)] // allow: shared with the tests of the host, which use more of it
mod plant;
mod redact;
mod secrets;
mod status;
#[path = "../../../host/tests/support/mod.rs"]
mod support;
mod table;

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

/// The machine of a user without configuration in `cwd`.
fn real(cwd: impl AsRef<Path>) -> RealHost {
    let env = plain_env(Path::new("/dev/null"));
    let cwd = cwd.as_ref().to_path_buf();
    RealHost::new(cwd, env, "/bin/sh".into(), Mode::Foreground)
}

/// Every output of every test passes here: no control character but the line feed, and none that changes the direction
/// of text (REQ-NFR-008).
fn assert_is_plain(text: &str) {
    let acts = |c: char| {
        let directions = ['\u{61c}', '\u{200e}', '\u{200f}'];
        (c.is_control() && c != '\n')
            || directions.contains(&c)
            || ('\u{202a}'..='\u{202e}').contains(&c)
            || ('\u{2066}'..='\u{2069}').contains(&c)
    };
    assert!(!text.chars().any(acts), "{text:?}");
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
        Fixture { dir, code }
    }

    fn with_store(object_format: &str) -> Fixture {
        let fixture = Fixture::new(object_format);
        assert_eq!(fixture.run(&["init"]).status, 0);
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

fn write(path: &str, content: &[u8]) {
    fs::create_dir_all(Path::new(path).parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}
