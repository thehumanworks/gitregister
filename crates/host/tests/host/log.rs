//! The log is bounded and cannot hold text that was read from somewhere.

use register_core::drain::{About, Kind as Of, LogLine, Operation};
use register_core::ids::{CommitId, SessionId};
use register_host::fake::FakeHost;
use register_host::log::{Entry, Id, Kind, MAX_LOG_BYTES, write};
use register_host::{GitVersion, Host, HostError, Layout, ObjectFormat, Repo};

use crate::{host, with_repository};

fn layout() -> Layout {
    Layout {
        common_dir: "/code/.git".to_string(),
        git_dir: "/code/.git".to_string(),
        worktree: Some("/code".to_string()),
        is_bare: false,
        object_format: ObjectFormat::Sha1,
        git_version: GitVersion {
            major: 2,
            minor: 56,
        },
    }
}

/// A machine with the directory of the register, which a line needs.
fn fake() -> FakeHost {
    let mut host = FakeHost::new();
    host.create_dir("/code/.git/register").unwrap();
    host
}

// REQ-NFR-006
#[test]
fn a_line_has_the_time_the_names_the_numbers_and_the_ids() {
    let mut host = fake();
    host.now = 1_766_000_000_999_999_999;
    let id = "a".repeat(40);
    let entry = Entry::new("drain", Kind::ProgramFailed)
        .with_number("status", 128)
        .with_id(Id::Commit(CommitId::new(&id).unwrap()));
    write(&mut host, &layout(), &entry).unwrap();
    write(&mut host, &layout(), &Entry::new("two\nwords", Kind::Io)).unwrap();
    let expected = format!(
        "1766000000 drain program-failed status=128 commit={id}\n1766000000 two-words io\n"
    );
    assert_eq!(
        host.file("/code/.git/register/log"),
        Some(expected.as_bytes())
    );
}

// REQ-NFR-006, REQ-CAPTURE-008: a line of the drain has the form of every other, with the numbers that say something.
#[test]
fn a_line_of_the_drain_has_the_form_of_the_log() {
    let id = "ab".repeat(32);
    let session = About::Session(SessionId::new(&id).unwrap());
    let commit = About::Commit(CommitId::new(&id[..40]).unwrap());
    let line = |operation, kind, about| LogLine {
        operation,
        kind,
        about,
        events: 0,
        tries: 0,
        left_out: 0,
    };
    let failed = LogLine {
        events: 2,
        tries: 3,
        ..line(Operation::Capture, Of::OtherSession, Some(session))
    };
    let left_out = LogLine {
        left_out: 7,
        ..line(Operation::Queue, Of::LeftOut, None)
    };
    let commit = line(Operation::Link, Of::Git, Some(commit));
    let outside = line(Operation::Capture, Of::Outside, None);
    let parts = line(Operation::Capture, Of::Parts, None);
    let begun = line(Operation::Capture, Of::Begun, None);
    for (line, expected) in [
        (
            failed,
            format!("drain-capture other-session events=2 tries=3 session={id}"),
        ),
        (left_out, "drain-queue left-out left-out=7".to_string()),
        (outside, "drain-capture outside".to_string()),
        (parts, "drain-capture parts".to_string()),
        (begun, "drain-capture begun".to_string()),
        (commit, format!("drain-link git commit={}", &id[..40])),
    ] {
        let mut host = fake();
        write(&mut host, &layout(), &Entry::of_drain(&line)).unwrap();
        let written = String::from_utf8(host.file("/code/.git/register/log").unwrap().to_vec());
        assert_eq!(written.unwrap(), format!("0 {expected}\n"));
    }
}

