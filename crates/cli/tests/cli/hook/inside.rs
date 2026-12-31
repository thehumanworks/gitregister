//! The hooks against a machine in memory, for what the real one does not show: names that are taken, a disk that is full
//! while the log has room, what is looked at, and what is started.

use std::cell::Cell;
use std::fs;
use std::io::{self, Read, repeat};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use register_core::event::{self, Body, Parsed, Phase};
use register_host::fake::{Call, FakeHost};
use register_host::{GitVersion, Host, Mode, RealHost, Repo};

use super::{AGENT, input, write_program};
use crate::machines::{With, Writes, fake, layout, printed};
use crate::support::plain_env;
use crate::{Fixture, run_on};

/// A machine at a fixed time with a register, on which Claude Code commits.
fn machine(writes: Writes) -> With<FakeHost> {
    let mut host = FakeHost::new();
    host.now = 1_800_000_000_123_456_789;
    host.write_file_atomic(
        "/code/.git/register/store.git/HEAD",
        b"ref: refs/heads/main\n",
    )
    .unwrap();
    let env = AGENT.into_iter().chain([("GIT_EDITOR", ":")]);
    host.env = env
        .map(|(name, value)| (name.into(), value.into()))
        .collect();
    With {
        writes,
        ..fake(host, Ok(layout()))
    }
}

fn run(machine: &mut With<FakeHost>, arguments: &[&str]) {
    if arguments.first() == Some(&"pre-push") && machine.host.missing() == 0 {
        let ask = [
            "config",
            "--get-regexp",
            "-z",
            r"^(register\..*\.(commits|auto)|remote\..*)$",
        ];
        machine
            .host
            .expect(Call::git(Repo::Code, &ask, b""), printed(""));
    }
    let ran = run_on(&[&["hook"], arguments].concat(), machine);
    assert_eq!(
        (ran.status, &*ran.out, &*ran.err),
        (0, "", ""),
        "{arguments:?}"
    );
}

/// The name of the event with this number, of this process and this time.
fn name(number: u32) -> String {
    let process = std::process::id();
    format!("/code/.git/register/events/01800000000123456789-{process:010}-{number:06}")
}

fn log(machine: &With<FakeHost>) -> &str {
    let log = machine.host.file("/code/.git/register/log");
    std::str::from_utf8(log.unwrap_or_default()).unwrap()
}

// REQ-CAPTURE-009: at most sixteen names are tried, and no file of another process is replaced.
#[test]
fn a_name_that_is_taken_is_passed_over() {
    for (taken, is_written) in [(0, true), (1, true), (15, true), (16, false)] {
        let mut machine = machine(Writes::Kept);
        for number in 0..taken {
            machine
                .host
                .write_file_atomic(&name(number), b"theirs")
                .unwrap();
        }
        run(&mut machine, &["pre-push", "origin", "x"]);
        for number in 0..taken {
            assert_eq!(machine.host.file(&name(number)), Some(&b"theirs"[..]));
        }
        assert_eq!(
            machine.host.file(&name(taken)).is_some(),
            is_written,
            "{taken}"
        );
        let expected = if is_written {
            ""
        } else {
            "1800000000 hook-pre-push io\n"
        };
        assert_eq!(log(&machine), expected);
    }
}

// REQ-CAPTURE-008, REQ-NFR-006: one line for each failure, and nothing is started for an event that is not there.
#[test]
fn a_full_disk_is_noted() {
    let pairs = format!("{} {}\n", "a".repeat(40), "b".repeat(40)).repeat(600);
    for (arguments, given) in [
        (vec!["post-commit"], vec![]),
        (vec!["post-rewrite", "rebase"], pairs.into_bytes()),
        (vec!["pre-push", "origin", "x"], vec![]),
        (
            vec!["agent", "claude-code"],
            input("claude-code-stop.json", "/code"),
        ),
    ] {
        let mut machine = machine(Writes::Full);
        machine.input = Box::new(io::Cursor::new(given));
        run(&mut machine, &arguments);
        let expected = format!("1800000000 hook-{} io os=28\n", arguments[0]);
        assert_eq!(log(&machine), expected);
        assert_eq!(machine.host.spawned.len(), 0);
    }
}

