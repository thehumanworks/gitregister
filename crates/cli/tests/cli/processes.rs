//! How many processes of Git a query starts, whatever it reads (REQ-NFR-005). The Git on the path of the recording host
//! writes down each start, so what a command asks of a reader that is kept open is not counted.

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use register_core::hashed::Hashed;
use register_core::ids::SessionKey;
use register_core::plan::{Snapshot, Transcript};
use register_core::record::{Manifest, Record, SessionBody, SessionParts, TranscriptInfo};
use register_host::{Applied, Layout, Limits, Locked, Mode, RealHost, Store};
use register_kernel::sha256::hex_digest;

use crate::binary::PROGRAM;
use crate::disturbed::Disturbed;
use crate::drain::commits::{link as linked_by, made};
use crate::drain::{CLAUDE, CLAUDE_ID, claude};
use crate::held::Held;
use crate::make::{adding, entry, link, redacted, session};
use crate::recorded::linked;
use crate::running::{Running, wait_until_gone};
use crate::support::{plain_env, put_program};
use crate::{Fixture, git, make, real, run_on};

/// The variable that names a second `git` program. Every count is made with that one too.
const OLD_GIT: &str = "GITREGISTER_TEST_OLD_GIT";

/// The Git on the path, and the oldest one that is supported.
pub fn gits() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap();
    let git = std::env::split_paths(&path).map(|dir| dir.join("git"));
    let git = git.into_iter().find(|git| git.is_file()).unwrap();
    let old = std::env::var_os(OLD_GIT).expect("GITREGISTER_TEST_OLD_GIT is not set");
    vec![git, PathBuf::from(old)]
}

/// A machine whose Git writes down each start in a file.
pub struct Counted {
    path: String,
    log: String,
    pub code: String,
    home: String,
}

impl Counted {
    pub fn new(fixture: &Fixture, git: &std::path::Path) -> Counted {
        Counted::with(fixture, git, "")
    }

    /// The same with something that each Git does first.
    fn with(fixture: &Fixture, git: &std::path::Path, first: &str) -> Counted {
        let bin = fixture.dir.at("counted");
        let log = fixture.dir.at("started");
        let script = format!(
            "#!/bin/sh\necho \"$$ $*\" >> '{log}'\n{first}\nexec '{}' \"$@\"\n",
            git.display()
        );
        put_program(format!("{bin}/git"), script, 0o755);
        Counted {
            path: format!("{bin}:{}", std::env::var("PATH").unwrap()),
            log,
            code: fixture.code.clone(),
            home: fixture.dir.at("home"),
        }
    }

    pub fn host(&self) -> RealHost {
        let mut env = plain_env(std::path::Path::new(&self.home));
        env.retain(|(name, _)| name != "PATH");
        env.push(("PATH".into(), (&self.path).into()));
        let code = self.code.as_str().into();
        RealHost::new(code, env, "/bin/sh".into(), Mode::Foreground)
    }

    /// The commands that a command of the program starts, each without the options that all commands on the store have.
    pub fn run(&self, arguments: &[&str]) -> Vec<String> {
        let _ = fs::remove_file(&self.log);
        let mut machine = Disturbed::on(self.host());
        machine.drains = arguments == ["drain"];
        let ran = run_on(arguments, &mut machine);
        assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
        let started = fs::read_to_string(&self.log).unwrap();
        let started = started.lines().filter_map(|line| line.split_once(' '));
        started.map(|(_, line)| short(line)).collect()
    }

    /// The numbers of the processes whose command lines have this word.
    fn numbers(&self, word: &str) -> Vec<String> {
        let started = fs::read_to_string(&self.log).unwrap_or_default();
        let started = started.lines().filter_map(|line| line.split_once(' '));
        let of_word = started.filter(|(_, line)| line.split(' ').any(|one| one == word));
        of_word.map(|(number, _)| number.to_string()).collect()
    }
}

/// What is left of a command line for a person: the subcommand and its options.
fn short(line: &str) -> String {
    let words: Vec<&str> = line.split(' ').collect();
    let is_setting = |at: &usize| words[*at] == "-c" || (*at > 0 && words[*at - 1] == "-c");
    let words =
        (0..words.len()).filter(|at| !is_setting(at) && !words[*at].starts_with("--git-dir"));
    let line: Vec<&str> = words.map(|at| line.split(' ').nth(at).unwrap()).collect();
    line.join(" ")
}

