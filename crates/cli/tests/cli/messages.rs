//! What is shown of messages that are larger than what is kept of one, and of one that cannot be read (REQ-NFR-008,
//! ARCHITECTURE section 7.1, "What is kept of a commit's message"; FORMATS section 8, `subjectIsCut`).

use std::cell::Cell;
use std::fs;

use register_core::json::Json;
use register_host::GitVersion;

use crate::machines::watched;
use crate::plant::git_with;
use crate::recorded::linked;
use crate::{Fixture, Ran, git, real, run_on};

const KEY: &str = "my-agent:run_42";
const UNREAD: &str = "(its message is too large to be read)";

/// Makes a commit on `HEAD` with exactly these bytes as its message, which no command of Git for people does, and gives its
/// ID.
fn commit(fixture: &Fixture, message: &[u8]) -> String {
    let (tree, parent) = (fixture.id("HEAD^{tree}"), fixture.id("HEAD"));
    let who = "A <a@example.com> 1766500000 +0000";
    let head = format!("tree {tree}\nparent {parent}\nauthor {who}\ncommitter {who}\n\n");
    let commit = [head.as_bytes(), message].concat();
    let args = ["hash-object", "-t", "commit", "-w", "--stdin"];
    git_with(&fixture.code, &args, &commit)
}

/// The commits of a document.
fn commits(ran: &Ran) -> Vec<Json> {
    assert_eq!(ran.status, 0, "{}", ran.err);
    ran.json()
        .get("commits")
        .unwrap()
        .as_array()
        .unwrap()
        .to_vec()
}

fn is_true(json: &Json, name: &str) -> bool {
    json.get(name).unwrap().as_bool().unwrap()
}

/// What an object that holds a subject says of it.
fn subject(json: &Json) -> (Option<&str>, Option<bool>) {
    let is_cut = json.get("subjectIsCut");
    let subject = json.get("subject").map(|text| text.as_str().unwrap());
    (subject, is_cut.map(|is_cut| is_cut.as_bool().unwrap()))
}

// REQ-NFR-008, REQ-QUERY-006: at most 4,096 bytes of a subject, never a part of a character, and what is cut is said in
// every document and in every text.
#[test]
fn a_subject_is_shown_up_to_a_limit() {
    let fixture = Fixture::with_store("sha1");
    let x = |count: usize| "x".repeat(count);
    let cases: [(Vec<u8>, String, bool); 9] = [
        (x(4_096).into(), x(4_096), false),
        (x(4_097).into(), x(4_096), true),
        // A character of three bytes ends at the limit, or is left out whole.
        ((x(4_093) + "€").into(), x(4_093) + "€", false),
        ((x(4_094) + "€").into(), x(4_094), true),
        ((x(4_095) + "€").into(), x(4_095), true),
        // The first paragraph is one line, and what follows it is no part of it.
        (
            format!("{}\n{}\n\n{}", x(4_000), x(95), x(9_000)).into(),
            format!("{} {}", x(4_000), x(95)),
            false,
        ),
        (
            format!("{}\n{}\n", x(4_000), x(96)).into(),
            format!("{} {}", x(4_000), x(95)),
            true,
        ),
        // A byte that is no text is shown as a character of three bytes.
        (vec![0xff; 1_365], "\u{fffd}".repeat(1_365), false),
        (vec![0xff; 1_366], "\u{fffd}".repeat(1_365), true),
    ];
    for (message, expected, is_cut) in cases {
        let id = commit(&fixture, &message);
        let what = format!("{} bytes", message.len());
        let expected_json = (Some(expected.as_str()), is_cut.then_some(true));
        let range = format!("{id}~1..{id}");
        for arguments in [
            &["show", &id, "--json"][..],
            &["show", &range, "--json"],
            &["log", &range, "--json"],
            &["resolve", &id, "--json"],
            &["resolve", &range, "--json"],
        ] {
            let commits = commits(&fixture.run(arguments));
            assert_eq!(commits.len(), 1);
            assert!(
                subject(&commits[0]) == expected_json,
                "{what} {arguments:?}"
            );
        }
        let ran = fixture.run(&["link", &id, KEY, "--json"]);
        let json = ran.json();
        let commit = json.get("commit").unwrap();
        assert!(subject(commit) == expected_json, "{what} link");

        let shown = format!("{expected}{}", if is_cut { "…" } else { "" });
        for arguments in [
            &["show", &id][..],
            &["log", &range],
            &["resolve", &id],
            &["unlink", &id, KEY],
        ] {
            let out = fixture.ok(arguments);
            let line = out.lines().next().unwrap();
            assert!(
                line.ends_with(&format!("  {shown}")),
                "{what} {arguments:?}"
            );
        }
    }
}