// REQ-NFR-006: paths and programs can be private too.
#[test]
fn of_an_error_only_its_kind_and_its_number_are_logged() {
    let secret = || "secret".to_string();
    let io = HostError::Io {
        operation: "read",
        path: secret(),
        kind: std::io::ErrorKind::PermissionDenied,
        code: Some(13),
    };
    for (error, expected) in [
        (io, "io os=13"),
        (HostError::GitNotFound, "git"),
        (
            HostError::NotARepository {
                directory: secret(),
            },
            "repository",
        ),
        (
            HostError::NotTrusted {
                directory: secret(),
            },
            "repository",
        ),
        (
            HostError::UnsupportedPath {
                directory: secret(),
            },
            "repository",
        ),
        (HostError::NoStore, "no-store"),
        (
            HostError::NotReading {
                command: "push".to_string(),
            },
            "program-failed",
        ),
        (
            HostError::ProgramNotFound { program: secret() },
            "program-not-found",
        ),
        (
            HostError::GitFailed {
                operation: "init",
                status: 128,
            },
            "program-failed status=128",
        ),
        (
            HostError::Killed {
                program: secret(),
                signal: 9,
            },
            "killed signal=9",
        ),
        (
            HostError::FileTooLarge {
                path: secret(),
                limit: 5,
            },
            "too-large",
        ),
        (HostError::NotAFile { path: secret() }, "io"),
    ] {
        let mut host = fake();
        write(&mut host, &layout(), &Entry::of("hook", &error)).unwrap();
        let line = String::from_utf8(host.file("/code/.git/register/log").unwrap().to_vec());
        assert_eq!(line.unwrap(), format!("0 hook {expected}\n"));
    }
}

// REQ-NFR-006, REQ-NFR-008: two files, each within its bound, and the newest line is always there.
#[test]
fn a_full_log_becomes_the_older_one_of_two() {
    let (_dir, code) = with_repository();
    let mut host = host(&code);
    let layout = host.discover().unwrap();
    let register = layout.register();
    let at = |name: &str| format!("{register}/{name}");
    // A failure where there is no register, or no longer one, makes none (REQ-INST-004).
    let none = write(&mut host, &layout, &Entry::new("none", Kind::Io));
    assert_eq!(none, Err(HostError::NoStore));
    assert!(!std::fs::exists(&register).unwrap());
    assert_eq!(host.ensure_store(), Ok(true));
    write(&mut host, &layout, &Entry::new("first", Kind::Io)).unwrap();

    let line = host.read_file(&at("log"), 99).unwrap();
    let full = usize::try_from(MAX_LOG_BYTES).unwrap();
    host.write_file_atomic(&at("log"), &vec![b'x'; full - line.len()])
        .unwrap();
    write(&mut host, &layout, &Entry::new("fits.", Kind::Io)).unwrap();
    assert_eq!(host.read_file(&at("log"), u64::MAX).unwrap().len(), full);
    assert!(host.read_file(&at("log.1"), 0).unwrap_err().is_not_found());

    host.write_file_atomic(&at("log.1"), b"oldest").unwrap();
    write(&mut host, &layout, &Entry::new("next.", Kind::Io)).unwrap();
    assert_eq!(host.read_file(&at("log.1"), u64::MAX).unwrap().len(), full);
    let newest = String::from_utf8(host.read_file(&at("log"), 99).unwrap()).unwrap();
    assert!(newest.ends_with(" next- io\n"), "{newest}");

    let names: Vec<String> = host
        .list_dir(&register)
        .unwrap()
        .entries
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["log", "log.1", "store.git"]);
    // A log is not a store.
    std::fs::remove_dir_all(layout.store()).unwrap();
    assert_eq!(
        host.git(Repo::Store, &["rev-parse"], b""),
        Err(HostError::NoStore)
    );
    assert_eq!(host.ensure_store(), Ok(true));
}

// REQ-NFR-006
#[test]
fn a_wrong_input_is_a_line_and_nothing_of_the_input() {
    let mut host = fake();
    host.now = 1_766_000_000_000_000_000;
    let entry = Entry::new("hook-agent", Kind::Input);
    write(&mut host, &layout(), &entry).unwrap();
    write(&mut host, &layout(), &entry).unwrap();
    let line = "1766000000 hook-agent input\n";
    let expected = line.repeat(2);
    assert_eq!(
        host.file("/code/.git/register/log"),
        Some(expected.as_bytes())
    );
}
