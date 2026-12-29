//! `log`: what is said when not everything can be read or written. The end-to-end tests have the rest.

use std::ffi::OsString;
use std::io::{self, ErrorKind, Write};

use register_cli::{Start, run};
use register_core::json::Json;
use register_host::{GitVersion, Output};

use crate::machines::{With, watched};
use crate::recorded::linked;
use crate::{Fixture, git, real, run_on};

const KEY: &str = "my-agent:run_42";

/// How the first line of a commit starts, without its digits.
fn columns(out: &str) -> Vec<String> {
    let lines = out.lines().take_while(|line| !line.is_empty());
    lines
        .map(|line| line[14..36].trim_end().to_string())
        .collect()
}

fn flag(json: &Json, name: &str) -> bool {
    json.get(name).unwrap().as_bool().unwrap()
}

/// Makes a commit on `HEAD` that changes nothing.
fn commit(fixture: &Fixture, message: &str) {
    git(
        &fixture.code,
        &["commit", "-q", "--allow-empty", "-m", message],
    );
}

/// What stands after the lines when a filter left out a commit that a record of a newer format is on.
const LEFT_OUT: &str = "A commit with a record of a newer format was left out. Only a newer gitregister can tell whether it belongs in the list.\n";

// REQ-QUERY-002, REQ-NFR-007: a record that only a newer version can read could add a session or withdraw a link. The line,
// each filter and the document say so.
#[test]
fn a_commit_that_may_have_more_sessions_is_marked() {
    const LEGEND: &str =
        "?: the commit may have more sessions. 'gitregister show <commit>' says why.\n";
    let fixture = Fixture::with_store("sha1");
    fixture.ok(&["link", "HEAD~1", KEY]);
    let record = |commit: &str| format!("{{\"commit\":\"{commit}\",\"t\":\"link\",\"v\":2}}");
    let head = fixture.id("HEAD");
    fixture.plant(&[(&format!("links/{head}"), &record(&head))]);
    for (arguments, expected, note, may_be_incomplete) in [
        (&["log"][..], &["?", "1 my-agent"][..], LEGEND, true),
        (&["log", "--no-agent"], &["?"], LEGEND, true),
        (&["log", "--agent-only"], &["1 my-agent"], LEFT_OUT, true),
        (&["log", "HEAD~1"], &["1 my-agent"], "", false),
    ] {
        let out = fixture.ok(arguments);
        assert_eq!(columns(&out), expected);
        let blank = if note.is_empty() { "" } else { "\n" };
        let ends = format!("{blank}{note}");
        assert!(out.ends_with(&ends) && out.lines().count() <= 4, "{out}");
        assert_eq!(out.contains("\n\n"), !note.is_empty(), "{out}");
        let json = fixture.run(&[arguments, &["--json"]].concat()).json();
        assert_eq!(flag(&json, "mayBeIncomplete"), may_be_incomplete);
    }
    // Nothing is left to stand before the note.
    let none = fixture.ok(&["log", "--agent-only", "HEAD~1.."]);
    assert_eq!(none, LEFT_OUT);
    // The record can be what withdraws the link that is known.
    fixture.ok(&["link", "HEAD", KEY]);
    assert_eq!(fixture.ok(&["log", "--no-agent"]), LEFT_OUT);
    let json = fixture.run(&["log", "--no-agent", "--json"]).json();
    assert!(flag(&json, "mayBeIncomplete"));

    // What a newer version says of the session itself changes no line.
    let two = Fixture::with_store("sha1");
    two.ok(&["link", "HEAD", KEY]);
    let id = crate::recorded::key(KEY).id().as_str().to_string();
    let entry = format!("{{\"session\":\"{KEY}\",\"t\":\"session\",\"v\":2}}");
    two.plant(&[(&format!("sessions/{id}"), &entry)]);
    assert_eq!(columns(&two.ok(&["log"])), ["1 my-agent", "-"]);
    let json = two.run(&["log", "--json"]).json();
    assert!(flag(&json, "mayBeIncomplete"));
    // A class of records that it does not know can be about anything.
    let other = Fixture::with_store("sha1");
    other.plant(&[(&format!("notes/{head}"), "{\"t\":\"note\",\"v\":1}")]);
    let out = other.ok(&["log"]);
    assert_eq!(columns(&out), ["-", "-"]);
    assert!(out.ends_with("\n\nThe register has records of a kind that only a newer gitregister knows, so this may be incomplete: update to see everything.\n"));
    assert!(flag(
        &other.run(&["log", "--json"]).json(),
        "mayBeIncomplete"
    ));
}