/// The first word of each command.
fn names(commands: &[String]) -> Vec<&str> {
    let first = commands.iter().map(|line| line.split(' ').next().unwrap());
    first.collect()
}

/// A register with this many sessions, whose transcripts are here, and what else a test adds.
fn stored(sessions: u64, more: Vec<Record>) -> (Fixture, Layout) {
    let fixture = Fixture::with_store("sha1");
    let texts: Vec<Hashed> = (0..sessions)
        .map(|number| redacted(&transcript_of(number)))
        .collect();
    let manifests: Vec<_> = (0..sessions)
        .zip(&texts)
        .map(|(number, text)| manifest(&session(number), number, text.as_bytes()))
        .collect();
    let mut records: Vec<Record> = manifests.iter().map(entry).collect();
    records.extend(more);
    let mut plan = adding(None, records);
    for ((number, text), manifest) in (0..).zip(&texts).zip(manifests) {
        let transcript = Transcript::Hashed(text);
        let snapshot = Snapshot {
            manifest,
            transcript,
        };
        plan.replace_session(&session(number), None, vec![snapshot])
            .unwrap();
    }
    let layout = fixture.layout();
    let mut host = real(&fixture.code);
    let applied =
        Store::new(&mut host, &layout, Limits::default()).apply(&plan, Locked::Unsupported);
    assert!(matches!(applied, Ok(Applied::Done(_))));
    (fixture, layout)
}

/// The manifest of a transcript that this version can read.
fn manifest(of: &SessionKey, seconds: u64, transcript: &[u8]) -> Manifest {
    let like = make::manifest(of, seconds, transcript);
    let body = like.body();
    let stated = TranscriptInfo::new(
        transcript.len() as u64,
        "generic-jsonl",
        &hex_digest(transcript),
    );
    let body = SessionBody::new(SessionParts {
        session: of.clone(),
        parent: None,
        provider: body.provider().clone(),
        started: None,
        ended: body.ended(),
        stats: body.stats().clone(),
        transcript: stated.unwrap(),
        replaces: vec![],
        scope: body.scope(),
    });
    Manifest::new(body.unwrap(), None).unwrap()
}

fn transcript_of(number: u64) -> String {
    format!(
        "{{\"gitregister\":\"transcript\",\"v\":1,\"provider\":\"codex\",\"session\":\"{number}\"}}\n{{\"kind\":\"prompt\",\"text\":\"prompt {number}\"}}\n"
    )
}

/// Asserts that a command starts the same processes for each of these registers, and these ones.
#[track_caller]
fn same(name: &str, arguments: &[&str], registers: &[&Fixture], expected: &[&str]) {
    for git in gits() {
        let mut counts = Vec::new();
        for fixture in registers {
            let started = Counted::new(fixture, &git).run(arguments);
            println!(
                "{name}: {} processes\n  {}",
                started.len(),
                started.join("\n  ")
            );
            counts.push(started);
        }
        let first = names(&counts[0]);
        for other in &counts {
            assert_eq!(names(other), first, "{name}: {other:#?}");
        }
        // The Git of the old one asks more: whether a clone is partial, and in two readers for sizes and content.
        let is_old = git != gits()[0];
        if !is_old {
            assert_eq!(first, expected, "{name}: {:#?}", counts[0]);
        } else {
            assert!(
                first.len() <= expected.len() + 2,
                "{name}: {:#?}",
                counts[0]
            );
        }
    }
}

/// What every command starts with: the version of Git, and where the repository is.
const FOUND: [&str; 2] = ["version", "rev-parse"];

fn after_found<'a>(more: &[&'a str]) -> Vec<&'a str> {
    FOUND.iter().chain(more).copied().collect()
}

// REQ-NFR-005, REQ-QUERY-001
#[test]
fn show_of_a_commit_starts_the_same_for_any_number_of_sessions() {
    let of = |count: u64| {
        let (fixture, _) = stored(count, Vec::new());
        let head = fixture.id("HEAD");
        let links = (0..count)
            .map(|number| linked(&head, session(number).as_str(), &["tool-commit"], None));
        fixture.add(links.collect());
        fixture
    };
    let registers = [of(1), of(5), of(100)];
    let expected = after_found(&["rev-list", "for-each-ref", "ls-tree", "cat-file"]);
    same(
        "show HEAD",
        &["show", "HEAD"],
        &registers.each_ref(),
        &expected,
    );
}

