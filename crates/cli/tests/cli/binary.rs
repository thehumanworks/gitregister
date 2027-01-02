//! The built program itself: its names, `-C`, closed streams, a disk without space, and `git register`.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use register_host::{Host, Look, Mode, RealHost};

use crate::import::{EXAMPLE, word};
use crate::support::{plain_env, put_program};
use crate::{Fixture, Footprint, TempDir, assert_is_plain, git};

pub const PROGRAM: &str = env!("CARGO_BIN_EXE_gitregister");

/// Runs a shell script in which `$1` is the program, in the repository of a fixture or anywhere.
pub fn shell(script: &str, cwd: &str, path: &str) -> Output {
    let output = Command::new("/bin/sh")
        .args(["-c", script, "sh", PROGRAM])
        .current_dir(cwd)
        .env_clear()
        .envs([crate::support::ceiling()])
        .env("PATH", path)
        .env("HOME", crate::home_of(cwd))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("MANPATH", "/dev/null")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_is_plain(&String::from_utf8_lossy(&output.stdout));
    assert_is_plain(&String::from_utf8_lossy(&output.stderr));
    output
}

pub fn path() -> String {
    std::env::var("PATH").unwrap()
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

const EVERY: [&str; 18] = [
    "",
    "--help",
    "--version",
    "help status",
    "init",
    "status",
    "status --json",
    "doctor",
    "doctor --json",
    "link HEAD my-agent:1",
    "show HEAD",
    "sessions",
    "redact --check file",
    "redact --check --json file",
    "verify",
    "verify --full --json",
    "repair",
    "repair --nothing-running --json",
];

// REQ-INST-005: a reader that has gone, and a standard output that was never open.
#[test]
fn a_closed_output_ends_every_command_quietly() {
    let fixture = Fixture::with_store("sha1");
    for arguments in EVERY {
        let closed = format!("\"$1\" {arguments} >&-; echo $? >&2");
        let gone = format!("{{ sleep 0.05; \"$1\" {arguments}; echo $? >&2; }} | :");
        for script in [closed, gone] {
            let output = shell(&script, &fixture.code, &path());
            assert_eq!(text(&output.stderr), "0\n", "{script}");
        }
    }
}

// REQ-INST-005
#[test]
fn a_closed_error_output_leaves_the_status() {
    let dir = TempDir::new();
    for arguments in ["nope", "status", "init"] {
        let script = format!("\"$1\" {arguments} 2>&-; echo $?");
        let output = shell(&script, dir.path().to_str().unwrap(), &path());
        assert_eq!(text(&output.stdout), "2\n", "{arguments}");
    }
}

// REQ-INST-005, REQ-STORE-001: no space for the store. A limit of 0 on the size of files stops every write, those of
// Git too, as a full disk does.
#[test]
fn init_on_a_disk_without_space_fails_and_leaves_no_store() {
    let fixture = Fixture::new("sha1");
    let before = Footprint::of(&fixture.code);
    let script = "trap '' XFSZ; ulimit -f 0; \"$1\" init";
    let output = shell(script, &fixture.code, &path());
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let err = text(&output.stderr);
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(
        err.starts_with("gitregister: ") && err.contains("space"),
        "{err}"
    );
    assert_eq!(Footprint::of(&fixture.code), before);
    let left: Vec<_> = std::fs::read_dir(fixture.register()).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
    // With space again it works.
    assert_eq!(fixture.run(&["init"]).status, 0);

    // `status` and `doctor` write nothing, so they do not notice.
    let expected = fixture.run(&["status"]).out;
    let output = shell(&script.replace("init", "status"), &fixture.code, &path());
    assert_eq!(
        (output.status.code(), text(&output.stdout)),
        (Some(0), &*expected)
    );
    let output = shell(&script.replace("init", "doctor"), &fixture.code, &path());
    assert_eq!(output.status.code(), Some(0));
}

// REQ-INST-005: as if started in another directory, as Git's own option.
#[test]
fn the_directory_option_works_as_that_of_git() {
    let fixture = Fixture::with_store("sha1");
    let here = shell("\"$1\" status", &fixture.code, &path());
    let outside = fixture.dir.path().to_str().unwrap();
    for arguments in [
        "-C code status",
        "status -C code",
        "-C code -C sub status",
        "-C code -C '' status",
        "-C \"$PWD/code\" status",
    ] {
        let there = shell(&format!("\"$1\" {arguments}"), outside, &path());
        assert_eq!(there.stdout, here.stdout, "{arguments}");
    }
    let output = shell("\"$1\" -C 'no\nne' status", outside, &path());
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        text(&output.stderr),
        "gitregister: Cannot change to the directory \"no\\nne\": entity not found (os error 2). Check that it is there, its permissions and the free space on its disk, then run the command again.\n"
    );
    // Bytes that are not UTF-8 are passed to the system as they are, so the message is about the directory.
    let output = shell("\"$1\" -C \"$(printf 'x\\377')\" status", outside, &path());
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output.stderr).contains("Cannot change to the directory"));
}

