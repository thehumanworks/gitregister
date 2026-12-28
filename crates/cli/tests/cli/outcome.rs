//! The rows of ARCHITECTURE section 7.5: exit statuses, where output goes, and what a failure says.

use std::ffi::OsString;
use std::io::{self, ErrorKind, Write};

use register_cli::{Start, run};
use register_core::json::Json;
use register_host::fake::{Call, FakeHost};
use register_host::{GitVersion, HostError};

use crate::machines::{fake, layout, printed};
use crate::{Fixture, assert_is_plain, real, run_as, run_on};

fn old() -> HostError {
    HostError::GitTooOld(GitVersion {
        major: 2,
        minor: 30,
    })
}

// REQ-INST-005, REQ-NFR-006: status 2, nothing on standard output, and one line that ends with what to do.
#[test]
fn what_cannot_be_done_is_one_line_and_status_2() {
    let nowhere = || HostError::NotARepository {
        directory: "/home/me".to_string(),
    };
    let cases: Vec<(&[&str], HostError, &str)> = vec![
        (
            &["statuz"],
            nowhere(),
            "there is no command 'statuz'. Did you mean 'status'? Run 'gitregister help'.",
        ),
        (
            &["status", "--jsn"],
            nowhere(),
            "'status' has no option '--jsn'. Did you mean '--json'? Run 'gitregister help status'.",
        ),
        (
            &["help", "nothing"],
            nowhere(),
            "there is no command 'nothing'. Run 'gitregister help'.",
        ),
        (
            &["init", "x"],
            nowhere(),
            "'x' is one argument too many. Run 'gitregister help'.",
        ),
        (
            &["init"],
            nowhere(),
            "\"/home/me\" is not in a Git repository. Run the command inside one, or run 'git init' first.",
        ),
        (
            &["status"],
            nowhere(),
            "\"/home/me\" is not in a Git repository. Run the command inside one, or run 'git init' first.",
        ),
        (
            &["init"],
            old(),
            "Git 2.30 is too old. Install Git 2.34 or later.",
        ),
        (
            &["status"],
            old(),
            "Git 2.30 is too old. Install Git 2.34 or later.",
        ),
        (
            &["status"],
            HostError::GitNotFound,
            "git was not found. Install Git, or add it to PATH.",
        ),
        (
            &["status"],
            HostError::NoStore,
            "this repository has no register yet. Run 'gitregister init'.",
        ),
        (
            &["status"],
            HostError::Io {
                operation: "read",
                path: "/r/log".to_string(),
                kind: ErrorKind::PermissionDenied,
                code: Some(13),
            },
            "Cannot read \"/r/log\": permission denied (os error 13). Check that it is there, its permissions and the free space on its disk, then run the command again.",
        ),
        (
            &["status"],
            HostError::NotAFile {
                path: "/r/log".to_string(),
            },
            "\"/r/log\" is not a regular file. Run 'gitregister doctor' to check the register.",
        ),
    ];
    for (arguments, error, expected) in cases {
        let mut machine = fake(FakeHost::new(), Err(error.clone()));
        let ran = run_on(arguments, &mut machine);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{arguments:?}");
        assert_eq!(ran.err, format!("gitregister: {expected}\n"));
        // The same when the machine cannot be opened at all.
        if arguments.len() == 1 && arguments[0] != "statuz" {
            let ran_too = run_as::<&mut crate::machines::With<FakeHost>>(
                "gitregister",
                arguments,
                Err(error),
            );
            assert_eq!(ran_too, ran);
        }
    }
}

// REQ-INST-005: advice names the program as it was called.
#[test]
fn advice_has_the_name_that_was_used() {
    let ran = run_as(
        "git-register",
        &["status"],
        Ok(&mut fake(FakeHost::new(), Err(HostError::NoStore))),
    );
    assert!(
        ran.err.ends_with("Run 'git register init'.\n"),
        "{}",
        ran.err
    );
    let ran = run_as(
        "git-register",
        &["nope"],
        Ok(&mut fake(FakeHost::new(), Ok(layout()))),
    );
    assert!(
        ran.err.ends_with("Run 'git register help'.\n"),
        "{}",
        ran.err
    );
}