// REQ-LINEAGE-002, FORMATS section 7: a message is read up to a bound, and then what is said is not all.
#[test]
fn a_message_that_names_too_many_sessions() {
    let fixture = Fixture::with_store("sha1");
    let names = |count: usize| -> String {
        let lines = (0..count).map(|number| format!("Agent-Session: codex:{number:03}\n"));
        format!("many\n\n{}", lines.collect::<String>())
    };
    commit(&fixture, &names(64));
    commit(&fixture, &names(65));
    fixture.ok(&["link", "HEAD", "codex:000"]);
    let out = fixture.ok(&["log", "-n", "2"]);
    assert_eq!(columns(&out), ["1 codex ~63 ?", "~64"]);
    let more = "  the message names more sessions than are read\n";
    assert!(fixture.ok(&["show", "HEAD"]).ends_with(more));
    assert!(!fixture.ok(&["show", "HEAD~1"]).contains(more));
    for command in ["log", "show"] {
        for (range, expected) in [("HEAD~1..HEAD", true), ("HEAD~2..HEAD~1", false)] {
            let json = fixture.run(&[command, range, "--json"]).json();
            assert_eq!(flag(&json, "mayBeIncomplete"), expected);
            let commit = &json.get("commits").unwrap().as_array().unwrap()[0];
            assert_eq!(flag(commit, "mayBeIncomplete"), expected);
            let named = commit.get("named").unwrap().as_array().unwrap();
            assert_eq!(named.len(), 64 - usize::from(expected));
        }
    }
    // It has sessions for certain, so no filter is in doubt about it.
    let kept = fixture.ok(&["log", "--agent-only"]);
    assert_eq!(columns(&kept), ["1 codex ~63 ?", "~64"]);
    assert!(!kept.contains(LEFT_OUT), "{kept}");
    let others = fixture.ok(&["log", "--no-agent"]);
    assert_eq!((columns(&others).len(), others.lines().count()), (2, 2));
    for (filter, expected) in [("--agent-only", true), ("--no-agent", false)] {
        let json = fixture.run(&["log", filter, "--json"]).json();
        assert_eq!(flag(&json, "mayBeIncomplete"), expected, "{filter}");
    }
}

// REQ-LINEAGE-002, REQ-NFR-005: whoever writes messages decides how many sessions they name. A text has no word on whether
// they are recorded, so it does not ask, and a document asks once for each, in however many commits it is named.
#[test]
fn a_named_session_is_looked_up_once_or_not_at_all() {
    let fixture = long();
    fixture.imported(crate::import::EXAMPLE);
    let one = crate::recorded::key("codex:one").id().as_str().to_string();
    let mut stream = String::from("reset refs/heads/named\n");
    let message = format!("n\n\nAgent-Session: codex:one\nAgent-Session: {KEY}\n");
    for number in 1..=2_500 {
        stream.push_str(&format!(
            "commit refs/heads/named\ncommitter A <a@example.com> {} +0000\ndata {}\n{message}\n",
            1_700_000_000 + number,
            message.len()
        ));
    }
    let mut import = std::process::Command::new("git")
        .envs([crate::support::ceiling()])
        .args(["fast-import", "--quiet"])
        .current_dir(&fixture.code)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = import.stdin.take().unwrap();
    stdin.write_all(stream.as_bytes()).unwrap();
    drop(stdin);
    assert!(import.wait().unwrap().success());

    let there = crate::recorded::key(KEY).id().as_str().to_string();
    let [looked_up, not_there] = [there, one].map(|id| format!("sessions/{}/{id}", &id[..2]));
    for (arguments, expected) in [
        (&["log", "named"][..], 0),
        (&["log", "named", "--agent-only"], 0),
        (&["show", "named~900..named"], 0),
        (&["show", "named"], 0),
        (&["log", "named", "--json"], 1),
        (&["show", "named~900..named", "--json"], 1),
    ] {
        let mut machine = watched(real(&fixture.code));
        let ran = run_on(arguments, &mut machine);
        assert_eq!(ran.status, 0, "{}", ran.err);
        let asked = |path: &str| {
            let given = machine.given.iter().flat_map(|(_, input)| input.lines());
            given.filter(|line| line.ends_with(path)).count()
        };
        // The directory above the one that is not there says so.
        let counts = (asked(&looked_up), asked(&not_there));
        assert_eq!(counts, (expected, 0), "{arguments:?}");
        if expected == 0 {
            continue;
        }
        // What was found for the first piece holds for the others.
        let json = ran.json();
        let commits = json.get("commits").unwrap().as_array().unwrap();
        for commit in commits {
            let named = commit.get("named").unwrap().as_array().unwrap();
            let entries: Vec<bool> = named.iter().map(|one| flag(one, "hasEntry")).collect();
            assert_eq!(entries, [false, true]);
        }
    }
}

