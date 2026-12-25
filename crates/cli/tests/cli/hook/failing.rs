//! Fail open (REQ-CAPTURE-008): whatever is wrong, the user's command succeeds, the hook prints nothing and its status is 0.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::{Command, Stdio};

use super::{
    AGENT, PROGRAM, Twins, Wired, assert_silent, call, command, git_in, input, timeless,
    write_program,
};
use crate::running::Running;
use crate::{TempDir, everything, git};

/// The arguments that Git or an agent gives to each hook, and an input that has a planted text where there is room.
fn each(code: &str) -> [(Vec<&'static str>, Vec<u8>); 5] {
    let pair = format!("{} {} PLANTED\n", "a".repeat(40), "b".repeat(40));
    [
        (vec!["post-commit"], vec![]),
        (vec!["post-rewrite", "amend"], pair.into_bytes()),
        (vec!["pre-push", "origin", "https://u:PLANTED@h/"], vec![]),
        (
            vec!["prepare-commit-msg", ".git/COMMIT_EDITMSG", "message"],
            vec![],
        ),
        (
            vec!["agent", "claude-code"],
            input("claude-code-stop.json", code),
        ),
    ]
}

/// The environment of a commit that an agent makes with `-m`, with a planted text in it.
const COMMITTING: [(&str, &str); 4] = [
    AGENT[0],
    AGENT[1],
    ("GIT_EDITOR", ":"),
    ("SECRET", "PLANTED"),
];

/// Calls every hook, and sees that each is silent.
fn call_each(code: &str, env: &[(&str, &str)]) {
    let env = [&COMMITTING[..], env].concat();
    for (args, input) in each(code) {
        call(code, &args, &env, &input);
    }
}

/// A repository with a register, `register.trailer` on and a message that waits.
fn ready() -> Wired {
    let wired = Wired::new("sha1");
    git(wired.code(), &["config", "register.trailer", "true"]);
    fs::write(
        format!("{}/.git/COMMIT_EDITMSG", wired.code()),
        "PLANTED message\n",
    )
    .unwrap();
    wired
}

/// A commit through real Git, which succeeds and prints nothing.
fn commit(code: &str) {
    let args = ["commit", "-q", "--allow-empty", "-m", "PLANTED"];
    let output = git_in(code, &args, &AGENT);
    assert_eq!((output.stdout, output.stderr), (vec![], vec![]));
}

// REQ-CAPTURE-008: `init` was not run here, or a person paused it. Neither is a failure, so nothing is noted.
#[test]
fn without_a_register_or_while_paused_nothing_happens() {
    let twins = Twins::new("sha1");
    let code = twins.wired.code();
    fs::remove_dir_all(twins.wired.at("")).unwrap();
    git(code, &["config", "register.trailer", "true"]);
    git(&twins.plain.code, &["config", "register.trailer", "true"]);
    twins.git(&["commit", "-m", "third"], &AGENT);
    fs::write(format!("{code}/.git/COMMIT_EDITMSG"), "one\n").unwrap();
    call_each(code, &[]);
    assert!(!fs::exists(twins.wired.at("")).unwrap());

    let wired = ready();
    for paused in ["a file", "a link to nothing"] {
        fs::create_dir_all(wired.at("state")).unwrap();
        match paused {
            "a file" => fs::write(wired.at("state/paused"), "").unwrap(),
            _ => symlink("/no/such/file", wired.at("state/paused")).unwrap(),
        }
        commit(wired.code());
        let before = everything(wired.code());
        call_each(wired.code(), &[]);
        assert_eq!(everything(wired.code()), before, "{paused}");
        assert_eq!(wired.events(), []);
        assert_eq!(wired.log(), [""; 0]);
        fs::remove_file(wired.at("state/paused")).unwrap();
    }
    commit(wired.code());
    assert_eq!(wired.events().len(), 1);
}

// REQ-CAPTURE-008, REQ-NFR-006
#[test]
fn a_queue_that_cannot_be_written_is_noted() {
    let wired = ready();
    let failed = [
        "hook-post-commit io os=",
        "hook-post-rewrite io os=",
        "hook-pre-push io os=",
        "hook-agent io os=",
    ];
    for how in ["not writable", "a file"] {
        let _ = fs::remove_dir_all(wired.at("events"));
        if how == "a file" {
            fs::write(wired.at("events"), "").unwrap();
        } else {
            fs::create_dir(wired.at("events")).unwrap();
            fs::set_permissions(wired.at("events"), fs::Permissions::from_mode(0o500)).unwrap();
        }
        call_each(wired.code(), &[]);
        commit(wired.code());
        let log = wired.log();
        for (line, start) in log.iter().zip(failed.iter().chain(&failed[..1])) {
            assert!(line.starts_with(start), "{line}, {how}");
        }
        assert_eq!(log.len(), 5, "{how}: {log:?}");
        fs::remove_file(wired.at("log")).unwrap();
        fs::set_permissions(wired.at("events"), fs::Permissions::from_mode(0o700)).unwrap();
    }
    // The commits themselves have the planted text in the reflog, so only the register is looked at.
    for (path, content) in everything(&wired.at("")) {
        assert!(!super::contains(&content, b"PLANTED"), "{}", path.display());
    }
}

// REQ-CAPTURE-008: a limit of 0 on the size of files stops every write, as a full disk does. The log has no room either.
#[test]
fn a_full_disk_stops_nobody() {
    let wired = ready();
    for (args, input) in each(wired.code()) {
        let script = "trap '' XFSZ; ulimit -f 0; exec \"$@\"";
        let args = [&["-c", script, "sh", PROGRAM, "hook"], &args[..]].concat();
        assert_silent(command("/bin/sh", wired.code(), &args, &COMMITTING), &input);
    }
    assert_eq!(wired.events(), []);
    let message = fs::read(format!("{}/.git/COMMIT_EDITMSG", wired.code())).unwrap();
    assert_eq!(message, b"PLANTED message\n");
    let left = fs::read_dir(wired.at("events")).unwrap().count();
    assert_eq!(left, 0);
}

// REQ-CAPTURE-008, REQ-NFR-006: a script of another version, or one that somebody wrote.
#[test]
fn a_wrong_call_is_silent_and_noted() {
    let wired = ready();
    for (args, noted) in [
        (&[][..], Some("hook input")),
        (&["PLANTED"], Some("hook input")),
        (&["post-commit "], Some("hook input")),
        (&["--json", "post-commit"], Some("hook input")),
        (&["--version"], Some("hook input")),
        (&["--PLANTED"], Some("hook input")),
        (&["post-rewrite"], Some("hook-post-rewrite input")),
        (
            &["post-rewrite", "PLANTED"],
            Some("hook-post-rewrite input"),
        ),
        (&["pre-push"], Some("hook-pre-push input")),
        (&["pre-push", "PLANTED"], Some("hook-pre-push input")),
        (
            &["prepare-commit-msg"],
            Some("hook-prepare-commit-msg input"),
        ),
        (&["prepare-commit-msg", "PLANTED"], None),
        (&["agent"], Some("hook-agent input")),
    ] {
        call(wired.code(), args, &COMMITTING, b"");
        assert_eq!(wired.events(), [], "{args:?}");
        assert_eq!(wired.log(), Vec::from_iter(noted), "{args:?}");
        let _ = fs::remove_file(wired.at("log"));
    }
    // Options before the command, and bytes that are no text.
    for script in [
        "\"$1\" --json hook post-commit",
        "\"$1\" --nope hook post-commit",
        "\"$1\" --version hook post-commit",
        "cd / && \"$1\" -C / -C \"$OLDPWD\" hook post-commit",
        "\"$1\" hook \"$(printf '\\377')\"",
        "\"$1\" hook agent \"$(printf '\\377')\"",
        "\"$1\" hook pre-push \"$(printf '\\377')\" x",
        "\"$1\" -C /no/such/directory hook post-commit",
    ] {
        let args = ["-c", script, "sh", PROGRAM];
        assert_silent(command("/bin/sh", wired.code(), &args, &[]), b"");
    }
    assert_eq!(wired.events().len(), 4);
    assert_eq!(wired.log(), ["hook input"]);
}

// REQ-INST-005: to ask for the help is the one call that prints.
#[test]
fn the_help_of_a_hook_is_printed() {
    let wired = ready();
    let mut helps = Vec::new();
    for args in [
        &["hook", "--help"][..],
        &["hook", "-h"],
        &["hook", "post-commit", "--help"],
        &["--help", "hook"],
        &["help", "hook"],
    ] {
        let output = command(PROGRAM, wired.code(), args, &[]).output().unwrap();
        assert_eq!((output.status.code(), output.stderr.len()), (Some(0), 0));
        helps.push(String::from_utf8(output.stdout).unwrap());
    }
    assert!(helps[0].starts_with("Usage: gitregister hook <name> [<arg>...]\n"));
    assert!(helps.iter().all(|help| *help == helps[0]));
    assert_eq!((wired.events(), wired.log()), (vec![], vec![]));
}

// REQ-CAPTURE-008
#[test]
fn closed_streams_stop_nobody() {
    let wired = ready();
    let old = "a".repeat(40);
    for (args, events) in [
        ("post-commit".to_string(), 1),
        ("post-rewrite amend".to_string(), 0),
        ("pre-push origin x".to_string(), 1),
        ("agent codex".to_string(), 0),
        ("nope".to_string(), 0),
    ] {
        for closed in ["<&-", ">&-", "2>&-", "<&- >&- 2>&-"] {
            let script = format!("\"$1\" hook {args} {closed}; echo $?");
            let args = ["-c", &script, "sh", PROGRAM];
            let mut command = command("/bin/sh", wired.code(), &args, &[]);
            let output = command.stdin(Stdio::null()).output().unwrap();
            assert_eq!(
                (&*output.stdout, &*output.stderr),
                (&b"0\n"[..], &b""[..]),
                "{script}"
            );
            assert_eq!(wired.take().len(), events, "{script}");
        }
    }
    // An input that cannot be read, because it is a directory.
    let script = format!("echo {old} | \"$1\" hook post-rewrite amend < .");
    let args = ["-c", &script, "sh", PROGRAM];
    let _ = fs::remove_file(wired.at("log"));
    assert_silent(command("/bin/sh", wired.code(), &args, &[]), b"");
    assert_eq!(wired.log(), ["hook-post-rewrite io"]);
}

// REQ-CAPTURE-008, ARCHITECTURE section 7.1: the next command says what is wrong with Git, the hooks say nothing.
#[test]
fn without_a_usable_git_nothing_happens() {
    let wired = ready();
    let dir = TempDir::new();
    let empty = dir.at("empty");
    call_each(wired.code(), &[("PATH", &empty)]);
    for (name, body) in [
        (
            "old",
            "echo --path-format=absolute; echo false; echo sha1; echo .git; echo .git; echo /x",
        ),
        ("failing", "echo PLANTED >&2; exit 128"),
        ("other", "echo PLANTED"),
        ("silent", "exit 0"),
        ("killed", "kill -9 $$"),
    ] {
        write_program(
            &dir.at(&format!("{name}/git")),
            &format!("#!/bin/sh\n{body}\n"),
        );
        let path = format!("{}:/usr/bin:/bin", dir.at(name));
        call_each(wired.code(), &[("PATH", &path)]);
    }
    let theirs = [("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1")];
    call_each(wired.code(), &theirs);
    let config = format!("{}/.git/config", wired.code());
    let before = fs::read(&config).unwrap();
    fs::write(&config, "[core\n").unwrap();
    call_each(wired.code(), &[]);
    fs::write(&config, before).unwrap();
    assert_eq!((wired.events(), wired.log()), (vec![], vec![]));
}

// REQ-CAPTURE-008: Git does not take the value of `register.trailer`.
#[test]
fn a_setting_that_is_no_truth_value_is_noted() {
    let wired = ready();
    git(wired.code(), &["config", "register.trailer", "PLANTED"]);
    commit(wired.code());
    assert_eq!(
        wired.log(),
        ["hook-prepare-commit-msg program-failed status=128"]
    );
    assert_eq!(wired.events().len(), 1);
    assert_eq!(
        git(wired.code(), &["log", "-1", "--format=%B"]),
        "PLANTED\n\n"
    );
}

// REQ-CAPTURE-008
#[test]
fn a_damaged_register_stops_nobody() {
    let wired = ready();
    fs::remove_file(wired.at("store.git/HEAD")).unwrap();
    commit(wired.code());
    assert_eq!(wired.events(), []);
    let expected = [
        "hook-prepare-commit-msg no-store",
        "hook-post-commit no-store",
    ];
    assert_eq!(wired.log(), expected);
}

// REQ-STORE-001, REQ-CAPTURE-008, ARCHITECTURE section 7.2: nothing is written through a link, a line in the log neither.
#[test]
fn a_link_in_the_register_is_not_followed() {
    for name in ["events", "state", "log", "store.git", ""] {
        let wired = ready();
        fs::create_dir_all(wired.at("state")).unwrap();
        fs::create_dir_all(wired.at("events")).unwrap();
        let elsewhere = wired.fixture.dir.at("elsewhere");
        let path = wired.at(name);
        let path = path.trim_end_matches('/');
        if name == "log" {
            fs::write(&elsewhere, "").unwrap();
        } else {
            fs::rename(path, &elsewhere).unwrap();
        }
        symlink(&elsewhere, path).unwrap();
        commit(wired.code());
        let before = everything(wired.fixture.dir.path().to_str().unwrap());
        call_each(wired.code(), &[]);
        let after = everything(wired.fixture.dir.path().to_str().unwrap());
        assert_eq!(after, before, "{name}");
        assert_eq!(wired.events(), [], "{name}");
    }
}

// REQ-CAPTURE-008, FORMATS section 6: a worktree at a path with a line break cannot be written into an event.
#[test]
fn a_worktree_that_cannot_be_recorded_is_noted() {
    let wired = ready();
    let linked = wired.fixture.dir.at("PLANTED\nlines");
    git(wired.code(), &["worktree", "add", "-q", &linked, "side"]);
    commit(&linked);
    let expected = [
        "hook-prepare-commit-msg repository",
        "hook-post-commit repository",
    ];
    assert_eq!(wired.log(), expected);
    assert_eq!(wired.events(), []);
    // The other worktrees are recorded.
    commit(wired.code());
    assert_eq!(wired.events().len(), 1);
}

const JOB: &str = "GITREGISTER_TEST_PANIC";

/// Not a test of its own: the body of a second process, which panics as a hook would. Without a job it does nothing.
#[test]
fn panicking() {
    if std::env::var_os(JOB).is_some() {
        register_cli::end_quietly();
        panic!("PLANTED");
    }
}

// REQ-CAPTURE-008: a mistake in this program is not a failure of the user's command.
#[test]
fn a_panic_ends_a_hook_with_success_and_without_a_word() {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child.envs([crate::support::ceiling()]);
    child.args(["--exact", "hook::failing::panicking", "--nocapture"]);
    let output = child.env(JOB, "1").output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    let out = String::from_utf8(output.stdout).unwrap();
    // The process ended inside the test, so what the test runner prints at the end is not there.
    assert!(
        out.contains("running 1 test") && !out.contains("test result"),
        "{out}"
    );
    assert_eq!(String::from_utf8(output.stderr).unwrap(), "");
}

// REQ-CAPTURE-008: hooks of two processes at once, each with an event of its own.
#[test]
fn hooks_at_the_same_time_lose_nothing() {
    let wired = Wired::new("sha1");
    let children: Vec<_> = (0..24)
        .map(|number| {
            let remote = format!("remote-{number}");
            let args = ["hook", "pre-push", &remote, "x"];
            Running::start(&mut command(PROGRAM, wired.code(), &args, &[]))
        })
        .collect();
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    let mut events = timeless(&wired.events());
    events.sort();
    events.dedup();
    assert_eq!(events.len(), 24);
    assert_eq!(wired.log(), [""; 0]);
}

// REQ-CAPTURE-008, ARCHITECTURE section 7.1: the program itself knows a hook from a command. In the same step it makes a
// panic silent and forbids Git to ask for anything; the second shows in what Git is given.
#[test]
fn the_program_knows_a_hook_from_a_command() {
    let wired = ready();
    let dir = TempDir::new();
    let asked = dir.at("asked");
    // `config` is called with the environment for the code repository. `rev-parse` gets the one of the user as it is.
    let body = format!(
        "case \"$*\" in *config*) echo \"${{GIT_TERMINAL_PROMPT-unset}}\" >> '{asked}';; esac\nPATH=\"${{PATH#*:}}\"\nexec git \"$@\""
    );
    write_program(&dir.at("bin/git"), &format!("#!/bin/sh\n{body}\n"));
    let path = format!("{}:{}", dir.at("bin"), std::env::var("PATH").unwrap());
    let env = [&COMMITTING[..], &[("PATH", path.as_str())]].concat();
    let hook = ["prepare-commit-msg", ".git/COMMIT_EDITMSG", "message"];
    call(wired.code(), &hook, &env, b"");
    assert_eq!(fs::read_to_string(&asked).unwrap(), "0\n");
    fs::remove_file(&asked).unwrap();

    // A drain too, which asks for the configuration only when there is something to do.
    let gone = crate::drain::claude("gone");
    wired.fixture.stop(1, &gone, "/no/such/file");
    drop(wired._locked);
    let drained = command(PROGRAM, &wired.fixture.code, &["drain"], &env);
    assert_silent(drained, b"");
    assert_eq!(fs::read_to_string(&asked).unwrap(), "0\n");
    fs::remove_file(&asked).unwrap();

    let redact = ["redact", "--check", ".git/COMMIT_EDITMSG"];
    let output = command(PROGRAM, &wired.fixture.code, &redact, &env).output();
    let output = output.unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read_to_string(&asked).unwrap(), "unset\n");
}

// REQ-CAPTURE-008
#[test]
fn what_runs_in_the_background_is_told_by_the_arguments() {
    for (arguments, is_one) in [
        ("hook", true),
        ("hook post-commit", true),
        ("hook nope", true),
        ("--json hook post-commit", true),
        ("-C hook hook x", true),
        ("hook pre-push origin --help", true),
        ("hook --help", false),
        ("hook post-commit -h", false),
        ("--help hook", false),
        ("help hook", false),
        ("-C hook status", false),
        ("redact hook", false),
        ("status", false),
        ("", false),
        ("drain", true),
        ("-C drain drain", true),
        ("--json drain", false),
        ("drain --help", false),
        ("-h drain", false),
        ("--version drain", false),
        ("help drain", false),
        ("-C drain status", false),
        // A person can have typed it, and is told what is wrong.
        ("drain nope", false),
    ] {
        let words = arguments.split_whitespace().map(Into::into);
        let runs = register_cli::runs_in_background(&words.collect::<Vec<_>>());
        assert_eq!(runs, is_one, "{arguments}");
    }
}