// REQ-INST-005: with `--json`, also a failure is one document, and the status and the message stay.
#[test]
fn a_failure_with_json_is_a_document_with_an_error() {
    let error = |json: &Json| json.get("error").unwrap().as_str().unwrap().to_string();
    for arguments in [["status", "--json"], ["--json", "status"]] {
        let ran = run_on(&arguments, &mut fake(FakeHost::new(), Err(old())));
        assert_eq!(ran.status, 2);
        assert_eq!(ran.err, format!("gitregister: {}\n", error(&ran.json())));
        assert_eq!(ran.json().as_object().unwrap().len(), 1);
    }
    let ran = run_on(
        &["doctor", "--json", "\u{1b}[2J"],
        &mut fake(FakeHost::new(), Ok(layout())),
    );
    assert_eq!(ran.status, 2);
    assert_eq!(
        error(&ran.json()),
        "'\u{1b}[2J' is one argument too many. Run 'gitregister help'."
    );
}

// REQ-INST-003, REQ-INST-005, ARCHITECTURE section 7.5: a check of `doctor` that fails is an answer. The status is 1, the
// checks are the document, and nothing is an error. Only arguments that are wrong are one.
#[test]
fn a_failed_check_is_an_answer_and_no_error() {
    let missing = || HostError::ProgramNotFound {
        program: "git".to_string(),
    };
    for (version, layout, check, fix) in [
        (
            printed("git version 2.50.0\n"),
            HostError::NotARepository {
                directory: "/".to_string(),
            },
            "repository",
            "change to a repository, or run 'git init'",
        ),
        (
            Err(missing()),
            HostError::GitNotFound,
            "git",
            "install Git 2.34 or later, or add it to PATH",
        ),
        (
            printed("git version 2.30.1\n"),
            old(),
            "git",
            "install Git 2.34 or later",
        ),
    ] {
        let machine = || {
            let mut host = FakeHost::new();
            host.expect(Call::run("git", &["version"], b""), version.clone());
            fake(host, Err(layout.clone()))
        };
        let ran = run_on(&["-C", "/", "doctor"], &mut machine());
        assert_eq!((ran.status, ran.err.as_str()), (1, ""), "{check}");
        assert!(ran.out.contains(&format!("fail  {check} ")), "{}", ran.out);
        assert!(ran.out.contains(&format!("\n      fix: {fix}\n")));

        let ran = run_on(&["-C", "/", "doctor", "--json"], &mut machine());
        assert_eq!((ran.status, ran.err.as_str()), (1, ""), "{check}");
        let json = ran.json();
        assert_eq!(json.as_object().unwrap().len(), 1, "{json:?}");
        let checks = json.get("checks").unwrap().as_array().unwrap();
        let text = |one: &Json, name: &str| one.get(name)?.as_str().map(str::to_string);
        let failed: Vec<_> = checks
            .iter()
            .filter(|one| text(one, "result").as_deref() == Some("fail"))
            .map(|one| (text(one, "check").unwrap(), text(one, "fix").unwrap()))
            .collect();
        assert_eq!(failed, [(check.to_string(), fix.to_string())]);
    }
    let ran = run_on(
        &["doctor", "--json", "--nope"],
        &mut fake(FakeHost::new(), Ok(layout())),
    );
    assert_eq!(ran.status, 2);
    let json = ran.json();
    assert!(json.get("error").is_some() && json.get("checks").is_none());
}

