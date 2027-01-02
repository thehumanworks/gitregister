//! Antigravity transcripts against fixtures and tables. The fixtures hold an invented conversation with the shapes that the
//! program wrote in December 2026: `main` as `transcript_full.jsonl` has them, `cut` as `transcript.jsonl` does. The facts and
//! the view were worked out by hand from the rules, not printed by this crate.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use register_adapters::{
    AdapterError, Entry, Facts, Format, Kind, Known, Limits, Moment, Status, client_of_path,
    detect, entries, entries_known, facts, facts_known, full_beside, own_directory,
    session_of_path, sub_sessions, transcript_folders, tried_files, write_view,
};
use register_core::detect::Custom;
use register_core::ids::CommitId;
use register_core::json::{Json, write};
use register_core::link;
use register_core::redaction::{Options, redact_transcript};
use support::{HEADER, difference, facts_json, links, manifest, parse_json};

const ANTIGRAVITY: Format = Format::AntigravityJsonl;
const LIMITS: Limits = Limits::TRANSCRIPT;
/// How many lines are looked at for the first object.
const HEAD: usize = 1000;
const ID: &str = "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5";
/// What a hook would say of the fixtures.
const KNOWN: Known<'_> = Known {
    session: Some(ID),
    path: Some("/me/.gemini/antigravity-cli/brain/x/.system_generated/logs/transcript.jsonl"),
    directory: Some("/work/garden"),
};
/// The least that a file needs.
const NAMED: Known<'_> = Known {
    session: Some("c"),
    path: None,
    directory: None,
};

fn read_from(directory: &str, name: &str) -> Vec<u8> {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let path = fixtures.join(directory).join(name);
    fs::read(path).unwrap_or_else(|_| panic!("cannot read {name}"))
}

fn read(name: &str) -> Vec<u8> {
    read_from("antigravity/2026-12", name)
}

fn facts_of(bytes: &[u8]) -> Facts {
    facts_known(ANTIGRAVITY, bytes, LIMITS, KNOWN).expect("a conversation")
}

fn entries_of(bytes: &[u8]) -> Vec<Entry> {
    let entries = entries_known(ANTIGRAVITY, bytes, LIMITS, KNOWN);
    entries.expect("a conversation").collect()
}

fn assert_expected(name: &str, got: &Json) -> Json {
    let expected = parse_json(&String::from_utf8(read(name)).unwrap());
    if let Some(place) = difference(got, &expected) {
        panic!("{name} differs at {place}");
    }
    expected
}

// REQ-CAPTURE-004
#[test]
fn the_fixture_has_the_expected_facts() {
    let bytes = read("main.jsonl");
    assert_eq!(detect(&bytes, LIMITS), Some(ANTIGRAVITY));
    assert_expected("main.facts.json", &facts_json(&facts_of(&bytes)));
}

// REQ-CAPTURE-006
#[test]
fn the_fixture_has_the_expected_view() {
    let bytes = read("main.jsonl");
    let mut view = String::new();
    let transcript = entries_known(ANTIGRAVITY, &bytes, LIMITS, KNOWN).unwrap();
    let manifest = manifest(&facts_of(&bytes));
    write_view(&manifest, &links(), Some(transcript), &mut view).unwrap();
    let expected = assert_expected("main.view.json", &parse_json(&view));
    assert!(view == write(&expected), "the view is not compact");
}

// REQ-CAPTURE-004: the file that has long texts cut and the arguments of calls as JSON in strings is the same evidence. Its
// view shows what was cut.
#[test]
fn the_file_that_is_cut_gives_the_same_facts_as_the_full_one() {
    let (full, cut) = (read("main.jsonl"), read("cut.jsonl"));
    assert_eq!(detect(&cut, LIMITS), Some(ANTIGRAVITY));
    assert!(facts_of(&full) == facts_of(&cut));
    let (full, cut) = (entries_of(&full), entries_of(&cut));
    assert_eq!(full.len(), cut.len());
    for (full, cut) in full.iter().zip(&cut) {
        assert_eq!((full.line, &full.id), (cut.line, &cut.id));
        assert!(full.files == cut.files);
    }
    let result = |entries: &[Entry]| entries[2].tool.as_ref().unwrap().result.clone().unwrap();
    assert_eq!(result(&full), "north\nrain\n");
    assert_eq!(result(&cut), "north\n<truncated 5 bytes>");
}

// REQ-CAPTURE-004: a file that went through a program that writes other line ends.
#[test]
fn line_ends_with_a_carriage_return_change_nothing() {
    let plain = String::from_utf8(read("main.jsonl")).unwrap();
    let other = plain.replace('\n', "\r\n");
    assert!(facts_of(plain.as_bytes()) == facts_of(other.as_bytes()));
    assert!(entries_of(plain.as_bytes()) == entries_of(other.as_bytes()));
}

/// A line at as many seconds as its number.
fn line(index: u64, kind: &str, members: &str) -> String {
    format!(
        r#"{{"step_index":{index},"source":"MODEL","type":"{kind}","status":"DONE","created_at":"1970-01-01T00:00:{index:02}Z"{members}}}"#
    )
}

