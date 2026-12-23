//! Programs: no shell, no deadlock, no inherited environment, no endless output.

use std::fs;
use std::time::{Duration, Instant};

use register_host::{Host, HostError, MAX_OUTPUT_BYTES, Repo};

use crate::support::{TempDir, git};
use crate::{child, host, host_with, with_repository};

/// Waits until the detached process has written `path`, and gives its lines.
fn lines_of(path: &str) -> Vec<String> {
    let start = Instant::now();
    loop {
        if let Ok(text) = fs::read_to_string(path)
            && text.ends_with("end\n")
        {
            return text.lines().map(str::to_string).collect();
        }
        assert!(start.elapsed() < Duration::from_secs(10), "{path}");
        std::thread::sleep(Duration::from_millis(5));
    }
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
    let script = "trap '' PIPE; echo $$ > pid; yes 2>/dev/null; exec sleep 30";
    let mut host = host(dir.path());
    let start = Instant::now();
    assert!(host.run("/bin/sh", &["-c", script], b"").is_err());
    assert!(start.elapsed() < Duration::from_secs(20));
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
    let script = "sleep 0.3
        null=; for fd in 0 1 2; do [ /dev/fd/$fd -ef /dev/null ] && null=\"$null $fd\"; done
        echo $null > out
        kill -s 0 -- -$$ && echo leader >> out
        pwd >> out; echo \"$1\" >> out; echo end >> out";
    let start = Instant::now();
    let mut host = host(dir.path());
    host.spawn_detached(&["-c", script, "sh", "an argument; $x"])
        .unwrap();
    assert!(
        start.elapsed() < Duration::from_millis(250),
        "it was waited for"
    );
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