// REQ-LINEAGE-002: a line that names a session is read wherever it stands behind a subject that is cut.
#[test]
fn a_session_is_named_behind_a_long_subject() {
    let fixture = Fixture::with_store("sha1");
    let message = format!(
        "{}\n\nAgent-Session: codex:one\n",
        "long line\n".repeat(9_000)
    );
    let id = commit(&fixture, message.as_bytes());
    let out = fixture.ok(&["show", &id]);
    assert!(out.contains("  codex:one  named in the message, not recorded\n"));
}

/// Four commits on `code`: the second is linked. The messages of the first two are too large where a machine says so.
fn four() -> (Fixture, [String; 4]) {
    let fixture = Fixture::with_store("sha1");
    for message in ["one", "two", "three", "four\n\nAgent-Session: codex:four"] {
        let args = ["commit", "-q", "--allow-empty", "-m", message];
        git(&fixture.code, &args);
    }
    let ids = ["HEAD~3", "HEAD~2", "HEAD~1", "HEAD"].map(|name| fixture.id(name));
    fixture.add(vec![linked(&ids[1], KEY, &["tool-commit"], None)]);
    (fixture, ids)
}

/// Runs a command with a Git whose answer about one message is too large, whichever it is, and more so about several.
fn without_messages(fixture: &Fixture, arguments: &[&str]) -> Ran {
    let mut machine = watched(real(&fixture.code));
    machine.most_messages = 0;
    run_on(arguments, &mut machine)
}

// REQ-NFR-008, REQ-NFR-007: a message that is larger than any answer of Git may be ends no command. What it could say is
// not taken for nothing.
#[test]
fn a_message_that_cannot_be_read_is_said_to_be_that() {
    let (fixture, ids) = four();
    let range = "HEAD~2..HEAD";
    let line = |id: &str, column: &str| format!("{}  {column:22}  {UNREAD}\n", &id[..12]);
    let legend = "\n?: the commit may have more sessions. 'gitregister show <commit>' says why.\n";

    let ran = without_messages(&fixture, &["log", "HEAD~4..HEAD"]);
    let expected = [
        line(&ids[3], "?"),
        line(&ids[2], "?"),
        line(&ids[1], "1 my-agent ?"),
        line(&ids[0], "?"),
        legend.to_string(),
    ];
    assert_eq!((ran.status, ran.out), (0, expected.concat()), "{}", ran.err);

    for command in ["log", "show", "resolve"] {
        let ran = without_messages(&fixture, &[command, range, "--json"]);
        let commits = commits(&ran);
        assert_eq!(commits.len(), 2, "{command}");
        for commit in &commits {
            assert_eq!(subject(commit), (None, None), "{command}");
            assert!(is_true(commit, "mayBeIncomplete"), "{command}");
            // `resolve` has no such key.
            assert!(command == "resolve" || is_true(commit, "isHere"));
        }
        if command != "resolve" {
            assert!(is_true(&ran.json(), "mayBeIncomplete"), "{command}");
        }
    }

    let ran = without_messages(&fixture, &["show", range]);
    let block = |id: &str| {
        format!(
            "{0}  {UNREAD}\n  no sessions linked\n  'gitregister resolve {id}' looks for commits with an equal patch\n",
            &id[..12]
        )
    };
    let expected = [block(&ids[3]), block(&ids[2])].join("\n");
    assert_eq!((ran.status, ran.out), (0, expected), "{}", ran.err);

    let ran = without_messages(&fixture, &["resolve", range]);
    let block = |id: &str| {
        format!(
            "{}  {UNREAD}\n  no session is found in another way than by its message\n",
            &id[..12]
        )
    };
    let expected = [block(&ids[3]), block(&ids[2])].join("\n");
    assert_eq!((ran.status, ran.out), (0, expected), "{}", ran.err);

    // Its lines are blamed on commits that are here all the same.
    let ran = without_messages(&fixture, &["blame", "HEAD", "file"]);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert!(
        ran.out.contains(" (?  ") && ran.out.ends_with(&legend[1..]),
        "{}",
        ran.out
    );
}