// REQ-INST-005, REQ-STORE-003: under both names, and through Git, also in a hook where Git names the repository.
#[test]
fn it_works_under_both_names_and_through_git() {
    let fixture = Fixture::with_store("sha1");
    let bin = TempDir::new();
    symlink(PROGRAM, bin.at("git-register")).unwrap();
    symlink(PROGRAM, bin.at("gitregister")).unwrap();
    let path = format!("{}:{}", bin.path().display(), path());
    let run = |script: &str| {
        let output = shell(script, &fixture.code, &path);
        assert!(
            output.status.success(),
            "{script}: {}",
            text(&output.stderr)
        );
        text(&output.stdout).to_string()
    };
    let list = run("git-register --help");
    assert!(list.contains("Usage: git register "));
    assert_eq!(
        run("gitregister --help"),
        list.replace("git register ", "gitregister ")
    );
    for script in ["git register", "git register -h", "git register help"] {
        assert_eq!(run(script), list, "{script}");
    }
    assert_eq!(
        run("git register help init"),
        run("git-register init --help")
    );
    assert_eq!(run("git register status"), run("gitregister status"));
    assert_eq!(run("git register --version"), run("gitregister --version"));
    let doctor = run("git register doctor");
    assert!(
        doctor.contains("'git register' runs this version"),
        "{doctor}"
    );
    let elsewhere = format!(
        "cd / && GIT_DIR='{}/.git' git-register status",
        fixture.code
    );
    assert_eq!(run(&elsewhere), run("git-register status"));
}

// REQ-INST-005: how it is today. Git does not start us for `git register --help`: it looks for the manual page
// `git-register`, which there is none of. When a page is installed, this test is the one to change.
#[test]
fn git_answers_its_own_help_option_without_us() {
    let fixture = Fixture::with_store("sha1");
    let bin = TempDir::new();
    symlink(PROGRAM, bin.at("git-register")).unwrap();
    // The manual of the machine can say anything, also nothing with success, so this one stands in its place.
    let man = "#!/bin/sh\necho \"asked for $*\"\nexit 16\n";
    put_program(bin.at("man"), man, 0o755);
    let path = format!("{}:{}", bin.path().display(), path());
    let output = shell("git register --help", &fixture.code, &path);
    assert!(!output.status.success());
    assert_eq!(text(&output.stdout), "asked for git-register\n");
    // The messages that point at the help therefore name `help <command>`.
    let output = shell("git register statsu", &fixture.code, &path);
    assert!(text(&output.stderr).ends_with("Run 'git register help'.\n"));
}

// REQ-STORE-001, REQ-STORE-004: the three commands in a row, as a user types them. Of the repository `init` adds the four
// files of the hooks, and nothing else is ever changed.
#[test]
fn the_commands_leave_the_repository_alone() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::new(format);
        let mut before = Footprint::of(&fixture.code);
        let output = shell("\"$1\" init", &fixture.code, &path());
        assert_eq!(output.status.code(), Some(0));
        let after = Footprint::of(&fixture.code);
        let mut added = after.files.clone();
        added.retain(|path, _| !before.files.contains_key(path));
        assert_eq!(added.len(), 4, "{:?}", added.keys());
        assert!(
            added
                .keys()
                .all(|path| path.parent().unwrap().ends_with(".git/hooks"))
        );
        before.files.extend(added);
        assert_eq!(after, before);
        for arguments in ["init", "status", "doctor", "status --json", "doctor --json"] {
            let output = shell(&format!("\"$1\" {arguments}"), &fixture.code, &path());
            assert_eq!(output.status.code(), Some(0), "{arguments}");
            assert_eq!(Footprint::of(&fixture.code), before, "{arguments}");
        }
        assert_eq!(git(fixture.store(), &["for-each-ref"]), "");
    }
}

