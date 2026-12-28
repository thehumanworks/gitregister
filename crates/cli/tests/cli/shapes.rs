//! The JSON documents of the queries, whole. The files in `tests/json` are the documented interface: a change to one of
//! them is a change of the format.

use register_core::json::{Json, Limits, parse};

use crate::family::started_by;
use crate::import::{EXAMPLE, MORE};
use crate::recorded::{key, linked, tombstone};
use crate::{Fixture, Ran, git};

const KEY: &str = "my-agent:run_42";

/// A store in which everything that has a place in a document is there.
fn fixture() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    let [head, before] = ["HEAD", "HEAD~1"].map(|name| fixture.id(name));
    fixture.imported(&[EXAMPLE, MORE].concat());
    fixture.imported(&EXAMPLE.replace("Pick up", "Leave"));
    fixture.imported(&started_by("codex:purged", "codex:gone", "Not here", 2));
    fixture.forget("codex:gone");
    fixture.add(vec![
        linked(&head, KEY, &["env:my-agent", "tool-commit"], None),
        linked(&head, KEY, &["files:2", "tool-commit"], None),
        linked(&head, "codex:gone", &["rewrite:amend"], Some(&before)),
        linked(&head, "codex:purged", &["files:1"], None),
        linked(&before, "codex:withdrawn", &["tool-commit"], None),
        tombstone("codex:purged", None),
    ]);
    for (command, commit, session) in [
        ("link", "HEAD", KEY),
        ("unlink", "HEAD~1", "codex:withdrawn"),
    ] {
        assert_eq!(fixture.timed(&[command, commit, session]).status, 0);
    }
    // A commit whose message names two sessions, one of which is captured.
    let message = format!("three\n\nAgent-Session: codex:picked\nAgent-Session: {KEY}\n");
    let tree = git(&fixture.code, &["rev-parse", "HEAD^{tree}"]);
    let args = ["commit-tree", "-p", "HEAD", "-m", &message, tree.trim()];
    let id = git(&fixture.code, &args);
    git(&fixture.code, &["branch", "named", id.trim()]);
    fixture
}

/// Compares a document with its example.
fn is_like(name: &str, ran: &Ran, status: u8) {
    assert_eq!(ran.status, status, "{name}: {}", ran.err);
    let path = format!("{}/tests/json/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let example = std::fs::read(&path).unwrap();
    let example = parse(&example, Limits::TRANSCRIPT_LINE).unwrap();
    assert!(ran.json() == example, "{name}\n{}", ran.out);
    has_no_null(&example, name);
}

/// A fact that is not known has no member. The view of FORMATS section 5.2 has the nulls of its contract.
fn has_no_null(json: &Json, name: &str) {
    match json {
        Json::Null => assert!(name == "transcript", "{name}"),
        Json::Array(items) => items.iter().for_each(|item| has_no_null(item, name)),
        Json::Object(members) => members
            .iter()
            .for_each(|(_, value)| has_no_null(value, name)),
        _ => {}
    }
}

// REQ-QUERY-006: every document that these commands print.
#[test]
fn the_documents_are_those_of_the_examples() {
    let fixture = fixture();
    let run = |arguments: &[&str]| fixture.timed(&[arguments, &["--json"]].concat());
    is_like(
        "show",
        &run(&["show", "--all", "HEAD", "HEAD~1", &"ab".repeat(20), "named"]),
        0,
    );
    is_like("log", &run(&["log", "-n", "2", "named"]), 0);
    is_like("blame", &run(&["blame", "HEAD", "file"]), 0);
    is_like("resolve", &run(&["resolve", "named", "HEAD~1"]), 0);
    is_like(
        "resolve-from",
        &run(&["resolve", "named", "--from", "HEAD~1..HEAD"]),
        0,
    );
    is_like("sessions", &run(&["sessions"]), 0);
    is_like(
        "sessions-range",
        &run(&["sessions", "HEAD~1..HEAD", "--provider", "my-agent"]),
        0,
    );
    is_like("transcript", &run(&["transcript", KEY]), 0);
    is_like(
        "transcript-not-here",
        &run(&["transcript", "codex:gone"]),
        2,
    );
    is_like(
        "transcript-purged",
        &run(&["transcript", "codex:purged"]),
        2,
    );
    is_like("link", &run(&["link", "HEAD", "codex:new"]), 0);
    is_like("unlink", &run(&["unlink", "HEAD", "codex:new"]), 0);
    is_like("error", &run(&["show", "nope"]), 2);
    assert!(fixture.ledger().session(&key("codex:new")).is_none());
}

// REQ-QUERY-006, REQ-NFR-008: a subject of more than 4,096 bytes is cut, and the document says so.
#[test]
fn the_document_of_a_long_subject_is_that_of_the_example() {
    let fixture = Fixture::with_store("sha1");
    let message = "A subject that never ends ".repeat(200);
    let tree = git(&fixture.code, &["rev-parse", "HEAD^{tree}"]);
    let args = ["commit-tree", "-p", "HEAD", "-m", &message, tree.trim()];
    let id = git(&fixture.code, &args);
    let ran = fixture.run(&["show", id.trim(), "--json"]);
    is_like("show-cut", &ran, 0);
}

// REQ-QUERY-004, REQ-QUERY-006: the document of `why` with every member that it can have beside `reason`.
#[test]
fn the_document_of_why_is_that_of_the_example() {
    let fixture = Fixture::with_store("sha1");
    let line = "two is a line of a call";
    crate::write(&format!("{}/file", fixture.code), line.as_bytes());
    git(&fixture.code, &["commit", "-q", "-a", "-m", "three"]);
    let call = format!(
        "{{\"kind\":\"tool\",\"at\":\"2023-11-14T17:38:30.5Z\",\"tool\":{{\"name\":\"Edit\",\"summary\":\"Say two\",\"args\":{{\"new\":\"{line}\"}}}},\"files\":[\"/work/project/file\"]}}\n"
    );
    let header = "\"session\":\"run_42\"";
    let started = EXAMPLE.replacen(header, &format!("{header},\"parent\":\"run_41\""), 1);
    fixture.imported(&[&started, MORE, &call].concat());
    assert_eq!(fixture.timed(&["link", "HEAD", KEY]).status, 0);
    fixture.add(vec![linked(
        &fixture.id("HEAD"),
        "codex:gone",
        &["files:1"],
        None,
    )]);
    let ran = fixture.timed(&["why", "HEAD", "file:1", "--json"]);
    is_like("why", &ran, 0);
}

// REQ-QUERY-008, REQ-QUERY-006
#[test]
fn the_document_of_stats_is_that_of_the_example() {
    let fixture = fixture();
    let ran = fixture.timed(&["stats", "named", "--json"]);
    is_like("stats", &ran, 0);
}
