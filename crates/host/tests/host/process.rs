//! Programs: no shell, no deadlock, no inherited environment, no endless output.

use std::fs;
use std::process::Command;

use register_host::{Host, HostError, MAX_OUTPUT_BYTES, Repo};

use crate::running::{Running, not_reaped, wait_until_gone};
use crate::support::{TempDir, ceiling, git, put_program};
use crate::{child, host, host_with, wait_until, with_repository};

/// Waits until the detached process has written `path`, and gives its lines.
fn lines_of(path: &str) -> Vec<String> {
    let text = || fs::read_to_string(path).unwrap_or_default();
    wait_until(path, || text().ends_with("end\n"));
    text().lines().map(str::to_string).collect()
}

// REQ-STORE-007
#[test]
fn large_input_and_large_output_at_once_do_not_block() {
    let input: Vec<u8> = (0..64 * 1024 * 1024)
        .map(|at: u32| at.to_le_bytes()[1])
        .collect();
    let output = host("/").run("cat", &[], &input).unwrap();
    assert_eq!(output.status, 0);
    assert!(output.stdout == input);
}

// REQ-NFR-008
#[test]
fn errors_are_read_but_kept_only_in_part_and_unread_input_is_no_failure() {
    let script = "yes | head -c 1000000 >&2; echo done; exit 3";
    let input = vec![0; 1_000_000];
    let output = host("/").run("/bin/sh", &["-c", script], &input).unwrap();
    assert_eq!(output.status, 3);
    assert_eq!(output.stdout, b"done\n");
    assert_eq!(output.stderr.len(), 64 * 1024);
}

// REQ-NFR-008: `yes` never ends by itself, so a child that is left running would keep this test.
#[test]
fn a_program_that_writes_too_much_is_ended() {
    let (program, limit) = ("yes".to_string(), MAX_OUTPUT_BYTES);
    let error = host("/").run("yes", &[], b"").unwrap_err();
    assert_eq!(error, HostError::OutputTooLarge { program, limit });

    // Also one that would go on after nobody reads any more.
    let dir = TempDir::new();
    let script = "trap '' PIPE; echo $$ > pid; yes 2>/dev/null; sleep 30; echo > waited";
    let mut host = host(dir.path());
    assert!(host.run("/bin/sh", &["-c", script], b"").is_err());
    assert!(!fs::exists(dir.at("waited")).unwrap(), "it came to its end");
    let pid = fs::read_to_string(dir.at("pid")).unwrap();
    let check = "kill -s 0 \"$0\" 2>/dev/null";
    let alive = host
        .run("/bin/sh", &["-c", check, pid.trim_end()], b"")
        .unwrap();
    assert_ne!(alive.status, 0, "it is still there");
}

// REQ-CAPTURE-008: Git gives some hooks their data on standard input, and a push reads on after them.
#[test]
fn a_program_without_input_does_not_take_the_input_of_this_process() {
    child::kill(child::start("input", ""));
}

// REQ-NFR-008: values from outside are arguments, never commands.
#[test]
fn arguments_are_not_read_by_a_shell() {
    let dir = TempDir::new();
    let odd = "$(touch made); `touch made` * \"'\n";
    let output = host(dir.path()).run("printf", &["%s", odd], b"").unwrap();
    assert_eq!(output.stdout, odd.as_bytes());
    assert!(!fs::exists(dir.at("made")).unwrap());
}

// REQ-NFR-008
#[test]
fn a_program_that_gives_no_answer_is_an_error() {
    let mut host = host("/");
    let program = "no-such-program".to_string();
    let error = host.run(&program, &[], b"").unwrap_err();
    assert_eq!(error, HostError::ProgramNotFound { program });
    let error = host.run("/bin/sh", &["-c", "kill -9 $$"], b"").unwrap_err();
    let program = "/bin/sh".to_string();
    assert_eq!(error, HostError::Killed { program, signal: 9 });
    assert!(host.run("", &[], b"").is_err());
    assert!(host.run("printf", &["a\0b"], b"").is_err());
}

// REQ-SYNC-009, REQ-NFR-009, REQ-INST-005: Git ends like this when the program that it talks to at a remote ends early. That is
// a failure with words, which a program that it leaves behind can still be writing. Any other signal gives no answer.
#[test]
fn a_program_that_lost_its_reader_has_failed_and_was_not_killed() {
    let mut host = host("/");
    // A shell cannot take back that a signal is ignored when it starts, as SIGINT is below a job in the background of a shell.
    // So `env` says what each signal does.
    let shell = ["--default-signal", "/bin/sh", "-c"];
    let mut run =
        |script: &str, input: &[u8]| host.run("env", &[&shell[..], &[script]].concat(), input);
    let unread = vec![0; 1_000_000];
    for (script, input, printed, said) in [
        ("echo why >&2; kill -PIPE $$", &b""[..], "", "why\n"),
        (
            "echo a; echo why >&2; kill -PIPE $$",
            &unread,
            "a\n",
            "why\n",
        ),
        (
            "(sleep 0.2; echo late >&2) >/dev/null & kill -PIPE $$",
            b"",
            "",
            "late\n",
        ),
        ("kill -PIPE $$", b"", "", ""),
    ] {
        let output = run(script, input).unwrap();
        assert_eq!(output.status, 141, "{script}");
        assert_eq!(output.stdout, printed.as_bytes(), "{script}");
        assert_eq!(output.stderr, said.as_bytes(), "{script}");
    }
    for (name, signal) in [("TERM", 15), ("INT", 2), ("KILL", 9)] {
        let script = format!("echo why >&2; kill -{name} $$");
        let program = "env".to_string();
        let error = run(&script, b"").unwrap_err();
        assert_eq!(error, HostError::Killed { program, signal });
    }
}