// REQ-QUERY-002, REQ-NFR-007: whether the message names a session is not known, so a filter that leaves the commit out says
// so. A commit with a link has a session for certain.
#[test]
fn a_filter_is_in_doubt_about_a_message_that_cannot_be_read() {
    let (fixture, ids) = four();
    let range = "HEAD~3..HEAD";
    let doubt = |id: &str| {
        format!(
            "The commit {} was left out, but it may belong in the list: its message is too large to be read.\n",
            &id[..12]
        )
    };
    let ran = without_messages(&fixture, &["log", "--agent-only", "HEAD~1..HEAD"]);
    assert_eq!((ran.status, ran.out), (0, doubt(&ids[3])), "{}", ran.err);
    let ran = without_messages(&fixture, &["log", "--agent-only", range]);
    let ends = format!("\n{}{}", doubt(&ids[3]), doubt(&ids[2]));
    assert!(ran.out.starts_with(&ids[1][..12]), "{}", ran.out);
    assert!(ran.out.ends_with(&ends), "{}", ran.out);
    let ran = without_messages(&fixture, &["log", "--no-agent", range]);
    assert_eq!(ran.out.matches(UNREAD).count(), 2, "{}", ran.out);
    assert!(!ran.out.contains("left out"), "{}", ran.out);
    for (filter, range, expected) in [
        ("--agent-only", "HEAD~1..HEAD", true),
        // The one that is left out has a session, whatever its message says.
        ("--no-agent", "HEAD~3..HEAD~2", false),
    ] {
        let ran = without_messages(&fixture, &["log", filter, range, "--json"]);
        assert_eq!(
            is_true(&ran.json(), "mayBeIncomplete"),
            expected,
            "{filter}"
        );
        assert_eq!(commits(&ran).len(), 0);
    }
}

// REQ-NFR-008, ARCHITECTURE section 7.1: the messages that are asked for together have at most 8 MiB in the answer, where
// Git prints each subject twice, and one that has more is asked for alone.
#[test]
fn messages_are_asked_for_in_groups() {
    const MOST: usize = 8 * 1024 * 1024;
    let fixture = Fixture::with_store("sha1");
    let sizes = [
        100, 5_000_000, 700_000, 900_000, 100, 300_000, 1_300_000, 200, 200,
    ];
    let mut stream = "reset refs/heads/sized\n".to_string();
    for (number, size) in sizes.iter().enumerate() {
        let message = "y".repeat(*size);
        stream += &format!(
            "commit refs/heads/sized\ncommitter A <a@example.com> {number} +0000\ndata {size}\n{message}\n"
        );
    }
    git_with(
        &fixture.code,
        &["fast-import", "--quiet"],
        stream.as_bytes(),
    );
    let mut machine = watched(real(&fixture.code));
    let ran = run_on(&["log", "sized"], &mut machine);
    assert_eq!((ran.status, ran.out.lines().count()), (0, sizes.len()));
    let listed = git(&fixture.code, &["rev-list", "sized"]);
    let answer = |id: &str| {
        let at = listed.lines().position(|line| line == id).unwrap();
        2 * sizes[sizes.len() - 1 - at] + id.len() + 4
    };
    let reads = machine.given.iter();
    let reads = reads.filter(|(command, _)| command.contains("%B"));
    let groups: Vec<Vec<usize>> = reads
        .map(|(_, input)| input.lines().map(answer).collect())
        .collect();
    // There is room for each answer before Git is asked, so that none is copied while it grows, and what one large commit
    // needed is not kept.
    assert_eq!(machine.buffers.len(), groups.len());
    for (group, (_, room)) in groups.iter().zip(&machine.buffers) {
        let bytes: usize = group.iter().sum();
        assert!(*room > bytes, "{bytes} {room}");
        let is_large = 3 * bytes > MOST;
        assert!(*room <= MOST + 1 || is_large, "{groups:?} {room}");
    }
    assert_eq!(groups.concat().len(), sizes.len(), "each once");
    assert!(groups.len() < sizes.len(), "{groups:?}");
    for group in &groups {
        let bytes: usize = group.iter().sum();
        assert!(bytes <= MOST || group.len() == 1, "{groups:?}");
    }
}