// REQ-CAPTURE-005: a relative path is one from the directory that `-C` names, and the state file has the absolute one,
// so that the same file is known again from anywhere.
#[test]
fn a_relative_path_is_known_again_from_anywhere() {
    let fixture = Fixture::with_store("sha1");
    fixture.put(EXAMPLE);
    let import = |script: &str| {
        let output = shell(script, &fixture.code, &path());
        assert_eq!(text(&output.stderr), "", "{script}");
        text(&output.stdout).to_string()
    };
    assert_eq!(
        word(&import("\"$1\" -C sub import ../../run.jsonl")),
        "captured"
    );
    let state = std::fs::read(fixture.state_file()).unwrap();
    let absolute = format!("\"path\":\"{}\"", fixture.transcript());
    assert!(text(&state).contains(&absolute), "{}", text(&state));
    for script in [
        "\"$1\" import ../run.jsonl",
        "cd sub && \"$1\" import ../../run.jsonl",
        "cd .. && \"$1\" -C code import ../run.jsonl",
    ] {
        assert_eq!(word(&import(script)), "unchanged", "{script}");
    }
    assert_eq!(std::fs::read(fixture.state_file()).unwrap(), state);
    // Also by its name alone.
    let copy = "cd sub && cp -p ../../run.jsonl run.jsonl && \"$1\" import run.jsonl";
    for script in [copy, "cd sub && \"$1\" import run.jsonl"] {
        assert_eq!(word(&import(script)), "unchanged");
    }
    assert_eq!(word(&import("\"$1\" import ../run.jsonl")), "unchanged");
    // With other rules only the path tells that it is the same file.
    fixture.configure("register.redact.literal", "issue");
    assert!(import("\"$1\" import ../run.jsonl").contains("replaces"));
}

// REQ-CAPTURE-008, REQ-CAPTURE-007: the program looks at paths for another process of its own, which finds the same as when it
// looks itself. It says first that it is ready, because no other program that is started in its place says that.
#[test]
fn the_program_looks_at_paths_for_itself() {
    let dir = TempDir::new();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let at = |name: &str| format!("{}/{name}", root.display());
    let names = ["plain", "two\nlines", "back\\n\\", "gr\u{fc}n", " space "];
    for name in names {
        std::fs::write(at(name), "").unwrap();
    }
    symlink("two\nlines", at("link")).unwrap();
    symlink("no\n\\thing", at("broken")).unwrap();
    std::fs::write(root.join(OsStr::from_bytes(b"\xff")), "").unwrap();
    symlink(OsStr::from_bytes(b"\xff"), at("odd")).unwrap();
    let mut paths = names.map(at).to_vec();
    paths.extend(["link", "broken", "odd", "none", "plain/x"].map(at));
    paths.extend(["/".to_string(), String::new()]);
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    let mut looks = [PROGRAM, "/bin/sh"].map(|program| {
        let env = plain_env(Path::new("/dev/null"));
        let mut host = RealHost::new("/".into(), env, program.into(), Mode::Background);
        host.look_each(&paths)
    });
    let itself = std::mem::take(&mut looks[1]);
    assert_eq!(looks[0], itself);
    assert_eq!(itself[..5], names.map(|name| Look::At(at(name))));
    assert_eq!(
        itself[5..7],
        [Look::At(at("two\nlines")), Look::Link("no\n\\thing".into())]
    );

    let script = "printf '/\\n/none/x\\n' | \"$1\" look-at-paths";
    let output = shell(script, "/", &path());
    assert_eq!(text(&output.stdout), "gitregister looks 1\n@/\n-\n");
    assert_eq!((output.status.code(), text(&output.stderr)), (Some(0), ""));
    // It is nothing that a person is told of, and with anything behind it no such word.
    let output = shell("\"$1\" look-at-paths x; echo $?", "/", &path());
    assert_eq!(text(&output.stdout), "2\n");
}