// REQ-STORE-004, REQ-PRIV-001: a helper such as `gh` runs Git itself.
#[test]
fn another_program_gets_the_given_environment_without_the_repository() {
    let given = [
        ("GIT_DIR", "/x"),
        ("GIT_INDEX_FILE", "/x"),
        ("GH_HOST", "h"),
    ];
    let output = host_with("/", &given).run("env", &[], b"").unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let mut names: Vec<&str> = text
        .lines()
        .filter_map(|line| line.split('=').next())
        .collect();
    // Programs of Nix on macOS are given this one by the system.
    names.retain(|name| *name != "__CF_USER_TEXT_ENCODING");
    names.sort_unstable();
    let expected = [
        "GH_HOST",
        // Every process of a test has it.
        "GIT_CEILING_DIRECTORIES",
        "GIT_CONFIG_NOSYSTEM",
        "GIT_NO_LAZY_FETCH",
        "GIT_NO_REPLACE_OBJECTS",
        "HOME",
        "PATH",
    ];
    assert_eq!(names, expected);
}

// REQ-CAPTURE-009: the hook goes on while the background process works.
#[test]
fn a_detached_process_has_no_streams_and_a_group_of_its_own() {
    let dir = TempDir::new();
    // It is told to go on when the call is over. If the call waited for it, it would give up and say so.
    let script = "n=0; while [ ! -e go ] && [ $n -lt 1000 ]; do sleep 0.02; n=$((n + 1)); done
        [ -e go ] || echo waited for > out
        null=; for fd in 0 1 2; do [ /dev/fd/$fd -ef /dev/null ] && null=\"$null $fd\"; done
        echo $null >> out
        { kill -s 0 -- -$$ || kill -s 0 -$$; } && echo leader >> out # busybox: without the `--`
        pwd >> out; echo \"$1\" >> out; echo end >> out";
    let mut host = host(dir.path());
    host.spawn_detached(&["-c", script, "sh", "an argument; $x"])
        .unwrap();
    fs::write(dir.at("go"), "").unwrap();
    let here = dir.path().to_str().unwrap();
    let expected = ["0 1 2", "leader", here, "an argument; $x", "end"];
    assert_eq!(lines_of(&dir.at("out")), expected);
}

// REQ-STORE-003: `git --git-dir=… --work-tree=… commit` names a repository that the directory does not.
#[test]
fn a_detached_process_finds_the_same_repository() {
    let (dir, code) = with_repository();
    let bare = dir.at("bare");
    git(&code, &["clone", "-q", "--bare", ".", &bare]);
    let show = "git rev-parse --path-format=absolute --git-dir > \"$0\"
        git rev-parse --show-toplevel >> \"$0\" 2>&1
        echo \"${GIT_INDEX_FILE-unset} $GIT_NO_LAZY_FETCH\" >> \"$0\"; echo end >> \"$0\"";
    let git_dir = format!("{code}/.git");
    let index = format!("{git_dir}/index");
    let hook = [
        ("GIT_DIR", git_dir.as_str()),
        ("GIT_WORK_TREE", &code),
        ("GIT_INDEX_FILE", &index),
    ];
    let mut elsewhere = host_with(dir.path(), &hook);
    elsewhere.discover().unwrap();
    elsewhere
        .spawn_detached(&["-c", show, &dir.at("one")])
        .unwrap();
    assert_eq!(
        lines_of(&dir.at("one")),
        [&git_dir, &code, "unset 1", "end"]
    );

    let mut in_bare = host(&bare);
    in_bare.discover().unwrap();
    in_bare
        .spawn_detached(&["-c", show, &dir.at("two")])
        .unwrap();
    assert_eq!(lines_of(&dir.at("two"))[0], bare);
    assert!(in_bare.git(Repo::Code, &["rev-parse"], b"").is_ok());
}

// Not about the product. Linux does not start a program that any process has open for writing. Each thread here starts what
// was just written for it, while the others start programs too, whose children have every file that is open here until they
// run.
#[test]
fn a_program_that_was_just_put_can_be_started() {
    let dir = TempDir::new();
    std::thread::scope(|scope| {
        for thread in 0..8 {
            let dir = &dir;
            scope.spawn(move || {
                for round in 0..40 {
                    let program = dir.at(&format!("{thread}/{round}"));
                    put_program(&program, "#!/bin/sh\nexit 7\n", 0o755);
                    let status = Command::new(&program).envs([ceiling()]).status();
                    let status = status.unwrap_or_else(|why| panic!("round {round}: {why}"));
                    assert_eq!(status.code(), Some(7), "round {round}");
                }
            });
        }
    });
}

// Not about the product. A process that has ended is there until its parent takes its status. A test that waits for its end
// says so.
#[test]
fn a_process_that_only_waits_for_its_parent_is_named() {
    let mut child = Running::start(
        Command::new("/bin/sh")
            .envs([ceiling()])
            .args(["-c", "exit 0"]),
    );
    let number = child.id().to_string();
    let group = format!("-{number}");
    let is_linux = cfg!(target_os = "linux");
    if is_linux {
        wait_until("its end", || !not_reaped(&[&number]).is_empty());
    }
    for name in [&number, &group] {
        let words = not_reaped(&[name]);
        let says = format!("process {number} has ended and is a zombie");
        assert_eq!(words.contains(&says), is_linux, "{words}");
        let parent = format!("its parent, process {},", std::process::id());
        assert_eq!(words.contains(&parent), is_linux, "{words}");
    }
    assert_eq!(not_reaped(&[std::process::id().to_string()]), "");
    child.wait().unwrap();
    assert_eq!(not_reaped(&[&number, &group]), "");
    wait_until_gone("the process", "0", &[number, group]);
}