// REQ-CAPTURE-009, REQ-NFR-004: the drain is started when there is work for it, and once.
#[test]
fn the_drain_is_started_once_for_what_waits() {
    let pairs = format!("{} {}\n", "a".repeat(40), "b".repeat(40)).repeat(600);
    let told = |name: &str| input(name, "/code");
    for (arguments, given, is_started) in [
        (vec!["post-commit"], vec![], true),
        (vec!["post-rewrite", "rebase"], pairs.into_bytes(), true),
        (vec!["post-rewrite", "rebase"], vec![], false),
        (vec!["pre-push", "origin", "x"], vec![], false),
        (
            vec!["agent", "claude-code"],
            told("claude-code-session-start.json"),
            false,
        ),
        (
            vec!["agent", "claude-code"],
            told("claude-code-stop.json"),
            true,
        ),
        (
            vec!["agent", "claude-code"],
            told("claude-code-subagent-stop.json"),
            true,
        ),
        (
            vec!["agent", "claude-code"],
            told("claude-code-session-end.json"),
            true,
        ),
        (vec!["nope"], vec![], false),
    ] {
        let mut machine = machine(Writes::Kept);
        machine.input = Box::new(io::Cursor::new(given));
        run(&mut machine, &arguments);
        let expected: &[Vec<String>] = if is_started {
            &[vec!["drain".into()]]
        } else {
            &[]
        };
        assert_eq!(machine.host.spawned, expected, "{arguments:?}");
        // Nothing is listed and no file is read, also when a line goes to the log.
        for call in &machine.calls {
            let is_look = ["list", "visit", "read", "resolve", "try_lock"];
            assert!(!is_look.iter().any(|look| call.starts_with(look)), "{call}");
        }
        assert!(machine.calls.len() < 40, "{:?}", machine.calls);
    }
}

/// Check the complete publication seen by another drain even before this hook can start its own.
fn group(bytes: &[u8], paths: &[&str], at: u64) {
    let Parsed::Known(event) = event::parse(bytes).unwrap() else {
        panic!("unknown event")
    };
    let Body::Session(session) = event.body() else {
        panic!("{event:?}")
    };
    assert_eq!(
        session.session.as_str(),
        "antigravity:5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5"
    );
    assert_eq!(session.phase, Phase::Stop);
    assert_eq!(session.at.seconds(), at);
    assert!(!session.is_outside);
    let given: Vec<_> = session.directories().map(|path| path.as_str()).collect();
    assert_eq!(given, paths);
}

// REQ-PRIV-004, REQ-CAPTURE-009, D107. Even a running drain sees all the directories at once.
// model: Workspaces.OnlyWholeEvents
#[test]
fn the_drain_is_started_after_the_events_of_all_paths() {
    let given = String::from_utf8(input("antigravity-stop.json", "/code")).unwrap();
    let paths = "[\"/code\",\"/code/private\",\"/code/other\"]";
    let mut machine = machine(Writes::Kept);
    machine.host.env.clear();
    let given = given.replace("[\"/code\"]", paths);
    machine.input = Box::new(io::Cursor::new(given.into_bytes()));
    run(&mut machine, &["agent", "antigravity"]);
    let calls = machine.calls.iter();
    let calls = calls.filter(|call| call.starts_with("create") || call.starts_with("start"));
    let calls: Vec<&String> = calls.collect();
    let names = name(0);
    group(
        machine.host.file(&names).unwrap(),
        &["/code", "/code/other", "/code/private"],
        1_800_000_000,
    );
    let expected = [format!("create {names}"), "start [\"drain\"]".to_string()];
    assert_eq!(calls, expected.iter().collect::<Vec<_>>());
}