/// A repository with a branch `long` of 1,001 commits, the older of which is linked.
fn long() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    fixture.commits("long", 1_001);
    fixture.ok(&["link", "long~1000", KEY]);
    fixture
}

fn answers(status: i32, stdout: &str) -> Output {
    Output {
        status,
        stdout: stdout.into(),
        stderr: Vec::new(),
    }
}

// REQ-QUERY-002, REQ-QUERY-006, ARCHITECTURE section 7.5: Git fails after the first lines were written. They stay, the
// document is still one, and the status says that it is not the whole.
#[test]
fn a_failure_after_the_first_commits() {
    let fixture = long();
    let run = |arguments: &[&str], part: &'static str, answer: &Output| {
        let mut machine = watched(real(&fixture.code));
        machine.instead = vec![(part, answer.clone())];
        run_on(arguments, &mut machine)
    };
    let failed = "`git rev-list` failed with status 128. ";
    let odd = "'git rev-list' gave an answer that gitregister does not understand. ";
    for (answer, says) in [
        (answers(128, ""), failed),
        (answers(128, &fixture.id("long")), failed),
        (answers(0, "nonsense\n"), odd),
        (answers(0, "?\n"), odd),
    ] {
        let ran = run(&["log", "long"], "--skip=1000", &answer);
        assert_eq!((ran.status, ran.out.lines().count()), (2, 1_000));
        assert!(ran.err.contains(says), "{}", ran.err);
        assert_eq!(ran.err.lines().count(), 1);

        let ran = run(&["log", "long", "--json"], "--skip=1000", &answer);
        assert_eq!(ran.status, 2);
        let json = ran.json();
        let commits = json.get("commits").unwrap().as_array().unwrap();
        assert_eq!(commits.len(), 1_000);
        let error = json.get("error").unwrap().as_str().unwrap();
        assert_eq!(ran.err, format!("gitregister: {error}\n"));
        assert!(json.get("hasMore").is_none(), "nobody knows");

        // Nothing was shown yet.
        for arguments in [
            &["log", "long"][..],
            &["log", "long", "--json"],
            &["log", "long", "--agent-only"],
            &["log", "long", "--agent-only", "--json"],
        ] {
            let part = match arguments.contains(&"--agent-only") {
                true => "--skip=1000",
                false => "--skip=0",
            };
            let ran = run(arguments, part, &answer);
            assert_eq!(ran.status, 2);
            assert!(ran.err.contains(says));
            match arguments.contains(&"--json") {
                true => assert_eq!(ran.json().as_object().unwrap().len(), 1),
                false => assert_eq!(ran.out, ""),
            }
        }
    }
    // What the messages say is no answer either when it is cut off, or of a commit that was not asked for.
    let id = fixture.id("long");
    for (printed, says) in [
        (format!("{id}\0x\0"), odd),
        (format!("{id}\0x\0x"), odd),
        (format!("{id}\0x\0x\0"), odd),
        ("x\0x\0x\0\n".to_string(), odd),
    ] {
        let ran = run(&["log", "long"], "%B", &answers(0, &printed));
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{printed:?}");
        assert!(ran.err.contains(says), "{}", ran.err);
    }
    let ran = run(&["log", "long"], "%B", &answers(128, ""));
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(ran.err.contains(failed), "{}", ran.err);
}

/// Takes so many bytes, and then gives an error.
struct Full {
    left: usize,
    kind: ErrorKind,
    taken: Vec<u8>,
}