// REQ-INST-005: arguments that are refused give a document exactly when `--json` is an option among them, whichever
// argument is the wrong one.
#[test]
fn a_refusal_is_a_document_when_json_was_asked_for() {
    for (arguments, is_json) in [
        (vec!["status", "--json", "--bad"], true),
        (vec!["status", "--bad", "--json"], true),
        (vec!["nope", "--json"], true),
        (vec!["init", "--json"], true),
        (vec!["--json"], true),
        (vec!["help", "--json", "nope"], true),
        (vec!["-C", "--", "status", "--json", "--bad"], true),
        (vec!["-C", "--json", "status", "--bad"], false),
        (vec!["status", "--bad", "--", "--json"], false),
    ] {
        let ran = run_on(&arguments, &mut fake(FakeHost::new(), Ok(layout())));
        assert_eq!(ran.status, 2, "{arguments:?}");
        assert_eq!(ran.err.lines().count(), 1);
        if is_json {
            let json = ran.json();
            let error = json.get("error").and_then(Json::as_str).unwrap();
            assert_eq!(ran.err, format!("gitregister: {error}\n"));
            assert_eq!(json.as_object().unwrap().len(), 1);
        } else {
            assert_eq!(ran.out, "", "{arguments:?}");
        }
    }
}

// REQ-NFR-008: text from the arguments and from the machine is escaped.
#[test]
fn foreign_text_in_a_message_is_escaped() {
    let ran = run_on(
        &["a\u{1b}[2J\nb\u{202e}\u{9b}"],
        &mut fake(FakeHost::new(), Ok(layout())),
    );
    assert_eq!(
        ran.err,
        "gitregister: there is no command 'a\\u{1b}[2J\\u{a}b\\u{202e}\\u{9b}'. Run 'gitregister help'.\n"
    );
    let directory = "/a\u{1b}[2J\n\u{202e}".to_string();
    let error = Err(HostError::NotARepository { directory });
    let ran = run_on(&["init"], &mut fake(FakeHost::new(), error));
    assert_eq!(ran.err.lines().count(), 1);
    assert!(ran.err.contains("[2J"));
}

// REQ-NFR-008, ARCHITECTURE section 7.6: every character of the list, one after the other, as part of an unknown option
// and of a path. A person sees its number, a program gets the character, and neither output has it.
#[test]
fn every_hidden_character_is_shown_by_its_number() {
    let ranges = crate::HIDDEN
        .iter()
        .flat_map(|(first, last)| *first..=*last);
    let listed: Vec<char> = ranges.map(|code| char::from_u32(code).unwrap()).collect();
    assert_eq!(listed.len(), 219);
    // The host fills in the path as it was given.
    let nowhere = |path: &str| {
        Err::<&mut crate::machines::With<FakeHost>, _>(HostError::Io {
            operation: "change to the directory",
            path: path.to_string(),
            kind: ErrorKind::NotFound,
            code: None,
        })
    };
    for c in listed {
        let shown = format!("\\u{{{:x}}}", u32::from(c));
        let option = format!("--a{c}b");
        let path = format!("/a{c}b");
        // `run_as` looks at every character of both outputs.
        let ran = run_as("gitregister", &["status", "--json", &option], nowhere("/"));
        let expected = format!("'status' has no option '--a{shown}b'.");
        assert!(ran.err.contains(&expected), "{}", ran.err);
        assert_eq!(ran.err.lines().count(), 1);
        let error = ran
            .json()
            .get("error")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        assert!(error.contains(&option), "{error:?}");

        // A NUL cannot be in an argument of a program.
        if c == '\0' {
            continue;
        }
        let ran = run_as(
            "gitregister",
            &["-C", &path, "status", "--json"],
            nowhere(&path),
        );
        assert_eq!((ran.status, ran.err.lines().count()), (2, 1));
        assert!(
            ran.err.contains("/a") && !ran.err.trim_end().contains(c),
            "{}",
            ran.err
        );
        assert!(ran.json().get("error").is_some());
    }
}

/// A place to write to that has a fault.
struct Faulty(ErrorKind);

impl Write for Faulty {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(self.0.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(self.0.into())
    }
}