// REQ-CAPTURE-009, FORMATS section 6: what one call of a hook says has one time, in the names and in the events.
#[test]
fn the_events_of_one_call_have_one_time() {
    let given = String::from_utf8(input("antigravity-stop.json", "/code")).unwrap();
    let given = given.replace("[\"/code\"]", "[\"/code\",\"/code/a\",\"/code/b\"]");
    let mut machine = machine(Writes::Kept);
    machine.host.env.clear();
    machine.ticks.0 = 1;
    machine.input = Box::new(io::Cursor::new(given.into_bytes()));
    run(&mut machine, &["agent", "antigravity"]);
    let created = machine.calls.iter().find(|call| call.starts_with("create"));
    let paths: Vec<&str> = created.unwrap().split(' ').skip(1).collect();
    assert_eq!(paths.len(), 1);
    for path in paths {
        let name = path.rsplit_once('/').unwrap().1;
        let text = std::str::from_utf8(machine.host.file(path).unwrap()).unwrap();
        let second = name[..20].parse::<u64>().unwrap() / 1_000_000_000;
        assert!(text.contains(&format!("\"at\":{second},")), "{path} {text}");
        assert_eq!(second, 1_800_000_001);
        group(text.as_bytes(), &["/code", "/code/a", "/code/b"], second);
    }
}

// REQ-CAPTURE-009, D107. A collision moves the whole group to the first free name, exactly once.
#[test]
fn an_event_whose_name_is_taken_gets_another() {
    for taken in [vec![1], vec![0, 1, 2], vec![0, 3]] {
        let given = String::from_utf8(input("antigravity-stop.json", "/code")).unwrap();
        let given = given.replace("[\"/code\"]", "[\"/code\",\"/code/a\",\"/code/b\"]");
        let mut machine = machine(Writes::Kept);
        machine.host.env.clear();
        for number in &taken {
            let path = name(*number);
            machine.host.write_file_atomic(&path, b"taken").unwrap();
        }
        machine.input = Box::new(io::Cursor::new(given.into_bytes()));
        run(&mut machine, &["agent", "antigravity"]);
        let files = (0..16).filter_map(|number| machine.host.file(&name(number)));
        let texts = files.map(|bytes| std::str::from_utf8(bytes).unwrap());
        let (old, new): (Vec<_>, Vec<_>) = texts.partition(|text| *text == "taken");
        assert_eq!((old.len(), new.len()), (taken.len(), 1), "{taken:?}");
        for number in &taken {
            assert_eq!(machine.host.file(&name(*number)).unwrap(), b"taken");
        }
        let free = (0..16).find(|n| !taken.contains(n)).unwrap();
        let bytes = machine.host.file(&name(free)).unwrap();
        assert_eq!(new[0].as_bytes(), bytes);
        group(bytes, &["/code", "/code/a", "/code/b"], 1_800_000_000);
        assert_eq!((machine.host.spawned.len(), log(&machine)), (1, ""));
    }
}

// REQ-LINK-005: the message is read, and nothing else is.
#[test]
fn the_trailer_reads_the_message_and_one_setting() {
    let mut machine = machine(Writes::Never);
    let ask = ["config", "--get", "--type=bool", "register.trailer"];
    machine
        .host
        .expect(Call::git(Repo::Code, &ask, b""), printed("true\n"));
    // It has the trailer already, so nothing is written.
    let message = format!("one\n\nAgent-Session: claude-code:{}\n", super::SESSION);
    let file = "/code/.git/COMMIT_EDITMSG";
    machine
        .host
        .write_file_atomic(file, message.as_bytes())
        .unwrap();
    run(
        &mut machine,
        &["prepare-commit-msg", ".git/COMMIT_EDITMSG", "message"],
    );
    let reads = machine.calls.iter().filter(|call| call.starts_with("read"));
    assert_eq!(reads.collect::<Vec<_>>(), [&format!("read {file}")]);
    assert_eq!(
        (machine.host.missing(), machine.host.unexpected()),
        (0, &[][..])
    );
}

/// Gives the lines of a rebase one after another, and counts what was taken.
struct Lines {
    left: usize,
    taken: Arc<AtomicUsize>,
}

const LINE: usize = 82;

impl Read for Lines {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let lines = (to.len() / LINE).min(self.left);
        assert!(to.len() >= LINE);
        let line = format!("{} {}\n", "a".repeat(40), "b".repeat(40));
        to[..lines * LINE].copy_from_slice(line.repeat(lines).as_bytes());
        self.left -= lines;
        self.taken.fetch_add(lines, Ordering::Relaxed);
        Ok(lines * LINE)
    }
}

