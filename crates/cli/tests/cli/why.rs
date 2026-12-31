//! `why`: what is asked of Git and of the store, and what is said when not everything is known. The end-to-end tests have the
//! rest.

use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;

use register_adapters::{Format, Known, Limits, entries_known};
use register_core::json::Json;
use register_core::written::{Block, Call, Wanted};
use register_host::Output;

use crate::changes::EXPORT;
use crate::machines::watched;
use crate::plant::{point, session_commit};
use crate::random::{Rng, check};
use crate::recorded::key;
use crate::sync::session_name;
use crate::transcript::world::{captured, kept_as};
use crate::{Fixture, copy, git, real, run_on, write};

const KEY: &str = "my-agent:run_42";
const LINE: &str = "a line that a tool call wrote";
const PRINTS: &str = "\n'gitregister transcript my-agent:run_42' prints the whole session.\n";

/// A repository with a commit that added a file with this one line.
fn fixture() -> (Fixture, String) {
    let fixture = Fixture::with_store("sha1");
    let id = commit(&fixture, "f", &format!("{LINE}\n"));
    (fixture, id)
}

fn commit(fixture: &Fixture, name: &str, content: &str) -> String {
    write(&format!("{}/{name}", fixture.code), content.as_bytes());
    git(&fixture.code, &["add", "--", name]);
    git(&fixture.code, &["commit", "-q", "-m", "Add it", "--", name]);
    fixture.id("HEAD")
}

/// The first line of a transcript of the session with this key.
fn header(session: &str, parent: &str) -> String {
    let (provider, native) = session.split_once(':').unwrap();
    let parent = match parent {
        "" => String::new(),
        parent => format!(",\"parent\":\"{parent}\""),
    };
    format!(
        "{{\"gitregister\":\"transcript\",\"v\":1,\"provider\":\"{provider}\",\"session\":\"{native}\"{parent}}}\n"
    )
}

/// A transcript with one call that wrote the line, which has these other members. It is older than every commit of these tests.
fn wrote(session: &str, parent: &str, tool: &str) -> String {
    header(session, parent)
        + &format!(
            "{{\"kind\":\"tool\",\"at\":1699999000,\"tool\":{{{tool}\"args\":{{\"text\":\"{LINE}\"}}}},\"files\":[\"/work/f\"]}}\n"
        )
}

fn text<'j>(json: &'j Json, name: &str) -> &'j str {
    json.get(name).and_then(Json::as_str).unwrap_or_default()
}

/// The answer in both forms: the text, and `<result> <session or reason>` with whether there may be more.
fn ask(fixture: &Fixture) -> (String, String, bool) {
    let json = fixture.run(&["why", "f:1", "--json"]).json();
    let session = json.get("session").map(|session| text(session, "key"));
    let words = format!(
        "{} {}",
        text(&json, "result"),
        session.unwrap_or(text(&json, "reason"))
    );
    let may_be = json.get("mayBeIncomplete").unwrap().as_bool().unwrap();
    (fixture.ok(&["why", "f:1"]), words, may_be)
}