// REQ-NFR-005, REQ-QUERY-001
#[test]
fn show_of_a_range_starts_the_same_for_any_number_of_commits() {
    let of = |count: usize| {
        let (fixture, _) = stored(count as u64, Vec::new());
        fixture.commits("long", 101);
        let ids = git(&fixture.code, &["rev-list", "long"]);
        let links = ids
            .lines()
            .take(count)
            .zip(0..)
            .map(|(id, number)| linked(id, session(number).as_str(), &["tool-commit"], None));
        fixture.add(links.collect());
        fixture
    };
    // Whether it is a commit, the ends of the range and that they are commits, the IDs, how large they are, what they say, is
    // it shallow.
    let expected = after_found(&[
        "rev-parse",
        "rev-parse",
        "cat-file",
        "rev-list",
        "cat-file",
        "rev-list",
        "rev-parse",
        "for-each-ref",
        "ls-tree",
        "cat-file",
    ]);
    let fixture = of(50);
    for range in ["long~1..long", "long~50..long"] {
        same(range, &["show", range], &[&fixture], &expected);
    }
}

/// What `log` asks about commits: the ends of the range and that they are commits, is it shallow, the IDs, how large the
/// commits are, what they say.
const WALK: [&str; 6] = [
    "rev-parse",
    "cat-file",
    "rev-parse",
    "rev-list",
    "cat-file",
    "rev-list",
];

// REQ-NFR-005, REQ-NFR-008: how large the messages are is one question for 1,000 commits, and short ones are read together.
#[test]
fn a_thousand_commits_are_measured_by_one_question() {
    let fixture = Fixture::with_store("sha1");
    fixture.commits("long", 1_000);
    let expected = after_found(&[&WALK[..], &["for-each-ref"]].concat());
    for count in ["1", "1000"] {
        same("log", &["log", "-n", count, "long"], &[&fixture], &expected);
    }
}

// REQ-NFR-005, REQ-QUERY-002: a commit costs no process. What the document says of the sessions beside their number takes
// one reading Git more.
#[test]
fn the_log_starts_the_same_for_any_number_of_commits() {
    let of = |count: usize| {
        let (fixture, _) = stored(count as u64, Vec::new());
        fixture.commits("long", 100);
        let ids = git(&fixture.code, &["rev-list", "long"]);
        let ids = ids.lines().take(count).zip(0..);
        let links =
            ids.map(|(id, number)| linked(id, session(number).as_str(), &["tool-commit"], None));
        fixture.add(links.collect());
        fixture
    };
    let registers = [of(1), of(50)];
    let walk = WALK;
    let text = after_found(&[&walk[..], &["for-each-ref", "cat-file"]].concat());
    let json = after_found(&[&walk[..], &["for-each-ref", "ls-tree", "cat-file"]].concat());
    for (arguments, expected) in [
        (&["log", "long"][..], &text),
        (&["log", "long", "--agent-only"], &text),
        (&["log", "long", "--json"], &json),
    ] {
        same("log", arguments, &registers.each_ref(), expected);
    }
}

// REQ-NFR-005, REQ-QUERY-005
#[test]
fn the_list_of_sessions_starts_the_same_for_any_number() {
    let of = |count: u64| {
        let head = |number| link(number, number, 0);
        stored(count, (0..count).map(head).collect()).0
    };
    let registers = [of(1), of(100)];
    let expected = after_found(&["for-each-ref", "cat-file", "ls-tree"]);
    same("sessions", &["sessions"], &registers.each_ref(), &expected);
}