impl Write for Full {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Err(self.kind.into());
        }
        let taken = bytes.len().min(self.left);
        self.left -= taken;
        self.taken.extend(&bytes[..taken]);
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// REQ-QUERY-002, DECISIONS D54, ARCHITECTURE section 7.5: a disk that is full is a failure. A reader that has gone is none,
// but it takes nothing from one that was found before.
#[test]
fn an_output_that_takes_no_more() {
    let fixture = long();
    let run = |arguments: &[&str], left: usize, kind: ErrorKind, fails: bool| {
        let mut machine = watched(real(&fixture.code));
        if fails {
            machine.instead = vec![("--skip=1000", answers(128, ""))];
        }
        let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        let start = Start {
            called: "gitregister".as_ref(),
            arguments: &arguments,
            is_terminal: false,
        };
        let (taken, mut err) = (Vec::new(), Vec::new());
        let mut out = Full { left, kind, taken };
        let status = run(&start, |_| Ok(&mut machine), &mut out, &mut err);
        let reads = machine.calls.iter().filter(|call| call.contains("%B"));
        (status, String::from_utf8(err).unwrap(), reads.count())
    };
    for arguments in [&["log", "long"][..], &["log", "long", "--json"]] {
        // The whole of the first piece, or a part of it.
        let first = 39_000;
        let gone = run(arguments, first, ErrorKind::BrokenPipe, false);
        assert_eq!(gone, (0, String::new(), 1), "{arguments:?}");
        let (status, err, reads) = run(arguments, first, ErrorKind::StorageFull, false);
        assert_eq!((status, reads), (2, 1));
        assert!(err.starts_with("gitregister: cannot write the output: "));
        assert_eq!(err.lines().count(), 1, "{err}");
    }
    // The document cannot be closed after Git failed, because its reader went meanwhile.
    let whole = run_on(
        &["log", "long", "-n", "1000", "--json"],
        real(&fixture.code),
    );
    let first = whole.out.rfind("],\"rangeIsCut\"").unwrap();
    for kind in [ErrorKind::BrokenPipe, ErrorKind::StorageFull] {
        let (status, err, _) = run(&["log", "long", "--json"], first, kind, true);
        assert_eq!(status, 2);
        assert!(
            err.contains("`git rev-list` failed with status 128. "),
            "{err}"
        );
    }
}