// REQ-QUERY-004, ARCHITECTURE section 5.7: Git is asked once, for the line and the neighbours that it can need, and nothing is
// written.
#[test]
fn git_blames_once() {
    let fixture = Fixture::with_store("sha1");
    commit(&fixture, "f", "1\n2\n3\n4\n5\n6\n7\n");
    for (line, range) in [
        ("f:1", "-L 1,3 "),
        ("f:2", "-L 1,4 "),
        ("f:5", "-L 3,7 "),
        ("f:7", "-L 5,9 "),
    ] {
        let mut machine = watched(real(&fixture.code));
        let ran = run_on(&["why", line], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert!(ran.out.starts_with("unavailable\n"));
        let blames = machine.calls.iter().filter(|call| call.contains(" blame "));
        let blames: Vec<&String> = blames.collect();
        assert_eq!(blames.len(), 1);
        assert!(blames[0].contains(range), "{}", blames[0]);
    }
}

// REQ-QUERY-004, REQ-QUERY-007, REQ-SYNC-007, ARCHITECTURE section 5.5: a transcript that came from a remote is read like one that
// was captured here, also beside a damaged one of this clone. What is said without a whole one stays what it is.
#[test]
fn a_transcript_that_came_from_a_remote_is_read() {
    let (fixture, _) = fixture();
    fixture.imported(&wrote(KEY, "", ""));
    fixture.ok(&["link", "HEAD", KEY]);
    let exact = ask(&fixture);
    assert_eq!(exact.1, format!("exact {KEY}"));
    let exported = fixture.ok(&EXPORT);

    let (store, own, theirs) = (fixture.store(), session_name(KEY), kept_as("origin", KEY));
    let remove = |name: &str| git(&store, &["update-ref", "-d", name]);
    let whole = git(&store, &["rev-parse", &own]);
    let (manifest, bytes) = captured(&fixture, KEY);
    point(&store, &theirs, whole.trim());
    remove(&own);
    assert_eq!(ask(&fixture), exact);
    assert_eq!(fixture.ok(&EXPORT), exported);

    // Of the same size, so that only who reads it sees that it is another one.
    let other = String::from_utf8(bytes)
        .unwrap()
        .replacen(LINE, &LINE.to_uppercase(), 1);
    let damaged = session_commit(&store, &manifest, other.as_bytes());
    assert_eq!(ask(&fixture), exact);

    remove(&theirs);
    let of_own = ask(&fixture);
    assert_eq!(of_own.1, "unavailable damaged");
    point(&store, &theirs, damaged.as_str());
    remove(&own);
    assert_eq!(ask(&fixture), of_own);

    remove(&theirs);
    assert_eq!(ask(&fixture).1, "unavailable transcript not here");
    assert_ne!(fixture.run(&EXPORT).out, exported);
}

// REQ-QUERY-004, DECISIONS D79, ARCHITECTURE sections 5.7 and 7.1: Git is asked once which files the commit has, for the paths
// of all calls together, and not at all when there is no path to ask about. Without an answer nothing is claimed.
#[test]
fn git_is_asked_once_for_the_files_of_the_commit() {
    let (fixture, id) = fixture();
    let of = |path: &str| {
        wrote(KEY, "", "")
            .lines()
            .last()
            .unwrap()
            .replace("/work/f", path)
            + "\n"
    };
    let ask = |machine: &mut crate::machines::With<register_host::RealHost>| {
        let ran = run_on(&["why", "f:1"], machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        ran.out.lines().next().unwrap().to_string()
    };
    fixture.imported(&(header(KEY, "") + &of("/f")));
    fixture.ok(&["link", "HEAD", KEY]);
    let mut machine = watched(real(&fixture.code));
    assert_eq!(ask(&mut machine), "exact");
    assert!(
        !machine
            .calls
            .iter()
            .any(|call| call.contains("Code: git ls-tree "))
    );

    let more = ["/f", "/work/f", "/work/a b/f", "/work/f"].map(of).concat();
    fixture.imported(&(header(KEY, "") + &more));
    fixture.imported(&(header("my-agent:b", "") + &of("/c/f")));
    fixture.ok(&["link", "HEAD", "my-agent:b"]);
    let mut machine = watched(real(&fixture.code));
    assert_eq!(ask(&mut machine), "exact");
    let asked = machine.calls.iter();
    let asked =
        asked.filter(|call| call.contains(&format!("Code: git ls-tree -z --full-tree {id} ")));
    let asked: Vec<&String> = asked.collect();
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0].ends_with(" -- ./a b ./a b/f ./c ./c/f ./work ./work/a b ./work/a b/f ./work/f"),
        "{}",
        asked[0]
    );

    // A Git that cannot tell, as where a directory of the commit is missing. The call with the path of the file is still known.
    let failed = Output {
        status: 1,
        stdout: b"100644 blob 1\tx\0".to_vec(),
        stderr: Vec::new(),
    };
    let mut machine = watched(real(&fixture.code));
    machine.instead = vec![("Code: git ls-tree ", failed)];
    assert_eq!(ask(&mut machine), "exact");
    fixture.ok(&["unlink", "HEAD", KEY]);
    assert_eq!(ask(&mut machine), "candidate");
    machine.instead = Vec::new();
    assert_eq!(ask(&mut machine), "exact");

    // DECISIONS D84: from another commit the blame of the same line has two trees, and both have to be known.
    write(&format!("{}/g", fixture.code), b"g\n");
    git(&fixture.code, &["add", "g"]);
    git(&fixture.code, &["commit", "-q", "-m", "Another file"]);
    let head = fixture.id("HEAD");
    let asked = |machine: &crate::machines::With<register_host::RealHost>| {
        let calls = machine.calls.iter();
        let asked = calls.filter_map(|call| call.split_once("Code: git ls-tree -z --full-tree "));
        let ids = asked.map(|(_, rest)| rest.split(' ').next().unwrap().to_string());
        ids.collect::<Vec<String>>()
    };
    let mut machine = watched(real(&fixture.code));
    assert_eq!(ask(&mut machine), "exact");
    assert_eq!(asked(&machine), [id.clone(), head.clone()]);
    let mut machine = watched(real(&fixture.code));
    let ran = run_on(&["why", &id, "f:1"], &mut machine);
    assert!(ran.out.starts_with("exact\n"), "{}", ran.out);
    assert_eq!(asked(&machine), [id.as_str()]);
    for one in [&id, &head] {
        let failed = Output {
            status: 1,
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
        let mut machine = watched(real(&fixture.code));
        let command = format!("Code: git ls-tree -z --full-tree {one} ");
        machine.instead = vec![(command.leak(), failed)];
        assert_eq!(ask(&mut machine), "candidate");
    }
}

// REQ-QUERY-004, DECISIONS D79 and D84, ARCHITECTURE section 5.7: there is more to ask than what fits into one question. The
// user wants the last call, so an older one is left out for it.
#[test]
fn the_latest_calls_are_asked_for_first() {
    let (fixture, _) = fixture();
    let one = wrote(KEY, "", "");
    let line = one.lines().last().unwrap();
    let count = 600;
    let of = |number: usize| line.replace("/work/f", &format!("/{number:0>150}/f")) + "\n";
    let lines: String = (0..count).map(of).collect();
    fixture.imported(&(header(KEY, "") + &lines));
    fixture.ok(&["link", "HEAD", KEY]);
    let mut machine = watched(real(&fixture.code));
    let ran = run_on(&["why", "f:1"], &mut machine);
    let last = format!("  entry {count}, line {}\n", count + 1);
    assert!(
        ran.out.starts_with("exact\n") && ran.out.contains(&last),
        "{}",
        ran.out
    );
    // Not all of them were asked for.
    let mut calls = machine.calls.iter();
    let asked = calls
        .find(|call| call.contains("Code: git ls-tree "))
        .unwrap();
    assert!(!asked.contains(&format!(" ./{:0>150}/f", 0)));
}

// REQ-QUERY-004, REQ-NFR-008, DECISIONS D84: an ID in a transcript put a megabyte on the terminal. A program gets it whole.
#[test]
fn an_id_of_any_size() {
    let (fixture, _) = fixture();
    let transcript = |id: &str| {
        let line = |kind: &str, uuid: &str, content: &str| {
            format!(
                "{{\"type\":\"{kind}\",\"uuid\":\"{uuid}\",\"sessionId\":\"s-1\",\"cwd\":\"/work\",\"version\":\"2.1.0\",\"timestamp\":\"2023-11-03T10:00:00.000Z\",\"message\":{{\"id\":\"m-{uuid}\",\"role\":\"{kind}\",\"content\":{content}}}}}\n"
            )
        };
        let call = format!(
            "[{{\"type\":\"tool_use\",\"id\":\"{id}\",\"name\":\"Write\",\"input\":{{\"file_path\":\"/work/f\",\"content\":\"{LINE}\\n\"}}}}]"
        );
        let result = format!(
            "[{{\"type\":\"tool_result\",\"tool_use_id\":\"{id}\",\"is_error\":false,\"content\":\"x\"}}]"
        );
        line("assistant", "a-1", &call) + &line("user", "u-1", &result)
    };
    let whole = "i".repeat(64);
    let long = format!("i{}", "é".repeat(500_000));
    // Cut before the character that would be over 64 bytes.
    let cut = format!("i{}…", "é".repeat(31));
    for (id, shown) in [(&whole, &whole), (&long, &cut)] {
        fixture.imported(&transcript(id));
        fixture.ok(&["link", "HEAD", "claude-code:s-1"]);
        let (out, words, _) = ask(&fixture);
        assert_eq!(words, "exact claude-code:s-1");
        let expected = format!("  tool        Write  2023-11-03 10:00 UTC  entry 1, ID {shown}\n");
        assert!(out.contains(&expected), "{}", &out[..out.len().min(2_000)]);
        let json = fixture.run(&["why", "f:1", "--json"]).json();
        assert_eq!(text(json.get("tool").unwrap(), "entry"), *id);
    }
}

// REQ-QUERY-004, REQ-LINK-009: a link that somebody withdrew does not count, and a session that only the message names is no
// evidence. What else is known is a command away.
#[test]
fn a_session_without_a_link_is_not_looked_at() {
    let (fixture, _) = fixture();
    fixture.imported(&wrote(KEY, "", ""));
    fixture.ok(&["link", "HEAD", KEY]);
    assert_eq!(ask(&fixture).1, "exact my-agent:run_42");
    fixture.ok(&["unlink", "HEAD", KEY]);
    let (out, words, may_be) = ask(&fixture);
    assert_eq!((words.as_str(), may_be), ("unavailable no link", false));
    let none = "  reason      no link\n              No session is recorded for the commit.\n";
    assert!(out.contains(none), "{out}");

    write(
        &format!("{}/f", fixture.code),
        b"another line that is long\n",
    );
    let message = format!("Named\n\nAgent-Session: {KEY}\n");
    git(&fixture.code, &["commit", "-q", "-a", "-m", &message]);
    let id = fixture.id("HEAD");
    let (out, words, _) = ask(&fixture);
    assert_eq!(words, "unavailable no link");
    let named = format!(
        "  reason      no link\n              The commit message names a session that is not recorded for it: see 'gitregister show {id}'.\n"
    );
    assert!(out.contains(&named), "{out}");
}

// REQ-QUERY-004, REQ-QUERY-006: what a transcript does not say of a call has no member, and nothing is made up for it.
#[test]
fn a_call_that_says_little() {
    let (fixture, id) = fixture();
    fixture.imported(&wrote(KEY, "", ""));
    fixture.ok(&["link", "HEAD", KEY]);
    let (out, ..) = ask(&fixture);
    let short = &id[..12];
    assert_eq!(
        out,
        format!(
            "exact\n\nf:1\n  commit      {short}  Add it\n  session     my-agent:run_42  my-agent  2023-11-14 21:56 UTC  1 step in 0 s\n  tool        2023-11-14 21:56 UTC  entry 1, line 2\n  prompt      none before the call\n{PRINTS}"
        )
    );
    let json = fixture.run(&["why", "f:1", "--json"]).json();
    assert!(json.get("prompt").is_none());
    let tool = json.get("tool").unwrap().as_object().unwrap();
    let names: Vec<&str> = tool.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["at", "entry", "bytesLeftOut"]);
}