// REQ-NFR-005, REQ-QUERY-005
#[test]
fn a_transcript_starts_the_same_for_any_register() {
    let of = |count: u64| {
        let (fixture, layout) = stored(count, vec![link(1, 0, 0), link(2, 0, 0)]);
        // More captures of the same session, whose transcripts are all looked at.
        let mut host = real(&fixture.code);
        let mut store = Store::new(&mut host, &layout, Limits::default());
        let manifests = store.read_session(&session(0)).unwrap().unwrap();
        let first = manifests.snapshots()[0].clone();
        let texts: Vec<Hashed> = (1..count.min(20))
            .map(|number| redacted(&(transcript_of(0) + &"\n".repeat(number as usize))))
            .collect();
        let new: Vec<Snapshot<'_>> = texts
            .iter()
            .zip(1000..)
            .map(|(text, seconds)| Snapshot {
                manifest: manifest(&session(0), seconds, text.as_bytes()),
                transcript: Transcript::Hashed(text),
            })
            .collect();
        if !new.is_empty() {
            let records = new.iter().map(|one| entry(&one.manifest)).collect();
            let head = store.ledger_head().unwrap();
            let mut plan = adding(head, records);
            let all = [vec![manifests.kept(&first).unwrap()], new].concat();
            let old = Some(manifests.commit().clone());
            plan.replace_session(&session(0), old, all).unwrap();
            let applied = store.apply(&plan, Locked::Unsupported);
            assert!(matches!(applied, Ok(Applied::Done(_))));
        }
        fixture
    };
    let registers = [of(1), of(100)];
    let expected = after_found(&[
        "for-each-ref",
        "cat-file",
        "ls-tree",
        "for-each-ref",
        "ls-tree",
    ]);
    let key = session(0);
    let arguments = ["transcript", key.as_str()];
    same("transcript", &arguments, &registers.each_ref(), &expected);
}

// REQ-NFR-005, REQ-LINK-009
#[test]
fn a_link_and_a_withdrawal_start_the_same_for_any_register() {
    let of = |count: u64| stored(1, (0..count).map(|number| link(number, 0, 0)).collect()).0;
    let registers = [of(1), of(100)];
    let writes = [
        "rev-list",
        "for-each-ref",
        "cat-file",
        "for-each-ref",
        "fast-import",
        "diff-tree",
        "update-ref",
    ];
    let expected = after_found(&writes);
    for wish in ["link", "unlink"] {
        // The old Git comes second, and has another session to speak of.
        for git in gits() {
            let key = if git == gits()[0] {
                "codex:0"
            } else {
                "codex:1"
            };
            let mut counts = Vec::new();
            for fixture in &registers {
                let started = Counted::new(fixture, &git).run(&[wish, "HEAD", key]);
                println!(
                    "{wish}: {} processes\n  {}",
                    started.len(),
                    started.join("\n  ")
                );
                counts.push(started);
            }
            assert_eq!(names(&counts[0]), names(&counts[1]), "{counts:#?}");
            if git == gits()[0] {
                assert_eq!(names(&counts[0]), expected, "{:#?}", counts[0]);
            }
        }
    }
}

// REQ-NFR-005, REQ-LEDGER-003
#[test]
fn a_check_starts_the_same_for_any_number_of_commits() {
    let of = |count: u64| {
        let fixture = stored(3, vec![link(1, 0, 0)]).0;
        fixture.ok(&["verify"]);
        for number in 0..count {
            fixture.add(vec![link(10 + number, 1, 0)]);
        }
        fixture
    };
    let registers = [of(1), of(100)];
    let states: Vec<String> = registers
        .iter()
        .map(|one| format!("{}/state/verified", one.register()))
        .collect();
    let noted: Vec<Vec<u8>> = states.iter().map(|path| fs::read(path).unwrap()).collect();
    // Whether signatures are asked for is one question, and nobody asks for them here.
    let refs = ["config", "for-each-ref", "for-each-ref", "for-each-ref"];
    let plain = after_found(
        &[
            &refs[..],
            &["cat-file", "rev-list", "rev-list", "diff-tree"],
        ]
        .concat(),
    );
    let full = after_found(&[&refs[..], &["cat-file", "rev-list", "diff-tree"]].concat());
    for git in gits() {
        let mut counts = Vec::new();
        for ((fixture, path), noted) in registers.iter().zip(&states).zip(&noted) {
            fs::write(path, noted).unwrap();
            let started = Counted::new(fixture, &git).run(&["verify"]);
            println!(
                "verify: {} processes\n  {}",
                started.len(),
                started.join("\n  ")
            );
            counts.push(started);
        }
        assert_eq!(names(&counts[0]), names(&counts[1]), "{counts:#?}");
        if git == gits()[0] {
            assert_eq!(names(&counts[0]), plain, "{:#?}", counts[0]);
        }
    }
    same(
        "verify --full",
        &["verify", "--full"],
        &registers.each_ref(),
        &full,
    );
}