/// Takes everything and fails when it has to pass it on.
struct Late(ErrorKind);

impl Write for Late {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(self.0.into())
    }
}

fn run_into(arguments: &[&str], fixture: &Fixture, out: &mut dyn Write) -> (u8, String) {
    let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
    let start = Start {
        called: "gitregister".as_ref(),
        arguments: &arguments,
        is_terminal: false,
    };
    let mut err = Vec::new();
    let status = run(&start, |_| Ok(real(&fixture.code)), out, &mut err);
    (status, String::from_utf8(err).unwrap())
}

const EVERY: [&[&str]; 13] = [
    &[],
    &["--version"],
    &["help", "init"],
    &["init"],
    &["status"],
    &["status", "--json"],
    &["doctor"],
    &["doctor", "--json"],
    &["link", "HEAD", "my-agent:1"],
    &["unlink", "HEAD", "my-agent:1"],
    &["show", "HEAD"],
    &["show", "HEAD", "--json"],
    &["sessions"],
];

// REQ-INST-005: the reader has gone.
#[test]
fn a_closed_pipe_ends_every_command_quietly() {
    let fixture = Fixture::with_store("sha1");
    for arguments in EVERY {
        for out in [
            &mut Faulty(ErrorKind::BrokenPipe) as &mut dyn Write,
            &mut Late(ErrorKind::BrokenPipe),
        ] {
            assert_eq!(
                run_into(arguments, &fixture, out),
                (0, String::new()),
                "{arguments:?}"
            );
        }
    }
}

// REQ-INST-005: the output goes to a disk that is full.
#[test]
fn an_output_that_cannot_be_written_is_a_failure() {
    let fixture = Fixture::with_store("sha1");
    for arguments in EVERY {
        let (status, err) = run_into(arguments, &fixture, &mut Faulty(ErrorKind::StorageFull));
        assert_eq!(status, 2, "{arguments:?}");
        assert_eq!(
            err,
            "gitregister: cannot write the output: no storage space. Check the place that it goes to, and run the command again.\n"
        );
    }
}

type Variables = &'static [(&'static str, &'static str)];

// REQ-NFR-008: colour needs a terminal, no NO_COLOR and a TERM that is not dumb.
#[test]
fn colour_has_three_conditions() {
    let cases: [(bool, Variables, bool); 6] = [
        (true, &[("TERM", "xterm")], true),
        (true, &[], true),
        (false, &[("TERM", "xterm")], false),
        (true, &[("TERM", "dumb")], false),
        (true, &[("TERM", "xterm"), ("NO_COLOR", "1")], false),
        (true, &[("TERM", "xterm"), ("NO_COLOR", "")], false),
    ];
    for (is_terminal, env, expected) in cases {
        let mut host = FakeHost::new();
        for (name, value) in env {
            host.env.insert(name.to_string(), value.to_string());
        }
        host.expect(
            Call::run("git", &["version"], b""),
            printed("git version 2.50.1\n"),
        );
        let mut machine = fake(
            host,
            Err(HostError::NotARepository {
                directory: "/x".to_string(),
            }),
        );
        let arguments = [OsString::from("doctor")];
        let start = Start {
            called: "gitregister".as_ref(),
            arguments: &arguments,
            is_terminal,
        };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let status = run(&start, |_| Ok(&mut machine), &mut out, &mut err);
        assert_eq!(status, 1);
        let out = String::from_utf8(out).unwrap();
        assert_eq!(out.contains("\u{1b}[32mok\u{1b}[0m"), expected, "{env:?}");
        assert_eq!(out.contains("\u{1b}[31mfail\u{1b}[0m"), expected);
        let plain = ["\u{1b}[32m", "\u{1b}[31m", "\u{1b}[0m"]
            .iter()
            .fold(out, |out, code| out.replace(code, ""));
        assert_is_plain(&plain);
        assert!(plain.contains("ok    git"), "{plain}");
    }
}