fn prompt(index: u64, text: &str) -> String {
    line(index, "USER_INPUT", &format!(r#","content":{text:?}"#))
}

fn plan(index: u64, members: &str) -> String {
    line(index, "PLANNER_RESPONSE", members)
}

/// A response with these calls and no text.
fn calls(index: u64, calls: &[&str]) -> String {
    plan(index, &format!(r#","tool_calls":[{}]"#, calls.join(",")))
}

fn result(index: u64, members: &str) -> String {
    line(index, "GENERIC", members)
}

fn file(lines: &[&str]) -> Vec<u8> {
    lines.join("\n").into_bytes()
}

/// The entries, and how many lines are none.
fn read_lines(lines: &[&str]) -> (Vec<Entry>, u64) {
    let bytes = file(lines);
    let mut entries = entries_known(ANTIGRAVITY, &bytes, LIMITS, NAMED).expect("a conversation");
    let found = entries.by_ref().collect();
    (found, entries.other_lines())
}

fn at(seconds: u64) -> Option<Moment> {
    Moment::from_seconds(seconds)
}

const RUN: &str = r#"{"name":"run_command","args":{"CommandLine":"ls"}}"#;
const START: &str = r#"{"step_index":0,"source":"s","type":"t","created_at":"x"}"#;

/// ID, status, end and result of each call.
type Ended<'a> = (&'a str, Status, Option<u64>, Option<&'a str>);

fn assert_ended(lines: &[&str], expected: &[Ended<'_>], other_lines: u64) {
    let (entries, others) = read_lines(lines);
    let tools = entries.iter().filter(|entry| entry.kind == Kind::Tool);
    let got: Vec<Ended<'_>> = tools
        .map(|entry| {
            let tool = entry.tool.as_ref().unwrap();
            let end = entry.end.map(Moment::seconds);
            let id = entry.id.as_deref().unwrap();
            (id, tool.status, end, tool.result.as_deref())
        })
        .collect();
    assert_eq!(got, expected);
    assert_eq!(others, other_lines);
}

// REQ-CAPTURE-004: FORMATS section 5.5, a result belongs to the oldest call that has none.
#[test]
fn results_go_to_the_calls_in_their_order() {
    let two = calls(1, &[RUN, RUN]);
    let one = calls(4, &[RUN]);
    let [a, b, c, d] = [(2, "a"), (3, "b"), (5, "c"), (6, "d")]
        .map(|(index, text)| result(index, &format!(r#","content":"{text}""#)));
    let (done, open) = (Status::Success, Status::Unknown);
    assert_ended(
        &[&two, &a, &b, &one, &c],
        &[
            ("step-1-0", done, Some(2), Some("a")),
            ("step-1-1", done, Some(3), Some("b")),
            ("step-4-0", done, Some(5), Some("c")),
        ],
        0,
    );
    // One result is missing, and nothing says of which call. Neither gets the one that came, and no later call is moved.
    assert_ended(
        &[&two, &a, &one, &c, &d],
        &[
            ("step-1-0", open, Some(4), None),
            ("step-1-1", open, Some(4), None),
            ("step-4-0", done, Some(5), Some("c")),
        ],
        2,
    );
    // The same at the end of the file, where nothing ended the waiting.
    let both = [
        ("step-1-0", open, None, None),
        ("step-1-1", open, None, None),
    ];
    assert_ended(&[&two, &a], &both, 1);
    assert_ended(&[&two], &both, 0);
    // A result too many is an other line, and is not kept for a later call.
    assert_ended(
        &[START, &a, &one, &c, &d],
        &[("step-4-0", done, Some(5), Some("c"))],
        3,
    );
    // What is no object with a name is no call: it waits for no result and has no number.
    let odd = [
        "7",
        "null",
        "[]",
        "{}",
        r#"{"name":7}"#,
        RUN,
        r#"{"args":{}}"#,
        r#"{"name":""}"#,
    ];
    assert_ended(
        &[&calls(1, &odd), &a, &b],
        &[
            ("step-1-0", done, Some(2), Some("a")),
            ("step-1-1", done, Some(3), Some("b")),
        ],
        0,
    );
    assert_ended(&[&calls(1, &odd[..5]), &a], &[], 2);
}

// REQ-CAPTURE-004: FORMATS section 5.5, a call waits no longer than the next line of a response or a prompt, whatever that
// line says, and any other line changes nothing.
#[test]
fn a_response_or_a_prompt_ends_the_waiting() {
    let call = calls(1, &[RUN]);
    let done = result(3, "");
    let ended = ("step-1-0", Status::Success, Some(3), None);
    let open = ("step-1-0", Status::Unknown, Some(2), None);
    for (between, others) in [
        (prompt(2, "a"), 1),
        (plan(2, r#","content":"a""#), 1),
        // Three that are no entry.
        (line(2, "USER_INPUT", ""), 2),
        (plan(2, ""), 2),
        (plan(2, r#","thinking":"t""#), 2),
    ] {
        assert_ended(&[&call, &between, &done], &[open], others);
        // Without a time of its own it ended the call all the same, before the next line that has one.
        let timeless = without_time(&between);
        let later = (open.0, open.1, Some(3), None);
        assert_ended(&[&call, &timeless, &done], &[later], others);
        let earlier = (open.0, open.1, Some(1), None);
        assert_ended(&[&call, &timeless], &[earlier], others - 1);
    }
    for between in [
        line(2, "ERROR_MESSAGE", r#","error":"e""#),
        line(2, "ANOTHER", ""),
        // A line of a type that is not read has no place in the order.
        line(9, "ERROR_MESSAGE", "").replace(":9,", ":18446744073709551615,"),
        // Its number goes back, so it does not count.
        plan(1, ""),
        prompt(0, "a"),
        "no JSON".to_string(),
    ] {
        assert_ended(&[&call, &between, &done], &[ended], 1);
    }
}

/// Whether a commit in `/w` at each of these seconds is linked to the conversation that worked there.
fn linked(lines: &[&str], seconds: &[u64]) -> Vec<bool> {
    let known = Known {
        directory: Some("/w"),
        ..NAMED
    };
    let facts = facts_known(ANTIGRAVITY, &file(lines), LIMITS, known).unwrap();
    let is_linked = |seconds: &u64| {
        let calls = facts.calls.items.iter().map(|call| link::Call {
            start: call.start,
            end: call.end,
            cwd: call.cwd.as_deref(),
            commits: link::commits(call.command.as_deref().unwrap()),
            output: call.output.as_ref(),
        });
        let session = link::Session {
            calls: calls.collect(),
            last: facts.times.map(|times| times.ended),
            ..link::Session::default()
        };
        let commit = link::Commit {
            id: CommitId::new(&"1".repeat(40)).unwrap(),
            time: at(*seconds).unwrap().time().unwrap(),
            worktree: "/w",
            others: Vec::new(),
            changed: BTreeMap::new(),
        };
        let markers = BTreeMap::new();
        let sessions = BTreeMap::from([(facts.session.clone(), session)]);
        let observer = link::Observer::Hook { markers };
        let decided = link::decide(&commit, &sessions, &observer, commit.time).unwrap();
        decided[&facts.session].is_ok()
    };
    seconds.iter().map(is_linked).collect()
}

/// A call of `git commit`.
fn commit() -> String {
    RUN.replace("ls", "git commit -m x")
}

// REQ-LINK-007, REQ-LINK-008: the result of a call before is missing, and `git commit` failed. The call is over with its own
// result, so a commit that a person makes later is not taken for one of the session.
#[test]
fn a_failed_commit_after_a_missing_result_is_no_evidence() {
    let failed = result(4, r#","error":"nothing to commit""#);
    let later = plan(9, r#","content":"a""#);
    let [before, call] = [calls(1, &[RUN]), calls(3, &[&commit()])];
    let lines = [&before, &call, &failed, &later].map(String::as_str);
    let (entries, _) = read_lines(&lines);
    let status = |entry: &Entry| entry.tool.as_ref().map(|tool| tool.status);
    let statuses: Vec<_> = entries.iter().map(status).collect();
    let expected = [Some(Status::Unknown), Some(Status::Failure), None];
    assert_eq!(statuses, expected);
    // While it ran nothing tells the two apart.
    let expected = [false, true, true, false, false];
    assert_eq!(linked(&lines, &[2, 3, 4, 5, 9]), expected);
}

// REQ-LINK-007, REQ-LINK-008: a call whose result is missing is over when the conversation goes on, and does not claim what
// is committed in the rest of it.
#[test]
fn a_commit_without_a_result_ends_with_the_next_response() {
    let call = calls(1, &[&commit()]);
    let [next, prompted] = [plan(5, r#","content":"a""#), prompt(5, "a")];
    let last = plan(6, r#","content":"b""#).replace("00:00:06Z", "00:10:00Z");
    for next in [&next, &prompted] {
        let decided = linked(&[&call, next, &last], &[0, 3, 5, 6, 100, 600]);
        assert_eq!(decided, [false, true, true, false, false, false]);
    }
    // Of two calls with one result neither is known to have ended before.
    let two = calls(1, &[&commit(), RUN]);
    let one = result(2, r#","content":"a""#);
    let decided = linked(&[&two, &one, &next, &last], &[3, 6]);
    assert_eq!(decided, [true, false]);
}

/// The line, whose time cannot be read.
fn without_time(line: &str) -> String {
    line.replace(r#""created_at":"1"#, r#""created_at":"on 1"#)
}

// REQ-LINK-007, REQ-LINK-008: a call that ended has an end, also when the line that ended it has no time. It does not reach
// to the end of the session.
#[test]
fn a_call_that_ended_without_a_time_does_not_claim_the_rest() {
    let call = calls(1, &[&commit()]);
    let next = plan(6, r#","content":"b""#);
    let last = plan(7, r#","content":"c""#).replace("00:00:07Z", "00:10:00Z");
    let seconds = [0, 1, 3, 6, 7, 9, 20, 100, 600];
    for ending in [
        plan(5, r#","content":"a""#),
        prompt(5, "a"),
        result(5, r#","content":"a""#),
    ] {
        let ending = without_time(&ending);
        let expected = [false, true, true, true, false, false, false, false, false];
        assert_eq!(linked(&[&call, &ending, &next, &last], &seconds), expected);
        // Nothing later has a time, so the last one before it counts.
        let quiet = without_time(&next);
        for lines in [&[&call, &ending][..], &[&call, &ending, &quiet]] {
            let lines: Vec<&str> = lines.iter().map(|line| line.as_str()).collect();
            assert_eq!(
                linked(&lines, &[0, 1, 2, 9, 600]),
                [false, true, false, false, false]
            );
        }
    }
}

// REQ-CAPTURE-004: FORMATS section 5.5, the end of a call whose result or next line has no time.
#[test]
fn an_end_without_a_time_is_the_next_time_there_is() {
    let (done, open) = (Status::Success, Status::Unknown);
    let two = calls(1, &[RUN, RUN]);
    let [a, b] = [2, 3].map(|index| result(index, ""));
    let [no_a, no_b] = [&a, &b].map(|line| without_time(line));
    let both = |status, first, second| {
        [
            ("step-1-0", status, first, None),
            ("step-1-1", status, second, None),
        ]
    };
    assert_ended(&[&two, &no_a, &b], &both(done, Some(3), Some(3)), 0);
    assert_ended(&[&two, &a, &no_b], &both(done, Some(2), Some(2)), 0);
    assert_ended(
        &[&two, &no_a, &no_b, &prompt(9, "a")],
        &both(done, Some(9), Some(9)),
        0,
    );
    assert_ended(&[&two, &no_a, &no_b], &both(done, Some(1), Some(1)), 0);
    // It ended nothing: the calls wait at the end of the file.
    assert_ended(&[&two, &no_a], &both(open, None, None), 1);
    // Lines that do not count are not asked, whether they stand after the end or before it.
    let one = calls(1, &[RUN]);
    let other = line(4, "ERROR_MESSAGE", "");
    let back = prompt(1, "a").replace(":01Z", ":05Z");
    let end = |at| [("step-1-0", done, at, None)];
    assert_ended(
        &[&one, &no_a, &other, &back, &prompt(8, "a")],
        &end(Some(8)),
        2,
    );
    assert_ended(&[&one, &other, &back, &no_a], &end(Some(1)), 2);
    // No line has a time.
    assert_ended(&[&without_time(&one), &no_a], &end(None), 0);
    assert_ended(
        &[&prompt(0, "a"), &without_time(&one), &no_a],
        &end(Some(0)),
        0,
    );
    // A line past the limit is no part of the transcript.
    let bytes = file(&[&one, &no_a, &b]);
    for (lines, end) in [(3, 3), (2, 1)] {
        let limits = Limits { lines, ..LIMITS };
        let mut entries = entries_known(ANTIGRAVITY, &bytes, limits, NAMED).unwrap();
        let call = entries.next().unwrap();
        assert_eq!(call.end.map(Moment::seconds), Some(end));
    }
    // A year that no record can hold is no time.
    let far = a.replace("1970", "6000");
    assert_ended(&[&one, &far, &b], &end(Some(3)), 1);
}

// REQ-CAPTURE-004: FORMATS section 5.5, how a call ended.
#[test]
fn a_call_ends_as_its_result_says() {
    let call = calls(1, &[RUN]);
    let failed = r#""status":"ERROR""#;
    for (members, status, text) in [
        (r#","content":"a""#, Status::Success, Some("a")),
        (r#","content":"""#, Status::Success, None),
        (r#","content":"","error":"e""#, Status::Failure, Some("e")),
        ("", Status::Success, None),
        (r#","error":null"#, Status::Success, None),
        (r#","error":"""#, Status::Success, None),
        (r#","error":"e""#, Status::Failure, Some("e")),
        (r#","error":{"code":1}"#, Status::Failure, None),
        (r#","content":"a","error":"e""#, Status::Failure, Some("a")),
        (
            r#","content":["a"],"error":"e""#,
            Status::Failure,
            Some("e"),
        ),
    ] {
        let done = result(2, members);
        assert_ended(&[&call, &done], &[("step-1-0", status, Some(2), text)], 0);
        let broken = done.replace(r#""status":"DONE""#, failed);
        let expected = ("step-1-0", Status::Failure, Some(2), text);
        assert_ended(&[&call, &broken], &[expected], 0);
    }
    // Without a time it has ended all the same, and nothing later says when.
    let timeless = result(2, "").replace("created_at", "created");
    let expected = ("step-1-0", Status::Success, Some(1), None);
    assert_ended(&[&call, &timeless], &[expected], 0);
}

// REQ-LINK-008, REQ-CAPTURE-004: a commit in the second of its call is in the call, from its start to its end.
#[test]
fn a_command_is_a_shell_call() {
    let args = |args: &str| {
        let call = format!(r#"{{"name":"run_command","args":{args}}}"#);
        let mut lines = read_lines(&[&calls(1, &[&call]), &result(1, "")]).0;
        assert_eq!(lines.len(), 1);
        let call = lines.remove(0);
        assert!(call.shell);
        call.tool.unwrap().args.map(|args| write(&args))
    };
    for (given, expected) in [
        (r#"{"CommandLine":"ls"}"#, r#"{"command":"ls"}"#),
        // As the file that is cut has it.
        (
            r#"{"CommandLine":"\"ls \\\"a\\\"\""}"#,
            r#"{"command":"ls \"a\""}"#,
        ),
        // No JSON, because its end was cut.
        (r#"{"CommandLine":"\"ls a"}"#, r#"{"command":"\"ls a"}"#),
        (r#"{"CommandLine":"\"a\" b"}"#, r#"{"command":"\"a\" b"}"#),
        // Only a text in quotes is one: the command `7` is no number.
        (r#"{"CommandLine":"7"}"#, r#"{"command":"7"}"#),
        (
            r#"{"Wait":5,"command":"no","CommandLine":"ls","Cwd":"/x"}"#,
            r#"{"command":"ls","Wait":5,"Cwd":"/x"}"#,
        ),
        // Of another shape: it is shown as it is, and there is no command.
        (r#"{"CommandLine":["ls"]}"#, r#"{"CommandLine":["ls"]}"#),
        // All of them as JSON in one string.
        (
            r#""{\"CommandLine\":\"ls\",\"Wait\":5}""#,
            r#"{"command":"ls","Wait":5}"#,
        ),
        (r#""{}""#, "{}"),
    ] {
        assert_eq!(args(given).as_deref(), Some(expected), "{given}");
    }
    // What is no object, and no JSON of one, is a call without arguments.
    for none in [
        r#""ls""#,
        r#""{\"CommandLine\":\"ls""#,
        r#""[1]""#,
        r#""""#,
        r#"["ls"]"#,
        "7",
        "null",
    ] {
        assert_eq!(args(none), None, "{none}");
    }

    let same_second = result(2, r#","content":"[main 3f78685] x""#).replace(":02Z", ":01Z");
    let bytes = file(&[&calls(1, &[RUN]), &same_second]);
    let facts = facts_known(ANTIGRAVITY, &bytes, LIMITS, NAMED).unwrap();
    let [call] = facts.calls.items.as_slice() else {
        panic!("one call");
    };
    assert_eq!(call.command.as_deref(), Some("ls"));
    assert_eq!(
        (call.start, call.end),
        (at(1).unwrap().time(), at(1).unwrap().time())
    );
    assert_eq!(call.output.as_ref().unwrap().iter().count(), 1);
    assert!(call.cwd.is_none());

    // Any other tool is no shell call, whatever its arguments are.
    let other = RUN.replace("run_command", "read_file");
    let entries = read_lines(&[&calls(1, &[&other])]).0;
    assert!(!entries[0].shell);
    let args = entries[0].tool.as_ref().unwrap().args.as_ref().unwrap();
    assert_eq!(write(args), r#"{"CommandLine":"ls"}"#);
}

// REQ-LINK-008: a file that was written is evidence. FORMATS section 5.5: when its result has no
// error. A relative path stays as it stands, because `register.exclude` has to see it.
#[test]
fn an_edit_wrote_its_file_when_it_succeeded() {
    let files = |name: &str, args: &str, end: &[&str]| {
        let call = calls(1, &[&format!(r#"{{"name":"{name}","args":{args}}}"#)]);
        let lines = [&[call.as_str()], end].concat();
        read_lines(&lines).0.remove(0).files
    };
    let (done, failed) = (result(2, ""), result(2, r#","error":"e""#));
    let absolute = r#"{"Path":"/w/a"}"#;
    let quoted = r#"{"Path":"\"/w/a\""}"#;
    for path in [absolute, quoted] {
        assert_eq!(files("edit_file", path, &[&done]), ["/w/a"]);
        assert_eq!(files("edit_file", path, &[&failed]), [""; 0]);
        // Nothing says that it was written.
        assert_eq!(files("edit_file", path, &[]), [""; 0]);
        assert_eq!(files("read_file", path, &[&done]), [""; 0]);
        assert_eq!(files("run_command", path, &[&done]), [""; 0]);
    }
    for relative in [
        r#"{"Path":"a/../b"}"#,
        r#"{"Path":"\"a/../b\""}"#,
        r#""{\"Path\":\"a/../b\"}""#,
    ] {
        assert_eq!(files("edit_file", relative, &[&done]), ["a/../b"]);
        assert_eq!(files("edit_file", relative, &[&failed]), [""; 0]);
        assert_eq!(files("edit_file", relative, &[]), [""; 0]);
    }
    // The rest of it was cut.
    let cut = r#"{"Path":"\"private/x"}"#;
    assert_eq!(files("edit_file", cut, &[&done]), ["private/x"]);
    for (path, read) in [
        // As in a string.
        (r#""priv\u00e9/x"#, "privé/x"),
        (r#""\u00C9\/a\\b\"c\ud83d\ude00d"#, "É/a\\b\"c😀d"),
        (r#""\b\f\n\r\t."#, "\u{8}\u{c}\n\r\t."),
        // Broken by the cut.
        (r#""a\"#, "a"),
        (r#""a\u"#, "a"),
        (r#""a\u0"#, "a"),
        (r#""a\u00e"#, "a"),
        (r#""a\ud83d"#, "a"),
        (r#""a\ud83d\"#, "a"),
        (r#""a\ud83d\ude0"#, "a"),
        // Half of a pair is no character, wherever it stands. What comes after it is read.
        (r#""a\ud83d/b"#, "a/b"),
        (r#""a\ude00/b"#, "a/b"),
        (r#""a\ud83d\u00e9"#, "aé"),
        (r#""a\ud83d\ud83d\ude00"#, "a😀"),
        (r#""a\u00éb"#, "aéb"),
        (r#""a\u+123"#, "a+123"),
        // No escape of JSON.
        (r#""a\x\u00e9"#, "a\\xé"),
        (r#"""#, ""),
        // Not cut: it does not begin with a quote, or is whole.
        (r"a\u00e9", r"a\u00e9"),
        (r#""a\u00e9""#, "aé"),
    ] {
        let args = Json::Object(vec![("Path".to_string(), Json::String(path.to_string()))]);
        let args = write(&args);
        assert_eq!(files("edit_file", &args, &[&done]), [read], "{path}");
    }
    let broken = done.replace(r#""status":"DONE""#, r#""status":"ERROR""#);
    assert_eq!(files("edit_file", absolute, &[&broken]), [""; 0]);
    for args in [r#"{"Path":7}"#, r#"{"path":"/w/a"}"#, "null"] {
        assert_eq!(files("edit_file", args, &[&done]), [""; 0], "{args}");
    }
}

// REQ-CAPTURE-006: what was said, each with the time and the number of its line.
#[test]
fn texts_are_prompts_and_responses() {
    let lines = [
        prompt(0, "a"),
        prompt(1, ""),
        line(2, "USER_INPUT", r#","content":["a"]"#),
        plan(3, r#","content":"b""#),
        plan(4, r#","content":"""#),
        plan(5, r#","content":7"#),
        plan(6, r#","thinking":"t","input_tokens":5"#),
        plan(7, r#","tool_calls":[]"#),
        plan(8, r#","tool_calls":{"name":"x"}"#),
        line(9, "ERROR_MESSAGE", r#","error":"e""#),
        line(10, "ANOTHER", r#","content":"c""#),
        plan(11, &format!(r#","content":"d","tool_calls":[{RUN},{RUN}]"#)),
    ];
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let (entries, others) = read_lines(&lines);
    let got: Vec<_> = entries
        .iter()
        .map(|entry| {
            let id = entry.id.as_deref().unwrap();
            assert!(entry.cwd.is_none());
            let has_tool = entry.tool.is_some();
            assert_eq!(has_tool, entry.kind == Kind::Tool);
            (entry.line, id, entry.kind, entry.at, entry.text.as_deref())
        })
        .collect();
    let expected = [
        (1, "step-0", Kind::Prompt, at(0), Some("a")),
        (2, "step-1", Kind::Prompt, at(1), Some("")),
        (4, "step-3", Kind::Response, at(3), Some("b")),
        (12, "step-11", Kind::Response, at(11), Some("d")),
        (12, "step-11-0", Kind::Tool, at(11), None),
        (12, "step-11-1", Kind::Tool, at(11), None),
    ];
    assert_eq!(got, expected);
    assert_eq!(others, 8);
}

// REQ-CAPTURE-004: FORMATS section 5.5, the order of the lines is that of their numbers.
#[test]
fn a_line_that_goes_back_is_no_entry() {
    let ids = |lines: &[&str]| {
        let (entries, others) = read_lines(lines);
        let ids: Vec<String> = entries.into_iter().filter_map(|entry| entry.id).collect();
        (ids.join(" "), others)
    };
    let says = |index| prompt(index, "a");
    let [p2, p3, p5, p9] = [2, 3, 5, 9].map(says);
    assert_eq!(ids(&[&p2, &p9]), ("step-2 step-9".to_string(), 0));
    assert_eq!(ids(&[&p2, &p2, &p3]), ("step-2 step-3".to_string(), 1));
    // It takes nothing from the lines after it, and does not begin the order anew.
    let back = ids(&[&p5, &p2, &p3, &p9]);
    assert_eq!(back, ("step-5 step-9".to_string(), 2));
    // One of a type that is read has its place in the order, also when it is no entry.
    for silent in [line(5, "USER_INPUT", ""), plan(5, ""), result(5, "")] {
        assert_eq!(ids(&[&p2, &silent, &p3]), ("step-2".to_string(), 2));
    }
    // Any other has none, nor has one without a number of 64 bits.
    let [unknown, error] = ["ANOTHER", "ERROR_MESSAGE"].map(|kind| line(5, kind, ""));
    for odd in [
        error.replace(":5,", ":18446744073709551615,"),
        unknown.clone(),
        p5.replace("step_index", "step"),
        p5.replace(":5,", ":-5,"),
        p5.replace(":5,", ":5.0,"),
        p5.replace(":5,", ":18446744073709551616,"),
        p5.replace(":5,", ":\"5\","),
        p5.replace("type", "kind"),
        "[]".to_string(),
        "no JSON".to_string(),
    ] {
        assert_eq!(ids(&[&p2, &odd, &p3]), ("step-2 step-3".to_string(), 1));
    }
    // Neither a call nor a result of such a line counts.
    let (two, back) = (calls(4, &[RUN, RUN]), calls(3, &[RUN]));
    let late = result(4, r#","content":"late""#);
    let [done, last] = [6, 7].map(|index| result(index, ""));
    assert_ended(
        &[&two, &back, &late, &done, &last],
        &[
            ("step-4-0", Status::Success, Some(6), None),
            ("step-4-1", Status::Success, Some(7), None),
        ],
        2,
    );
}

// REQ-CAPTURE-006: the tokens of a line stand once, on its response or else on its first call.
#[test]
fn the_tokens_stand_on_the_first_entry_of_their_line() {
    let tokens = |members: &str| {
        let entries = read_lines(&[START, &plan(1, members)]).0;
        entries.iter().map(|entry| entry.tokens).collect::<Vec<_>>()
    };
    let both = r#","input_tokens":7,"output_tokens":5,"cache_read_tokens":100"#;
    let two = format!(r#","tool_calls":[{RUN},{RUN}]"#);
    let text = r#","content":"a""#;
    assert_eq!(tokens(&[both, text].concat()), [Some(12)]);
    assert_eq!(tokens(&[both, &two].concat()), [Some(12), None]);
    let all = tokens(&[both, text, &two].concat());
    assert_eq!(all, [Some(12), None, None]);
    assert_eq!(tokens(text), [None]);
    for (stated, expected) in [
        (r#","input_tokens":7"#, Some(7)),
        (r#","output_tokens":5,"input_tokens":"7""#, Some(5)),
        (r#","cache_read_tokens":100"#, None),
        (
            r#","input_tokens":18446744073709551615,"output_tokens":1"#,
            Some(u64::MAX),
        ),
    ] {
        assert_eq!(tokens(&[stated, text].concat()), [expected], "{stated}");
    }
    // Those of a line that is no entry count for the session.
    let thought = r#","thinking":"t""#;
    assert_eq!(tokens(&[both, thought].concat()), []);
    let sum = |lines: &[&str]| {
        let facts = facts_known(ANTIGRAVITY, &file(lines), LIMITS, NAMED);
        facts.unwrap().tokens
    };
    let [silent, quiet] = [plan(1, &[both, thought].concat()), plan(1, thought)];
    let said = plan(2, &[both, text].concat());
    assert_eq!(sum(&[&silent]), Some(12));
    assert_eq!(sum(&[&silent, &said, &silent]), Some(24));
    assert_eq!(sum(&[&quiet]), None);
    let much = silent.replace(":7,", ":18446744073709551615,");
    assert_eq!(sum(&[&much, &said]), Some((1 << 53) - 1));
}

// REQ-QUERY-001: the program puts what a person typed between tags and adds what it knows itself.
#[test]
fn the_title_and_the_first_prompt_are_what_a_person_typed() {
    let began = |texts: &[&str]| {
        let lines: Vec<String> = (0..).zip(texts).map(|(n, text)| prompt(n, text)).collect();
        let bytes = lines.join("\n");
        let facts = facts_known(ANTIGRAVITY, bytes.as_bytes(), LIMITS, NAMED).unwrap();
        let prompt = facts.prompt.map(|prompt| prompt.start().to_string());
        (facts.title, prompt)
    };
    let both = |title: &str, prompt: &str| (Some(title.to_string()), Some(prompt.to_string()));
    let request =
        "<USER_REQUEST>\na\nb\n</USER_REQUEST>\n<ADDITIONAL_METADATA>x</ADDITIONAL_METADATA>";
    assert_eq!(began(&[request]), both("a b", "a\nb"));
    assert_eq!(began(&["a", request]), both("a", "a"));
    // Its end was cut.
    assert_eq!(began(&["<USER_REQUEST>a <tr"]), both("a <tr", "a <tr"));
    // The first one that says something to a person, and only one that begins so.
    let empty = "<USER_REQUEST>\n</USER_REQUEST>x";
    let skipped = [empty, "", "<x>y</x>", "<USER_REQUEST><x>", "c", "d"];
    assert_eq!(began(&skipped), both("c", "c"));
    let inside = "a <USER_REQUEST>b</USER_REQUEST>";
    assert_eq!(began(&[inside]), both(inside, inside));
    assert_eq!(began(&[empty]), (None, None));
    // The entry has the whole text.
    let entries = read_lines(&[&prompt(0, request)]).0;
    assert_eq!(entries[0].text.as_deref(), Some(request));
}

fn path(id: &str) -> String {
    format!("/me/.gemini/antigravity/brain/{id}/.system_generated/logs/transcript.jsonl")
}

// REQ-CAPTURE-004, DECISIONS D60: the ID stands in the path and nowhere else.
#[test]
fn the_folder_of_a_conversation_names_it() {
    let usual = path(ID);
    let found = |path: &str| session_of_path(path).unwrap();
    assert_eq!(found(&usual), ID);
    // One conversation has one key.
    assert_eq!(found(&path(&ID.to_uppercase())), ID);
    let full = usual.replace("transcript", "transcript_full");
    assert_eq!(found(&full), ID);
    let relative = format!("{ID}/.system_generated/logs/x");
    assert_eq!(found(&relative), ID);
    for wrong in [
        usual.replace("/logs/", "/log/"),
        usual.replace("/logs/", "/"),
        usual.replace("/logs/", "/logs/chunks/"),
        usual.replace(".system_generated", "system_generated"),
        usual.replace("/transcript.jsonl", ""),
        path("notes"),
        path(""),
        path(&ID.replace('-', "")),
        path(&ID[1..]),
        path(&format!("{ID}0")),
        path(&format!("{ID}-0000")),
        path(&ID.replace('f', "g")),
        // The groups have other lengths.
        path("5f0c1d2-e3a4b-4c5d-8e6f-708192a3b4c5"),
        format!("/{ID}"),
        ID.to_string(),
        String::new(),
    ] {
        assert_eq!(session_of_path(&wrong), None, "{wrong}");
    }
}

// REQ-CAPTURE-006: FORMATS section 5.5, the client is the program whose folder the file lies in.
#[test]
fn the_folder_of_the_program_names_the_client() {
    for (path, client) in [
        ("/me/.gemini/antigravity-cli/brain/x/t", Some("cli")),
        ("/me/.gemini/antigravity-ide/brain/x/t", Some("ide")),
        ("/me/.gemini/antigravity/brain/x/t", Some("app")),
        ("antigravity/t", Some("app")),
        ("/antigravity/.gemini/antigravity-cli/t", Some("cli")),
        ("/me/.gemini/antigravity-web/t", None),
        ("/me/my-antigravity/t", None),
        // The file itself is no folder.
        ("/me/antigravity", None),
        ("", None),
    ] {
        assert_eq!(client_of_path(path), client, "{path}");
        let known = Known {
            path: Some(path),
            ..NAMED
        };
        let facts = facts_known(ANTIGRAVITY, START.as_bytes(), LIMITS, known).unwrap();
        let provider = facts.provider;
        assert_eq!(
            (provider.kind(), provider.agent()),
            ("antigravity", Some("antigravity"))
        );
        assert_eq!((provider.model(), provider.version()), (None, None));
        assert_eq!(provider.client(), client);
    }
}

// REQ-CAPTURE-004: FORMATS section 5.5, the full file is beside the one that is cut.
#[test]
fn only_the_file_that_is_cut_has_a_full_one_beside_it() {
    assert_eq!(
        full_beside("transcript.jsonl"),
        Some("transcript_full.jsonl")
    );
    for other in ["transcript_full.jsonl", "transcript", "a.jsonl", ""] {
        assert_eq!(full_beside(other), None);
    }
}

// REQ-CAPTURE-004, REQ-CAPTURE-003: what is given with the file, and the refusal of a file without an ID.
#[test]
fn the_session_is_the_one_that_is_given() {
    let read = |session: Option<&str>, path: Option<&str>| {
        let known = Known {
            session,
            path,
            directory: None,
        };
        let entries = entries_known(ANTIGRAVITY, START.as_bytes(), LIMITS, known);
        let entries = entries.map(|entries| entries.header().session.as_str().to_string());
        let facts = facts_known(ANTIGRAVITY, START.as_bytes(), LIMITS, known);
        let facts = facts.map(|facts| facts.session.as_str().to_string());
        assert_eq!(entries, facts);
        facts
    };
    let usual = path(ID);
    let elsewhere = usual.replace("logs", "copies");
    let key = Ok(format!("antigravity:{ID}"));
    assert_eq!(read(Some(ID), None), key);
    assert_eq!(read(None, Some(&usual)), key);
    // The hook knows better than the path.
    assert_eq!(
        read(Some("x"), Some(&usual)),
        Ok("antigravity:x".to_string())
    );
    let long = "x".repeat(128);
    assert_eq!(read(Some(&long), None), Ok(format!("antigravity:{long}")));
    let too_long = "x".repeat(129);
    for wrong in ["", "a b", "a:b", "a/b", "é", &too_long] {
        assert_eq!(
            read(Some(wrong), Some(&usual)),
            Err(AdapterError::BadSession)
        );
    }
    for (session, path) in [(None, None), (None, Some(elsewhere.as_str()))] {
        assert_eq!(read(session, path), Err(AdapterError::NoSession));
    }
    let nothing = entries(ANTIGRAVITY, START.as_bytes(), LIMITS).map(|_| ());
    assert_eq!(nothing, Err(AdapterError::NoSession));
    assert_eq!(
        facts(ANTIGRAVITY, START.as_bytes(), LIMITS),
        Err(AdapterError::NoSession)
    );
    let words = AdapterError::NoSession.to_string();
    assert!(words.contains("<id>/.system_generated/logs/transcript.jsonl"));
    assert!(AdapterError::BadSession.to_string().contains("1 to 128"));
}

// REQ-LINK-008: a call works in the directory that the hook gave. One that is no path says nothing.
#[test]
fn the_directory_is_the_one_that_is_given() {
    let bytes = file(&[
        &prompt(0, "a"),
        &calls(1, &[RUN]),
        &plan(2, r#","content":"b""#),
    ]);
    let read = |directory| {
        let known = Known { directory, ..NAMED };
        let read = entries_known(ANTIGRAVITY, &bytes, LIMITS, known).unwrap();
        let header = read.header().cwd.clone();
        let entries: Vec<Entry> = read.collect();
        for entry in &entries {
            match (&entry.cwd, &header) {
                (Some(one), Some(other)) => assert!(Arc::ptr_eq(one, other)),
                (one, other) => assert!(one.is_none() && other.is_none()),
            }
        }
        let facts = facts_known(ANTIGRAVITY, &bytes, LIMITS, known).unwrap();
        assert!(facts.calls.items[0].cwd == header);
        facts.directories.items
    };
    assert_eq!(read(Some("/work")), [Arc::from("/work")]);
    for none in [None, Some(""), Some("work"), Some("~/work")] {
        assert!(read(none).is_empty());
    }
}

// REQ-CAPTURE-003: a file of each format against every detector.
#[test]
fn no_format_takes_a_file_of_another() {
    let main = read("main.jsonl");
    let files = [
        (Format::GenericJsonl, read_from("generic", "example.jsonl")),
        (
            Format::ClaudeCodeJsonl,
            read_from("claude-code/2.1.356", "main.jsonl"),
        ),
        (Format::CodexJsonl, read_from("codex/0.179", "main.jsonl")),
        (ANTIGRAVITY, main),
    ];
    for (own, bytes) in &files {
        assert_eq!(detect(bytes, LIMITS), Some(*own));
        for (other, _) in &files {
            let read = facts_known(*other, bytes, LIMITS, KNOWN);
            assert_eq!(read.is_ok(), own == other, "{other:?} reads {own:?}");
        }
    }
    // What is known from outside changes nothing for a format that states its session.
    for (format, bytes) in &files[..3] {
        assert!(facts_known(*format, bytes, LIMITS, KNOWN) == facts(*format, bytes, LIMITS));
    }
}

// REQ-CAPTURE-003: by the first object of the file.
#[test]
fn a_file_is_recognised_by_its_first_object() {
    let found = |text: &str| detect(text.as_bytes(), LIMITS);
    assert_eq!(found(START), Some(ANTIGRAVITY));
    assert_eq!(found(&format!("no JSON\n[]\n\n{START}")), Some(ANTIGRAVITY));
    let header = format!("{HEADER}\n{START}");
    assert_eq!(found(&header), Some(Format::GenericJsonl));
    for text in [
        String::new(),
        "\n".to_string(),
        format!("{{}}\n{START}"),
        format!("[{START}]"),
        START.replace("\"step_index\":0", "\"step_index\":\"0\""),
        START.replace("\"step_index\":0", "\"step_index\":0.5"),
        START.replace("step_index", "step"),
        START.replace("\"type\"", "\"kind\""),
        START.replace("\"source\":\"s\"", "\"source\":null"),
        START.replace("\"source\"", "\"from\""),
        START.replace("\"created_at\":\"x\"", "\"created_at\":7"),
        START.replace("created_at", "created"),
    ] {
        assert_eq!(found(&text), None, "{text}");
        let error = facts_known(ANTIGRAVITY, text.as_bytes(), LIMITS, NAMED).expect_err("");
        assert_eq!(error, AdapterError::NoStep);
        assert!(error.to_string().contains("Antigravity"));
    }
    let after = |lines: usize| "[]\n".repeat(lines) + START;
    assert_eq!(found(&after(HEAD - 1)), Some(ANTIGRAVITY));
    assert_eq!(found(&after(HEAD)), None);
    let few = |lines| Limits { lines, ..LIMITS };
    assert_eq!(detect(after(4).as_bytes(), few(5)), Some(ANTIGRAVITY));
    assert_eq!(detect(after(4).as_bytes(), few(4)), None);
    // A compressed file is refused in this format too.
    let packed = [&[0x28, 0xb5, 0x2f, 0xfd][..], START.as_bytes()].concat();
    let error = facts_known(ANTIGRAVITY, &packed, LIMITS, NAMED);
    assert_eq!(error, Err(AdapterError::Compressed));
}

#[test]
fn the_format_has_the_name_of_the_specification() {
    assert_eq!(Format::parse("antigravity-jsonl"), Ok(ANTIGRAVITY));
    assert_eq!(ANTIGRAVITY.as_str(), "antigravity-jsonl");
    let words = AdapterError::UnsupportedFormat.to_string();
    assert!(words.ends_with("codex-jsonl, antigravity-jsonl, pi-jsonl"));
}

// REQ-CAPTURE-010: none are known.
#[test]
fn a_conversation_has_no_sub_sessions() {
    assert!(sub_sessions(ANTIGRAVITY, &path(ID), at(9).unwrap()).is_empty());
}

// REQ-PRIV-004, DECISIONS D60: no rule names a directory of its own, and none is looked through for transcripts.
#[test]
fn no_directory_is_taken_for_that_of_the_program() {
    assert_eq!(
        own_directory(ANTIGRAVITY, |_| Some("/me".to_string())),
        None
    );
    assert_eq!(transcript_folders(ANTIGRAVITY), [""; 0]);
}

// REQ-NFR-008
#[test]
fn a_line_beyond_the_limits_is_no_entry_and_no_result() {
    let call = calls(1, &[RUN]);
    let done = result(
        2,
        r#","content":"a text that makes this the longest line of them all, longer than that of a call""#,
    );
    let bytes = file(&[&prompt(0, "a"), &call, &done, &prompt(3, "b")]);
    let read = |limits| {
        let mut entries = entries_known(ANTIGRAVITY, &bytes, limits, NAMED).unwrap();
        let status = |entry: Entry| entry.tool.map(|tool| tool.status);
        let found: Vec<_> = entries.by_ref().map(status).collect();
        (found, entries.other_lines())
    };
    let lines = |lines| Limits { lines, ..LIMITS };
    let (done_call, open) = (Some(Status::Success), Some(Status::Unknown));
    assert_eq!(read(lines(4)), (vec![None, done_call, None], 0));
    assert_eq!(read(lines(3)), (vec![None, done_call], 1));
    assert_eq!(read(lines(2)), (vec![None, open], 2));
    assert_eq!(read(lines(1)), (vec![None], 3));
    let mut short = LIMITS;
    assert!(call.len() < done.len());
    short.line.max_bytes = done.len() - 1;
    assert_eq!(read(short), (vec![None, open, None], 1));
}

// REQ-PRIV-004, REQ-NFR-008: `Limits::calls` is of the lists of facts. The reader finds the result of every call.
#[test]
fn past_the_limit_of_calls_a_call_still_has_its_result() {
    let edit = r#"{"name":"edit_file","args":{"Path":"/w/a"}}"#;
    let bytes = file(&[
        &calls(1, &[RUN, edit]),
        &result(2, ""),
        &result(3, ""),
        &calls(4, &[edit]),
        &result(5, ""),
    ]);
    let limits = Limits {
        calls: 0,
        edits: 1,
        ..LIMITS
    };
    let entries = entries_known(ANTIGRAVITY, &bytes, limits, NAMED).unwrap();
    assert_eq!(entries.unpaired(), 0);
    let entries: Vec<Entry> = entries.collect();
    let success = |entry: &Entry| entry.tool.as_ref().unwrap().status == Status::Success;
    assert!(entries.len() == 3 && entries.iter().all(success));
    let facts = facts_known(ANTIGRAVITY, &bytes, limits, NAMED).unwrap();
    assert_eq!((facts.tools, facts.unpaired), (3, 0));
    assert_eq!((facts.edits.items.len(), facts.edits.left_out), (1, 1));
    assert_eq!((facts.calls.items.len(), facts.calls.left_out), (0, 1));
}

// REQ-STORE-005, REQ-NFR-008: FORMATS section 5.5, prompts, responses and calls count as lines, and one too many refuses the
// file as a line too many does.
#[test]
fn a_file_with_too_many_entries_is_refused() {
    let both = plan(
        1,
        &format!(r#","content":"a","tool_calls":[{RUN},7,{RUN}]"#),
    );
    let bytes = file(&[&prompt(0, "a"), &both, &result(2, ""), &result(3, "")]);
    let read = |lines| {
        let limits = Limits { lines, ..LIMITS };
        let entries = entries_known(ANTIGRAVITY, &bytes, limits, NAMED);
        let facts = facts_known(ANTIGRAVITY, &bytes, limits, NAMED);
        assert_eq!(facts.is_ok(), entries.is_ok());
        entries.map(Iterator::count)
    };
    assert_eq!(read(4), Ok(4));
    // The results are past the limit too. The line that has the calls is not.
    assert_eq!(read(3), Err(AdapterError::TooManyEntries { limit: 3 }));
    assert_eq!(read(2), Err(AdapterError::TooManyEntries { limit: 2 }));
    assert_eq!(read(1), Ok(1));
    let words = AdapterError::TooManyEntries { limit: 7 }.to_string();
    assert!(words.contains("more than 7 "));

    // Three lines of 8 MiB, whose items would each be an entry.
    let most = LIMITS.line.max_bytes;
    let full = |index, item: &str| {
        let count = (most - calls(index, &[]).len() + 1) / (item.len() + 1);
        let line = calls(index, &vec![item; count]);
        assert!(line.len() <= most && line.len() + item.len() >= most);
        line
    };
    let zeros = [0, 1, 2].map(|index| full(index, "0"));
    let (entries, others) = read_lines(&zeros.each_ref().map(String::as_str));
    assert_eq!((entries.len(), others), (0, 3));
    let names = [0, 1, 2].map(|index| full(index, r#"{"name":""}"#));
    let bytes = file(&names.each_ref().map(String::as_str));
    let error = entries_known(ANTIGRAVITY, &bytes, LIMITS, NAMED).map(|_| ());
    let limit = LIMITS.lines;
    assert_eq!(error, Err(AdapterError::TooManyEntries { limit }));
}

// REQ-PRIV-004: FORMATS section 5.5, the exclusion looks at every edit, whatever became of it.
#[test]
fn every_edit_is_looked_at_for_the_exclusion() {
    let edit = |path: &str| format!(r#"{{"name":"edit_file","args":{{"Path":{path:?}}}}}"#);
    let [plain, quoted, cut] = ["private/x", r#""private/x""#, r#""private/x"#].map(edit);
    let failed = result(2, r#","error":"e""#);
    let done = result(2, "");
    let next = plan(2, r#","content":"a""#);
    let tried = |lines: &[&str]| {
        let bytes = file(lines);
        let known = Known {
            directory: Some("/w"),
            ..NAMED
        };
        let files = tried_files(ANTIGRAVITY, &bytes, LIMITS, known).unwrap();
        let path = |(path, directory): (String, Option<Arc<str>>)| {
            assert_eq!(directory.as_deref(), Some("/w"));
            path
        };
        files.map(path).collect::<Vec<_>>()
    };
    for edit in [&plain, &quoted, &cut] {
        let alone = calls(1, &[edit]);
        let beside = calls(1, &[RUN, edit]);
        for lines in [
            &[alone.as_str()][..],
            &[&alone, &done],
            &[&alone, &failed],
            &[&alone, &next],
            &[&beside, &done],
            // Its number goes back, or is none.
            &[&prompt(5, "a"), &alone],
            &[&prompt(5, "a"), &alone.replace(":1,", ":-1,")],
        ] {
            assert_eq!(tried(lines), ["private/x"]);
        }
    }
    for other in [
        RUN,
        r#"{"name":"read_file","args":{"Path":"private/x"}}"#,
        r#"{"name":"edit_file","args":{"Path":7}}"#,
        r#"{"name":"edit_file"}"#,
    ] {
        assert!(tried(&[&calls(1, &[other]), &done]).is_empty());
    }
    // Of another format it is what the calls wrote.
    let bytes = read_from("generic", "example.jsonl");
    let entries = entries(Format::GenericJsonl, &bytes, LIMITS).unwrap();
    let written = entries.flat_map(|entry| {
        let files = entry.files.clone().into_iter();
        files.map(move |path| (path, entry.cwd.clone()))
    });
    let written: Vec<_> = written.collect();
    let tried = tried_files(Format::GenericJsonl, &bytes, LIMITS, Known::default());
    assert!(!written.is_empty() && tried.unwrap().eq(written));
}

// REQ-PRIV-004: of a line whose number goes back the exclusion sees the edit, and nobody anything else.
#[test]
fn an_edit_on_a_line_that_goes_back_is_no_evidence() {
    let edit = r#"{"name":"edit_file","args":{"Path":"/w/a"}}"#;
    let back = plan(
        3,
        &format!(r#","content":"b","output_tokens":3,"tool_calls":[{edit}]"#),
    );
    let bytes = file(&[&prompt(5, "a"), &back, &result(6, "")]);
    let tried = tried_files(ANTIGRAVITY, &bytes, LIMITS, NAMED).unwrap();
    assert!(tried.eq([("/w/a".to_string(), None)]));
    let facts = facts_known(ANTIGRAVITY, &bytes, LIMITS, NAMED).unwrap();
    let counts = (
        facts.prompts,
        facts.responses,
        facts.tools,
        facts.other_lines,
    );
    assert_eq!(counts, (1, 0, 0, 2));
    assert_eq!((facts.edits.items.len(), facts.tokens), (0, None));
    // Not a line past the limit, which is no part of the transcript.
    let limits = Limits { lines: 1, ..LIMITS };
    let tried = tried_files(ANTIGRAVITY, &bytes, limits, NAMED).unwrap();
    assert_eq!(tried.count(), 0);
}

// REQ-REDACT-001: capture reads the redacted file.
#[test]
fn a_redacted_file_has_the_same_entries_but_for_the_secret() {
    let custom = Custom::new(&["Now the beds".to_string()], &[]).unwrap();
    let options = Options {
        custom: &custom,
        max_bytes: usize::MAX,
        line: LIMITS.line,
    };
    let source = read("main.jsonl");
    let redacted = redact_transcript(&source, &options).unwrap();
    let after = entries_of(redacted.transcript.as_bytes());
    let before = entries_of(&source);
    assert_eq!(before.len(), after.len());
    for (index, (a, b)) in before.iter().zip(&after).enumerate() {
        assert_eq!(a == b, index != 4, "entry {index}");
    }
    assert_eq!(after[4].text.as_deref(), Some("[REDACTED:literal]."));
}

// REQ-NFR-006: what is private does not get into a log or a failed assertion.
#[test]
fn debug_output_does_not_show_what_is_private() {
    let bytes = read("main.jsonl");
    let read = entries_known(ANTIGRAVITY, &bytes, LIMITS, KNOWN).unwrap();
    let shown = format!("{read:?} {:?} {:?}", facts_of(&bytes), entries_of(&bytes));
    for private in ["garden", "beans", "step-", "git commit"] {
        assert!(!shown.contains(private));
    }
}

// REQ-REDACT-001: whoever takes the session of a file has to know whether redaction goes over its ID with the file.
#[test]
fn only_this_format_does_not_state_its_session() {
    assert!(!ANTIGRAVITY.states_session());
    for format in [
        Format::GenericJsonl,
        Format::ClaudeCodeJsonl,
        Format::CodexJsonl,
    ] {
        assert!(format.states_session());
    }
}