// REQ-CAPTURE-009: the pairs of one event are held at once, however many come.
#[test]
fn pairs_are_not_kept_in_memory() {
    let taken = Arc::new(AtomicUsize::new(0));
    let mut machine = machine(Writes::Kept);
    machine.input = Box::new(Lines {
        left: 20_000,
        taken: taken.clone(),
    });
    // A queue that is a file stops the hook at the first event, so the counter says how much was read for that one.
    machine
        .host
        .write_file_atomic("/code/.git/register/events", b"")
        .unwrap();
    run(&mut machine, &["post-rewrite", "rebase"]);
    let taken = taken.load(Ordering::Relaxed);
    assert!((256..=512).contains(&taken), "{taken}");
    assert_eq!(log(&machine), "1800000000 hook-post-rewrite io\n");

    // A line without an end is passed over and not kept.
    let mut machine = self::machine(Writes::Kept);
    machine.input = Box::new(repeat(b'x').take(256 << 20));
    run(&mut machine, &["post-rewrite", "rebase"]);
    assert_eq!(log(&machine), "1800000000 hook-post-rewrite input\n");
}

// REQ-CAPTURE-009, ARCHITECTURE section 7.1: the child is this program with the argument `drain`, for the repository of the
// hook, whatever the environment and the working directory of the hook were.
#[test]
fn the_drain_works_on_the_repository_of_the_hook() {
    let fixture = Fixture::with_store("sha1");
    let code = &fixture.code;
    let other = Fixture::with_store("sha256");
    let git_dir = format!("{}/.git", other.code);
    let said = fixture.dir.at("said");
    let program = fixture.dir.at("program");
    let body = format!(
        "#!/bin/sh\necho \"$* $GIT_DIR $GIT_WORK_TREE $GIT_INDEX_FILE $GIT_TERMINAL_PROMPT\" > '{said}.new'\nmv '{said}.new' '{said}'\n"
    );
    write_program(&program, &body);
    for (cwd, env, arguments, given) in [
        (
            code.as_str(),
            vec![("GIT_INDEX_FILE", ".git/index")],
            vec!["hook", "post-commit"],
            vec![],
        ),
        (
            "/",
            vec![],
            vec!["hook", "agent", "claude-code"],
            input("claude-code-stop.json", code),
        ),
        // What the agent was started with names another repository.
        (
            "/",
            vec![("GIT_DIR", &*git_dir), ("GIT_WORK_TREE", &*other.code)],
            vec!["hook", "agent", "claude-code"],
            input("claude-code-stop.json", code),
        ),
    ] {
        let mut all = plain_env(Path::new("/dev/null"));
        all.extend(env.iter().map(|(name, value)| (name.into(), value.into())));
        let host = RealHost::new(cwd.into(), all, (&program).into(), Mode::Background);
        let mut machine = With {
            host,
            layout: Ok(layout()),
            calls: Vec::new(),
            given: Vec::new(),
            refused: String::new(),
            not_utf8: String::new(),
            without_locks: false,
            meanwhile: None,
            before_write: None,
            before_call: None,
            instead: Vec::new(),
            buffers: Vec::new(),
            most_messages: usize::MAX,
            too_large: None,
            broken: None,
            garbled: None,
            writes: Writes::Kept,
            input: Box::new(io::Cursor::new(given)),
            ticks: (0, Cell::new(0)),
        };
        let place = {
            let directory = if cwd == "/" {
                Some(code.as_str())
            } else {
                None
            };
            machine.host.discover_for_hook(directory, true).unwrap()
        };
        machine.layout = Ok(place.layout);
        let ran = run_on(&arguments, &mut machine);
        assert_eq!(ran.status, 0);
        let start = std::time::Instant::now();
        while !fs::exists(&said).unwrap() {
            assert!(start.elapsed().as_secs() < 120, "the drain was not started");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let expected = format!("drain {code}/.git {code}  0\n");
        assert_eq!(fs::read_to_string(&said).unwrap(), expected);
        fs::remove_file(&said).unwrap();
    }
}

// REQ-CAPTURE-009, REQ-LINK-005 (DECISIONS D39): this machine fails a test that writes and waits for the disk.
#[test]
fn a_hook_does_not_wait_for_the_disk() {
    let mut machine = machine(Writes::Kept);
    run(&mut machine, &["post-commit"]);
    assert!(machine.calls.contains(&format!("create {}", name(0))));

    let ask = ["config", "--get", "--type=bool", "register.trailer"];
    let call = Call::git(Repo::Code, &ask, b"");
    machine.host.expect(call, printed("true\n"));
    let file = "/code/.git/COMMIT_EDITMSG";
    machine.host.write_file_atomic(file, b"one\n").unwrap();
    run(&mut machine, &["prepare-commit-msg", file, "message"]);
    assert!(machine.calls.contains(&format!("replace {file}")));
    let expected = format!("one\n\nAgent-Session: claude-code:{}\n", super::SESSION);
    assert_eq!(machine.host.file(file), Some(expected.as_bytes()));
}

// REQ-CAPTURE-008: a hook is told the oldest supported version, whichever Git there is. So with any other version it does,
// asks and writes the same.
#[test]
fn nothing_depends_on_the_version_of_git() {
    let pairs = format!("{} {}\n", "a".repeat(40), "b".repeat(40));
    let stop = input("claude-code-stop.json", "/code");
    let file = "/code/.git/COMMIT_EDITMSG";
    let versions = [(0, 0), (2, 34), (2, 45), (2, 50), (99, 0)];
    for (arguments, given) in [
        (vec!["post-commit"], vec![]),
        (vec!["post-rewrite", "amend"], pairs.into_bytes()),
        (vec!["pre-push", "origin", "x"], vec![]),
        (vec!["prepare-commit-msg", file, "message"], vec![]),
        (vec!["agent", "claude-code"], stop),
        (vec!["nope"], vec![]),
    ] {
        let outcomes = versions.map(|(major, minor)| {
            let mut machine = machine(Writes::Kept);
            machine.layout.as_mut().unwrap().git_version = GitVersion { major, minor };
            machine.input = Box::new(io::Cursor::new(given.clone()));
            machine.host.write_file_atomic(file, b"one\n").unwrap();
            let ask = ["config", "--get", "--type=bool", "register.trailer"];
            let call = Call::git(Repo::Code, &ask, b"");
            if arguments[0] == "prepare-commit-msg" {
                machine.host.expect(call, printed("true\n"));
            }
            run(&mut machine, &arguments);
            let files = [file, &name(0), "/code/.git/register/log"];
            let files = files.map(|file| machine.host.file(file).map(<[u8]>::to_vec));
            (machine.calls, files, machine.host.spawned)
        });
        assert!(
            outcomes.iter().all(|outcome| *outcome == outcomes[0]),
            "{arguments:?}"
        );
        // Something happened, or there was nothing to compare.
        let (_, [message, event, log], _) = &outcomes[0];
        let has_trailer = message.as_deref() != Some(b"one\n");
        assert!(
            has_trailer || event.is_some() || log.is_some(),
            "{arguments:?}"
        );
    }
}

// REQ-CAPTURE-008, REQ-SYNC-006: a hook under a Git that gitregister started ends at once: no file, no Git, no drain.
#[test]
fn a_hook_of_our_own_git_does_nothing() {
    let pairs = format!("{} {}\n", "a".repeat(40), "b".repeat(40));
    let file = "/code/.git/COMMIT_EDITMSG";
    for (arguments, given) in [
        (vec!["post-commit"], vec![]),
        (vec!["post-rewrite", "amend"], pairs.into_bytes()),
        (vec!["pre-push", "origin", "x"], vec![]),
        (vec!["prepare-commit-msg", file, "message"], vec![]),
        (
            vec!["agent", "claude-code"],
            input("claude-code-stop.json", "/code"),
        ),
        (vec!["nope"], vec![]),
        (vec![], vec![]),
    ] {
        for value in ["1", ""] {
            let mut machine = machine(Writes::Kept);
            let own = ("GITREGISTER_OWN_GIT".into(), value.into());
            machine.host.env.extend([own]);
            machine.input = Box::new(io::Cursor::new(given.clone()));
            machine.host.write_file_atomic(file, b"one\n").unwrap();
            run(&mut machine, &arguments);
            assert_eq!(machine.host.file(file), Some(&b"one\n"[..]));
            assert_eq!(machine.host.file(&name(0)), None, "{arguments:?}");
            assert_eq!(log(&machine), "", "{arguments:?}");
            assert_eq!(machine.host.spawned.len(), 0, "{arguments:?}");
        }
    }
}

// REQ-SYNC-008, REQ-PRIV-001
// model: Sharing.EveryPushIsFollowedEverywhere
// model: Sharing.AWaitingPushIsShownEverywhere
#[test]
fn only_one_process_follows_a_push_to_the_commits_remote() {
    for enabled in [None, Some("false"), Some("true")] {
        let mut machine = machine(Writes::Kept);
        let mut config = "remote.origin.url\nPLANTED\0remote.mirror.url\nPLANTED\0remote.off.url\nPLANTED\0register.mirror.commits\norigin\0register.off.commits\nelsewhere\0register.off.auto\ntrue\0".to_string();
        if let Some(value) = enabled {
            config.push_str(&format!(
                "register.mirror.auto\n{value}\0register.origin.auto\n{value}\0"
            ));
        }
        for target in ["origin", "mirror"] {
            let ask = [
                "config",
                "--get-regexp",
                "-z",
                r"^(register\..*\.(commits|auto)|remote\..*)$",
            ];
            machine
                .host
                .expect(Call::git(Repo::Code, &ask, b""), printed(&config));
            run(&mut machine, &["pre-push", target, "PLANTED"]);
            assert!(machine.host.unexpected().is_empty());
            assert_eq!(machine.host.missing(), 0);
            assert_eq!(
                machine.host.spawned.len(),
                usize::from(enabled == Some("true"))
            );
            if let Some(args) = machine.host.spawned.first() {
                assert_eq!(args, &["sync", "--after-push", "origin"]);
            }
            let events =
                [0, 1].map(|n| std::str::from_utf8(machine.host.file(&name(n)).unwrap()).unwrap());
            for (event, remote) in events.into_iter().zip(["mirror", "origin"]) {
                assert!(
                    event.contains(&format!("\"remote\":\"{remote}\"")),
                    "{event}"
                );
                assert!(!event.contains("PLANTED"));
            }
            assert_eq!(machine.host.file(&name(2)), None);
        }
    }
}

// REQ-SYNC-008, REQ-PRIV-001. Neither a URL nor a ref belongs on the worker's command line.
#[test]
fn the_push_carries_only_its_own_bounded_proposals() {
    let old = "0".repeat(40);
    let id = "1f".repeat(20);
    let line = format!("HEAD {id} refs/heads/main {old}\n");
    let expected = "21496fe868687a7a4bb404167853b92e25cefd7e42369681074f99d188f7a067";
    for (given, usable) in [
        (line.clone(), true),
        (format!("{line}bad\n"), false),
        (format!("{line}{}", "a".repeat(100_000)), false),
        (String::new(), false),
    ] {
        let mut machine = machine(Writes::Kept);
        machine.input = Box::new(io::Cursor::new(given));
        let ask = [
            "config",
            "--get-regexp",
            "-z",
            r"^(register\..*\.(commits|auto)|remote\..*)$",
        ];
        let config = "remote.origin.url\n../code.git\0remote.notes.url\n../notes.git\0register.notes.commits\norigin\0register.notes.auto\ntrue\0";
        machine
            .host
            .expect(Call::git(Repo::Code, &ask, b""), printed(config));
        run(&mut machine, &["pre-push", "origin", "../code.git"]);
        let mut command = vec!["sync", "--after-push", "origin"];
        if usable {
            command.extend(["--updates", expected]);
        }
        assert_eq!(machine.host.spawned, [command]);
        for i in 0..2 {
            let bytes = machine.host.file(&name(i)).unwrap();
            let text = std::str::from_utf8(bytes).unwrap();
            assert_eq!(text.contains(expected), usable);
            for secret in ["../code.git", "refs/heads/main", &id] {
                assert!(!text.contains(secret));
            }
        }
        assert!(machine.host.unexpected().is_empty());
    }
}