// REQ-LINEAGE-002, REQ-QUERY-002: messages that are too large together are read in parts, and each commit once.
#[test]
fn large_messages_are_read_in_parts() {
    let fixture = Fixture::with_store("sha1");
    fixture.commits("long", 9);
    let whole = fixture.ok(&["log", "long"]);
    for most in [1, 2, 5] {
        let mut machine: With<_> = watched(real(&fixture.code));
        machine.most_messages = most;
        let ran = run_on(&["log", "long"], &mut machine);
        assert_eq!((ran.status, ran.out), (0, whole.clone()), "{most}");
    }
    // One message alone is too large. It takes the others with it no more, and ends nothing.
    let mut machine = watched(real(&fixture.code));
    machine.most_messages = 0;
    let ran = run_on(&["log", "long"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let unread = "(its message is too large to be read)";
    let lines = ran.out.lines().zip(whole.lines());
    let is_same = |(now, before): (&str, &str)| now[..12] == before[..12] && now.ends_with(unread);
    assert_eq!(lines.filter(|both| is_same(*both)).count(), 9);
}

// REQ-NFR-009, ARCHITECTURE section 7.3: a Git that does not know `GIT_NO_LAZY_FETCH` fetches a commit that a name leads
// through, unless `rev-list` is told not to and looks at the name first.
#[test]
fn an_old_git_in_a_partial_clone_is_kept_from_fetching() {
    let fixture = Fixture::with_store("sha1");
    git(&fixture.code, &["config", "extensions.partialClone", "x"]);
    for arguments in [
        &["log", "HEAD~1..HEAD"][..],
        &["show", "HEAD"],
        &["show", "HEAD~1..HEAD", "--json"],
    ] {
        let mut machine = watched(real(&fixture.code));
        machine.layout.as_mut().unwrap().git_version = GitVersion {
            major: 2,
            minor: 44,
        };
        assert_eq!(run_on(arguments, &mut machine).status, 0);
        let calls = machine.calls.iter();
        let calls: Vec<&String> = calls
            .filter(|call| call.starts_with("Code: git "))
            .collect();
        for call in &calls {
            let is_kept = call.contains("--missing=") || !call.contains("rev-list");
            assert!(is_kept, "{call}");
        }
        if arguments != ["show", "HEAD"] {
            let ends = calls.iter().position(|call| call.contains("--revs-only"));
            let before = calls[..ends.unwrap()].last().unwrap();
            assert!(before.contains("rev-list --missing=allow-any"), "{before}");
        }
    }
}

// REQ-QUERY-002: the order is that of `git rev-list` for the same range, also among commits of the same second.
#[test]
fn the_order_is_that_of_git() {
    let fixture = Fixture::with_store("sha1");
    let tree = git(&fixture.code, &["rev-parse", "HEAD^{tree}"]);
    for (branch, count) in [("one", 3), ("two", 3)] {
        let mut parent = fixture.id("HEAD");
        for number in 0..count {
            let message = format!("{branch} {number}");
            let args = ["commit-tree", "-p", &parent, "-m", &message, tree.trim()];
            parent = git(&fixture.code, &args).trim().to_string();
        }
        git(&fixture.code, &["branch", branch, &parent]);
    }
    let merge = ["commit-tree", "-p", "one", "-p", "two", "-m", "merge"];
    let merge = git(&fixture.code, &[&merge[..], &[tree.trim()]].concat());
    git(&fixture.code, &["branch", "merge", merge.trim()]);
    for range in [
        "one...two",
        "two...one",
        "one..two",
        "merge",
        "merge^@",
        "merge^!",
        "one~1...merge",
    ] {
        let expected = git(&fixture.code, &["rev-list", range]);
        assert!(!expected.is_empty());
        let json = fixture.run(&["log", range, "--json"]).json();
        let commits = json.get("commits").unwrap().as_array().unwrap();
        let ids = commits
            .iter()
            .map(|one| one.get("id").unwrap().as_str().unwrap());
        assert_eq!(
            ids.collect::<Vec<_>>(),
            expected.lines().collect::<Vec<_>>()
        );
    }
}

// REQ-QUERY-002, ARCHITECTURE section 7.3: the older commits are not here.
#[test]
fn the_log_of_a_shallow_clone() {
    let fixture = Fixture::with_store("sha1");
    for index in 1..=3 {
        fixture.commit(index, &["work"]);
    }
    let shallow = fixture.dir.at("shallow");
    let from = format!("file://{}", fixture.code);
    let args = ["clone", "-q", "--depth=1", &from, &shallow];
    git(fixture.dir.path(), &args);
    assert_eq!(run_on(&["init"], real(&shallow)).status, 0);
    let ran = run_on(&["log"], real(&shallow));
    let note = "\n\nThis clone is shallow: a range has only those of its commits that are here.\n";
    assert_eq!((ran.status, columns(&ran.out).len()), (0, 1));
    assert!(ran.out.ends_with(note), "{}", ran.out);
    let json = run_on(&["log", "--json"], real(&shallow)).json();
    assert!(flag(&json, "rangeIsCut") && !flag(&json, "hasMore"));
    git(&shallow, &["fetch", "--depth=3"]);
    let range = run_on(&["log", "--json", "HEAD~1..HEAD"], real(&shallow)).json();
    assert!(flag(&range, "rangeIsCut") && !flag(&range, "hasMore"));
    assert_eq!(range.get("commits").unwrap().as_array().unwrap().len(), 1);
}

// REQ-QUERY-002, ARCHITECTURE section 7.5: colour is there on a terminal only, and says nothing that the words do not.
#[test]
fn the_digits_have_a_colour_on_a_terminal() {
    let fixture = Fixture::with_store("sha1");
    let head = fixture.id("HEAD");
    fixture.add(vec![linked(&head, KEY, &["env:my-agent"], None)]);
    let plain = fixture.ok(&["log"]);
    let arguments = [OsString::from("log")];
    let start = Start {
        called: "gitregister".as_ref(),
        arguments: &arguments,
        is_terminal: true,
    };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(
        run(&start, |_| Ok(real(&fixture.code)), &mut out, &mut err),
        0
    );
    let out = String::from_utf8(out).unwrap();
    let first = format!("\u{1b}[33m{}\u{1b}[0m  1 my-agent ", &head[..12]);
    assert!(out.starts_with(&first));
    let without = out.replace("\u{1b}[33m", "").replace("\u{1b}[0m", "");
    assert_eq!(without, plain);
}