// REQ-QUERY-004, FORMATS section 8: an entry with an ID of its own is known by it, as in the document of `transcript`. A call
// of Claude Code that was refused wrote nothing.
#[test]
fn an_entry_with_an_id() {
    let (fixture, _) = fixture();
    let line = |kind: &str, uuid: &str, content: &str| {
        format!(
            "{{\"type\":\"{kind}\",\"uuid\":\"{uuid}\",\"sessionId\":\"s-1\",\"cwd\":\"/work\",\"version\":\"2.1.0\",\"timestamp\":\"2023-11-03T10:00:00.000Z\",\"message\":{{\"id\":\"m-{uuid}\",\"role\":\"{kind}\",\"content\":{content}}}}}\n"
        )
    };
    let call = |id: &str| {
        format!(
            "[{{\"type\":\"tool_use\",\"id\":\"{id}\",\"name\":\"Write\",\"input\":{{\"file_path\":\"/work/f\",\"content\":\"{LINE}\\n\"}}}}]"
        )
    };
    let result = |id: &str, is_error: bool| {
        format!(
            "[{{\"type\":\"tool_result\",\"tool_use_id\":\"{id}\",\"is_error\":{is_error},\"content\":\"x\"}}]"
        )
    };
    let first = line("user", "u-1", "\"Write the line\"");
    let refused =
        line("assistant", "a-1", &call("toolu_1")) + &line("user", "u-2", &result("toolu_1", true));
    let done = line("assistant", "a-2", &call("toolu_2"))
        + &line("user", "u-3", &result("toolu_2", false));
    let failed_later =
        line("assistant", "a-3", &call("toolu_3")) + &line("user", "u-4", &result("toolu_3", true));
    fixture.imported(&[first.as_str(), &refused].concat());
    fixture.ok(&["link", "HEAD", "claude-code:s-1"]);
    assert_eq!(ask(&fixture).1, "candidate no tool call matches");
    fixture.imported(&[first, refused, done, failed_later].concat());
    let (out, words, _) = ask(&fixture);
    assert_eq!(words, "exact claude-code:s-1");
    assert!(
        out.contains("  tool        Write  2023-11-03 10:00 UTC  entry 3, ID toolu_2\n"),
        "{out}"
    );
    let json = fixture.run(&["why", "f:1", "--json"]).json();
    assert_eq!(text(json.get("tool").unwrap(), "entry"), "toolu_2");
    assert_eq!(text(json.get("prompt").unwrap(), "entry"), "u-1");
}