// REQ-NFR-004, REQ-NFR-005: a drain of nothing, of a session with its first commit, and of one more commit of that session.
// The size of the register does not matter.
#[test]
fn a_drain_starts_the_same_for_any_register() {
    const WRITTEN: [&str; 4] = ["fast-import", "diff-tree", "update-ref", "count-objects"];
    let session = claude(CLAUDE_ID);
    let marker = [("claude-code", Some(CLAUDE_ID))];
    let expected = [linked_by(session.clone(), "agent", &["env:claude-code"])];
    for git in gits() {
        let of = |count: u64| {
            let links = (0..count).map(|number| link(number, number, 0)).collect();
            let fixture = stored(count, links).0;
            let counted = Counted::new(&fixture, &git);
            let nothing = counted.run(&["drain"]);

            let first = fixture.commit(60, &["x"]);
            let transcript = fixture.place("p/s.jsonl", fixture.told(CLAUDE, &first));
            fixture.queue(1, made(&fixture.code, 60, &first, &marker));
            fixture.stop(2, &session, &transcript);
            let captured = counted.run(&["drain"]);

            let second = fixture.commit(70, &["y"]);
            fixture.queue(3, made(&fixture.code, 70, &second, &marker));
            let one_commit = counted.run(&["drain"]);
            assert_eq!((fixture.queued(), fixture.log()), Default::default());
            for commit in [first, second] {
                assert_eq!(fixture.links(&commit), expected);
            }
            [nothing, captured, one_commit]
        };
        let (small, large) = (of(1), of(100));
        for (of_small, of_large) in small.iter().zip(&large) {
            let count = of_small.len();
            println!("drain: {count} processes\n  {}", of_small.join("\n  "));
            assert_eq!(names(of_small), names(of_large), "{of_large:#?}");
        }
        assert_eq!(names(&small[0]), FOUND);
        // D72 adds one fixed process when publishing both halves of a capture.
        // A link alone still needs just one transaction.
        for (wrote, expected) in small[1..].iter().zip([2, 1]) {
            let names = names(wrote);
            assert_eq!(
                names.iter().filter(|name| **name == "update-ref").count(),
                expected,
                "{wrote:#?}"
            );
            assert!(WRITTEN.iter().all(|one| names.contains(one)), "{wrote:#?}");
        }
    }
}

// REQ-STORE-007, REQ-NFR-005: a program that is killed while it waits for an answer, or for another Git while its reader
// has nothing to do, leaves no Git behind. Only the program is killed, so its reader has to notice. A Git that waits holds
// the program at that place, however fast or slow the machine is. While it prints, no Git is open.
#[test]
fn a_killed_program_leaves_no_git() {
    let (fixture, layout) = stored(1, vec![link(1, 0, 0)]);
    // Several times what a pipe takes (64 KiB), so the program cannot end while nobody reads what it prints.
    let turn = "{\"kind\":\"prompt\",\"text\":\"a question\"}\n";
    let text = redacted(&(transcript_of(1) + &turn.repeat(20_000)));
    let mut host = real(&fixture.code);
    let mut store = Store::new(&mut host, &layout, Limits::default());
    let new = manifest(&session(1), 1, text.as_bytes());
    let mut plan = adding(store.ledger_head().unwrap(), vec![entry(&new)]);
    let transcript = Transcript::Hashed(&text);
    let snapshot = Snapshot {
        manifest: new,
        transcript,
    };
    plan.replace_session(&session(1), None, vec![snapshot])
        .unwrap();
    let applied = store.apply(&plan, Locked::Unsupported);
    assert!(matches!(applied, Ok(Applied::Done(_))));

    let start = |counted: &Counted| {
        let _ = fs::remove_file(&counted.log);
        let mut command = Command::new(PROGRAM);
        command
            .args(["transcript", session(1).as_str()])
            .current_dir(&fixture.code)
            .env_clear()
            .envs([crate::support::ceiling()])
            .env("PATH", &counted.path)
            .env("HOME", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Running::start(&mut command)
    };
    for (number, git) in gits().into_iter().enumerate() {
        for word in ["cat-file", "ls-tree"] {
            let held = Held::new(&fixture.dir, &format!("go-{number}-{word}"));
            let first = format!("case \"$*\" in *' {word} '*) {};; esac", held.lines());
            let counted = Counted::with(&fixture, &git, &first);
            let mut child = start(&counted);
            until("it is held", || !counted.numbers(word).is_empty());
            let readers = counted.numbers("cat-file");
            assert!(!readers.is_empty());
            assert!(readers.iter().all(|one| is_running(one)), "{word}");
            assert!(child.try_wait().unwrap().is_none(), "{word}: it has ended");
            child.kill().unwrap();
            child.wait().unwrap();
            // The Git that waits is let go. Then it finds that nobody is there.
            held.release();
            let all = [readers, counted.numbers(word)].concat();
            wait_until_gone("every Git ends", "0", &all);
        }

        let counted = Counted::new(&fixture, &git);
        let whole = Child::from(start(&counted)).wait_with_output().unwrap();
        assert!(whole.status.success(), "{:?}", whole.stderr);
        assert!(whole.stdout.len() > 4 * 65_536, "{}", whole.stdout.len());
        let mut child = start(&counted);
        let printed = child.stdout.as_mut().unwrap();
        printed.read_exact(&mut [0]).unwrap();
        let readers = counted.numbers("cat-file");
        assert!(!readers.is_empty() && !readers.iter().any(|one| is_running(one)));
        assert!(child.try_wait().unwrap().is_none(), "it has ended");
        child.kill().unwrap();
        child.wait().unwrap();
    }
}

fn is_running(number: &str) -> bool {
    let kill = format!("kill -s 0 {number} 2> /dev/null");
    let done = Command::new("/bin/sh")
        .envs([crate::support::ceiling()])
        .args(["-c", &kill])
        .status();
    done.unwrap().success()
}

/// Waits until `is_so`, for longer than any machine needs.
fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "waited for: {what}"
        );
        sleep(Duration::from_millis(5));
    }
}