// REQ-NFR-009, REQ-QUERY-002, ARCHITECTURE section 7.3: a commit that is gone since its range was listed ends the list, and in
// a partial clone an old Git is not asked how large it is, because it would fetch it.
#[test]
fn a_commit_that_is_gone_is_not_asked_for() {
    for (minor, before) in [(50, "--batch-check"), (50, "%B"), (44, "%B"), (44, "%H")] {
        let (fixture, ids) = four();
        let gone = ids[2].clone();
        let object = format!(
            "{}/.git/objects/{}/{}",
            fixture.code,
            &gone[..2],
            &gone[2..]
        );
        let mut machine = watched(real(&fixture.code));
        if minor == 44 {
            git(&fixture.code, &["config", "extensions.partialClone", "x"]);
        }
        machine.layout.as_mut().unwrap().git_version = GitVersion { major: 2, minor };
        let is_listed = Cell::new(false);
        machine.meanwhile = Some(Box::new(move |args| {
            if is_listed.get() && args.iter().any(|arg| arg.contains(before)) {
                // It can be gone already.
                let _ = fs::remove_file(&object);
            }
            is_listed.set(is_listed.get() || args.iter().any(|arg| arg.starts_with("--skip=")));
        }));
        let ran = run_on(&["log", "HEAD~4..HEAD"], &mut machine);
        let what = format!("{minor} {before}: {ran:?}");
        assert_eq!(ran.status, 0, "{what}");
        let lines: Vec<&str> = ran
            .out
            .lines()
            .take_while(|line| !line.is_empty())
            .collect();
        assert_eq!(lines.len(), 1, "{what}");
        assert!(lines[0].starts_with(&ids[3][..12]), "{what}");
        let mut asked = machine.given.iter();
        let is_asked = asked.any(|(command, input)| {
            command.contains("cat-file") && input.lines().any(|line| line == gone)
        });
        // Where it was there until the messages were read, asking for its size fetched nothing.
        assert_eq!(is_asked, before != "%H", "{what}");
    }
}

// REQ-FORGE-003, REQ-NFR-008. A missing message can hide a mark. The addresses and messages are read together.
#[test]
fn checking_marks_uses_a_batch_and_fails_closed_on_an_unread_message() {
    let (fixture, _) = four();
    let args = ["check", "--policy", "linked", "HEAD~4..HEAD", "--json"];
    let mut machine = watched(real(&fixture.code));
    let ran = run_on(&args, &mut machine);
    assert_eq!(ran.status, 1, "{}", ran.err);
    let batches: Vec<_> = machine
        .given
        .iter()
        .filter(|(command, _)| command.contains("%B"))
        .collect();
    assert_eq!(batches.len(), 1);
    let (query, ids) = batches[0];
    assert!(query.contains("%ae") && query.contains("%ce"), "{query}");
    assert_eq!(ids.lines().count(), 4);
    let unread = without_messages(&fixture, &args);
    assert_eq!(unread.status, 2, "{}", unread.err);
    assert!(unread.json().get("error").is_some());
}