// REQ-QUERY-004, REQ-NFR-007: a record that only a newer version can read could add a session, or say that a linked one
// started another. The answer says so.
#[test]
fn records_of_a_newer_version_are_said() {
    let other = key("codex:other").id().as_str().to_string();
    let entry = "{\"session\":\"codex:other\",\"t\":\"session\",\"v\":2}".to_string();
    let kind = "\nThe register has records of a kind that only a newer gitregister knows, so this may be incomplete: update to see everything.\n";
    for class in ["links", "sessions", "notes"] {
        let (fixture, id) = fixture();
        fixture.imported(&wrote(KEY, "", ""));
        fixture.ok(&["link", "HEAD", KEY]);
        let (out, words, may_be) = ask(&fixture);
        assert_eq!((words.as_str(), may_be), ("exact my-agent:run_42", false));
        assert!(out.ends_with(PRINTS), "{out}");
        let more = format!(
            "\nThere may be more to know of the commit's sessions: 'gitregister show {id}' says why.\n"
        );
        let (path, record, says) = match class {
            "links" => (
                format!("links/{id}"),
                format!("{{\"commit\":\"{id}\",\"t\":\"link\",\"v\":2}}"),
                more.as_str(),
            ),
            "sessions" => (format!("sessions/{other}"), entry.clone(), kind),
            _ => (
                format!("notes/{id}"),
                "{\"t\":\"note\",\"v\":1}".to_string(),
                kind,
            ),
        };
        fixture.plant(&[(&path, &record)]);
        let (out, words, may_be) = ask(&fixture);
        assert_eq!((words.as_str(), may_be), ("exact my-agent:run_42", true));
        assert!(out.contains(says), "{class} {out}");
    }
}