/// A Git hook or stand-in must not outlive its test indefinitely. The path may
/// contain the hook's own $n counter. Stop at once if the fixture went away,
/// and after about five minutes even when a killed test left its directory.
pub fn hook_waits(path: &str) -> String {
    let directory = std::path::Path::new(path).parent().unwrap().display();
    format!(
        r#"i=0; while ! test -e "{path}"; do test -d "{directory}" || exit 1; i=$((i + 1)); [ $i -gt 6000 ] && exit 1; sleep 0.05 || exit 1; done"#
    )
}

#[test]
fn a_waiting_git_hook_stops_when_its_test_goes_away() {
    let dir = crate::TempDir::new();
    for (name, limit) in [("gone/ready", 0), ("ready", 6000)] {
        let wait = hook_waits(&dir.at(name));
        // Count the waits instead of sleeping. An extra wait fails immediately.
        let script = format!(
            "calls=0; sleep() {{ calls=$((calls + 1)); [ $calls -le {limit} ] || exit 99; }}; {wait}"
        );
        let status = Command::new("sh").args(["-c", &script]).status().unwrap();
        assert_eq!(status.code(), Some(1));
    }
}

// REQ-NFR-009. A test can disappear while push --porcelain is waiting for the
// post-receive hook. Neither the hook nor the push should need a release file.
#[test]
fn a_push_is_reaped_when_the_hook_loses_its_test() {
    for program in gits() {
        let two = crate::sync::Two::new(program);
        let a = &two.a;
        let wait = a.dir.at("wait");
        let seen = a.dir.at("seen");
        fs::create_dir(&wait).unwrap();
        let pause = hook_waits(&format!("{wait}/ready"));
        two.hook("post-receive", &format!("echo $$ > '{seen}'\n{pause}"));
        let mut command = Command::new(&two.git);
        command
            .args(["push", "--porcelain", "origin", "HEAD:refs/register/ledger"])
            .current_dir(&a.code)
            .env_clear()
            .envs(plain_env(std::path::Path::new("/dev/null")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = Running::start(&mut command);
        until("the hook to start", || {
            assert!(child.try_wait().unwrap().is_none());
            fs::read_to_string(&seen).is_ok_and(|text| text.ends_with('\n'))
        });
        let pid = fs::read_to_string(&seen).unwrap();
        fs::remove_dir(&wait).unwrap();
        until("the push to finish", || child.try_wait().unwrap().is_some());
        // post-receive cannot reject an accepted update.
        assert!(child.wait().unwrap().success());
        wait_until_gone("the hook to finish", "0", &[pid.trim()]);
    }
}