// REQ-QUERY-004, REQ-CAPTURE-010, REQ-NFR-005: which sessions the linked ones started is known from the whole ledger alone. When
// it is too large the answer says that they were not looked at.
#[test]
fn a_register_over_the_limits_is_said() {
    let (fixture, _) = fixture();
    fixture.imported(&(header(KEY, "") + "{\"kind\":\"prompt\",\"text\":\"Start one\"}\n"));
    fixture.imported(&wrote("my-agent:sub", "run_42", ""));
    fixture.ok(&["link", "HEAD", KEY]);
    let (_, words, may_be) = ask(&fixture);
    assert_eq!((words.as_str(), may_be), ("exact my-agent:sub", false));
    fixture.overfill();
    let (out, words, may_be) = ask(&fixture);
    assert_eq!(
        (words.as_str(), may_be),
        ("candidate no tool call matches", true)
    );
    let note = "\n\nThe register is too large to be read whole, so the sessions that these ones started were not looked at.\n";
    assert!(out.ends_with(note), "{out}");
    // What is linked is still found.
    fixture.ok(&["link", "HEAD", "my-agent:sub"]);
    assert_eq!(ask(&fixture).1, "exact my-agent:sub");
}

// REQ-QUERY-004, REQ-CAPTURE-005: a capture that takes the place of another at any point of the query does not make the
// transcript look as if it was never here.
#[test]
fn a_capture_during_the_query_is_waited_out() {
    let (fixture, _) = fixture();
    let fixture = Rc::new(fixture);
    let first = wrote(KEY, "", "");
    fixture.imported(&first);
    fixture.ok(&["link", "HEAD", KEY]);
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let mut machine = watched(real(&fixture.code));
    assert_eq!(run_on(&["why", "f:1"], &mut machine).status, 0);
    let is_git = |call: &&String| call.contains(": git ");
    let commands = machine.calls.iter().filter(is_git).count();
    let mut restarts = 0;
    for at in 1..=commands {
        copy(&start, &register);
        let mut machine = watched(real(&fixture.code));
        let (other, mut count) = (fixture.clone(), 0);
        let grown = format!("{first}{{\"kind\":\"prompt\",\"at\":1699999009,\"text\":\"More\"}}\n");
        machine.meanwhile = Some(Box::new(move |_| {
            count += 1;
            if count == at {
                other.imported(&grown);
            }
        }));
        let ran = run_on(&["why", "f:1"], &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{at}");
        assert!(ran.out.starts_with("exact\n"), "{at} {}", ran.out);
        restarts += usize::from(machine.calls.iter().filter(is_git).count() > commands);
    }
    assert!(restarts > 0);
}

// REQ-QUERY-004, REQ-INST-005: `git blame` takes a line in another form than this command, so the advice does not say "with the
// same arguments".
#[test]
fn the_advice_is_that_of_this_command() {
    let (fixture, _) = fixture();
    let failed = |stderr: &[u8]| Output {
        status: 128,
        stdout: Vec::new(),
        stderr: stderr.to_vec(),
    };
    let mut machine = watched(real(&fixture.code));
    machine.instead = vec![(" blame ", failed(b""))];
    let ran = run_on(&["why", "f:1"], &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert_eq!(
        ran.err,
        "gitregister: Git cannot blame 'f'. Run 'git blame' of the file to see why.\n"
    );
    let mut machine = watched(real(&fixture.code));
    machine.too_large = Some((" blame ", 0));
    let ran = run_on(&["why", "f:1"], &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert_eq!(
        ran.err,
        "gitregister: the blame of 'f' is too large to be read at once. Its lines are too long for this command.\n"
    );
    let mut machine = watched(real(&fixture.code));
    let answer = Output {
        status: 0,
        ..failed(b"")
    };
    machine.instead.push((" blame ", answer));
    let ran = run_on(&["why", "f:1"], &mut machine);
    assert_eq!(ran.status, 2);
    assert_eq!(
        ran.err,
        "gitregister: 'f' has 0 lines, so there is no line 1.\n"
    );
}

/// The transcripts of the tests of the readers.
fn transcripts() -> Vec<(Format, Vec<u8>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../adapters/tests/fixtures");
    let of = |(file, format): (&str, Format)| (format, std::fs::read(root.join(file)).unwrap());
    let files = [
        ("claude-code/2.1.356/main.jsonl", Format::ClaudeCodeJsonl),
        ("claude-code/2.1.356/crlf.jsonl", Format::ClaudeCodeJsonl),
        ("codex/0.179/main.jsonl", Format::CodexJsonl),
        ("antigravity/2026-12/main.jsonl", Format::AntigravityJsonl),
    ];
    let mut found = Vec::from(files.map(of));
    let nested = header(KEY, "")
        + "{\"kind\":\"tool\",\"tool\":{\"name\":\"Edit\",\"args\":{\"edits\":[{\"old\":\"one\\ntwo\",\"new\":\"+three\\r\\n+\\n\"},[[\"\\n\"]]]}},\"files\":[\"/work/f\",\"g\"]}\n";
    found.push((Format::GenericJsonl, nested.into_bytes()));
    found
}

// REQ-QUERY-004, REQ-NFR-008: whatever bytes the readers accept, the matcher has an answer for each call. A line that it finds
// stands in an argument, and what is no argument is no evidence.
#[test]
fn any_transcript_that_is_read_has_an_answer() {
    let transcripts = transcripts();
    let generate = |rng: &mut Rng, size: usize| {
        let (format, mut bytes) = rng.pick(&transcripts).clone();
        for _ in 0..size.saturating_sub(1) {
            let at = rng.below(bytes.len());
            match rng.below(4) {
                0 => bytes[at] = rng.next() as u8,
                1 => bytes[at] = *rng.pick(b"{}[]\",:\n\\0"),
                2 => drop(bytes.remove(at)),
                _ => {
                    let end = bytes.len().min(at + 1 + rng.below(200));
                    let part = bytes[at..end].to_vec();
                    let to = rng.below(bytes.len());
                    bytes.splice(to..to, part);
                }
            }
        }
        (format, bytes)
    };
    let [seen, taken, several] = [(); 3].map(|()| std::cell::Cell::new(0));
    let holds = |(format, bytes): &(Format, Vec<u8>)| {
        let known = Known {
            session: Some("s-1"),
            ..Known::default()
        };
        let Ok(entries) = entries_known(*format, bytes, Limits::TRANSCRIPT, known) else {
            return true;
        };
        entries.into_iter().all(|entry| {
            let args = entry.tool.as_ref().and_then(|tool| tool.args.as_ref());
            // Each text with the names of the members that it stands below, and whether the call takes it away.
            let mut strings: Vec<(bool, Vec<&str>, &str)> = Vec::new();
            let mut left = Vec::from_iter(args.map(|args| (false, Vec::new(), args)));
            while let Some((is_old, below, value)) = left.pop() {
                strings.extend(value.as_str().map(|text| (is_old, below.clone(), text)));
                let items = value.as_array().unwrap_or_default().iter();
                left.extend(items.map(|one| (is_old, below.clone(), one)));
                let members = value.as_object().unwrap_or_default();
                let is_delete =
                    |(name, one): &(String, Json)| name == "type" && one.as_str() == Some("delete");
                let is_old = is_old || members.iter().any(is_delete);
                left.extend(members.iter().map(|(name, one)| {
                    let plain = name.to_lowercase().replace('_', "");
                    let old = ["oldstring", "oldstr", "oldtext", "targetcontent"];
                    let below = [&below[..], &[name.as_str()]].concat();
                    (is_old || old.contains(&plain.as_str()), below, one)
                }));
            }
            let is_one = entry.files.iter().collect::<BTreeSet<_>>().len() == 1;
            entry.files.iter().all(|file| {
                let places = |args: &Json, files: &[String], lines: &[&str]| {
                    let block = Block::of(lines.iter().map(|line| line.as_bytes()));
                    let wanted = Wanted {
                        path: file,
                        block: &block,
                        committed: 0,
                    };
                    let call = Call {
                        files,
                        args: Some(args),
                        at: None,
                        has_failed: false,
                    };
                    let places = call.places(&wanted);
                    assert!(places.iter().all(|place| place.ends_with(file.as_str())));
                    places.contains(&file.as_str())
                };
                // The same for a call that says of these texts alone that it wrote them.
                let are_of = |is_meant: &dyn Fn(bool, &[&str]) -> bool, lines: &[&str]| {
                    let texts = strings
                        .iter()
                        .filter(|(is_old, below, _)| is_meant(*is_old, below))
                        .map(|(.., text)| Json::String(text.to_string()));
                    let args = Json::Array(texts.collect());
                    places(&args, std::slice::from_ref(file), lines)
                };
                strings.iter().all(|(is_old, _, text)| {
                    let mut lines: Vec<&str> = text.split('\n').collect();
                    if lines.last() == Some(&"") {
                        lines.pop();
                    }
                    seen.set(seen.get() + 1);
                    taken.set(taken.get() + usize::from(*is_old));
                    several.set(several.get() + usize::from(!is_one));
                    let is_given = are_of(
                        &|is_old, below| !is_old && (is_one || below.contains(&file.as_str())),
                        &lines,
                    );
                    let expected = is_given && !are_of(&|is_old, _| is_old, &lines);
                    let args = args.unwrap();
                    places(args, &entry.files, &lines) == expected
                        && !places(args, &entry.files, &["a line that is in none of them"])
                })
            })
        })
    };
    check(4_000, 6, generate, holds);
    assert!(seen.get() > 1_000, "{}", seen.get());
    assert!(taken.get() > 100, "{}", taken.get());
    assert!(several.get() > 100, "{}", several.get());
}
