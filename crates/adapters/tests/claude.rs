//! Claude Code session files against fixtures and tables. The fixtures hold invented sessions with the shapes that
//! version 2.1.356 writes; their facts and views were worked out by hand from the rules, not printed by this crate.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use register_adapters::{
    AdapterError, Entry, Facts, Format, Kind, Known, Limits, Status, detect, entries,
    entries_known, facts, session_known, write_view,
};
use register_core::detect::Custom;
use register_core::json::{Json, write};
use register_core::redaction::{Options, redact_transcript};
use support::{HEADER, difference, facts_json, links, manifest, parse_json};

const CLAUDE: Format = Format::ClaudeCodeJsonl;
const LIMITS: Limits = Limits::TRANSCRIPT;
/// How many lines are looked at for the first one of the conversation.
const HEAD: usize = 1000;

fn directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude-code/2.1.356")
}

fn read(name: &str) -> Vec<u8> {
    fs::read(directory().join(name)).unwrap_or_else(|_| panic!("cannot read {name}"))
}

fn facts_of(bytes: &[u8]) -> Facts {
    facts(CLAUDE, bytes, LIMITS).expect("a session")
}

fn entries_of(bytes: &[u8]) -> Vec<Entry> {
    entries(CLAUDE, bytes, LIMITS).expect("a session").collect()
}

/// The names of the fixtures that have a file with this ending.
fn fixtures(ending: &str) -> BTreeSet<String> {
    fs::read_dir(directory())
        .unwrap()
        .filter_map(|file| {
            let name = file.unwrap().file_name().into_string().unwrap();
            Some(name.strip_suffix(ending)?.to_string())
        })
        .collect()
}

fn assert_expected(name: &str, got: &Json) -> Json {
    let expected = parse_json(&String::from_utf8(read(name)).unwrap());
    if let Some(place) = difference(got, &expected) {
        panic!("{name} differs at {place}");
    }
    expected
}

// REQ-CAPTURE-001, REQ-CAPTURE-010
#[test]
fn each_fixture_has_the_expected_facts() {
    let names = fixtures(".jsonl");
    assert_eq!(names.len(), 3);
    assert_eq!(names, fixtures(".facts.json"));
    for name in names {
        let bytes = read(&format!("{name}.jsonl"));
        assert_eq!(detect(&bytes, LIMITS), Some(CLAUDE), "{name}");
        assert_expected(
            &format!("{name}.facts.json"),
            &facts_json(&facts_of(&bytes)),
        );
    }
}

// REQ-CAPTURE-006
#[test]
fn each_fixture_has_the_expected_view() {
    let names = fixtures(".jsonl");
    assert_eq!(names, fixtures(".view.json"));
    for name in names {
        let bytes = read(&format!("{name}.jsonl"));
        let mut view = String::new();
        let transcript = entries(CLAUDE, &bytes, LIMITS).unwrap();
        let manifest = manifest(&facts_of(&bytes));
        write_view(&manifest, &links(), Some(transcript), &mut view).unwrap();
        let expected = assert_expected(&format!("{name}.view.json"), &parse_json(&view));
        assert!(view == write(&expected), "{name}: the view is not compact");
    }
}

/// What every line of the tables below has in common.
const COMMON: &str = r#""sessionId":"s","uuid":"u","timestamp":"1970-01-01T00:00:10Z","cwd":"/w""#;

/// A `user` line with this content, and more members.
fn user(content: &str, more: &str) -> String {
    format!(r#"{{"type":"user",{COMMON},"message":{{"role":"user","content":{content}}}{more}}}"#)
}

/// An `assistant` line with these items, and more members of its message.
fn assistant(items: &str, more: &str) -> String {
    format!(
        r#"{{"type":"assistant",{COMMON},"message":{{"role":"assistant","content":[{items}]{more}}}}}"#
    )
}

fn call(id: &str, name: &str, input: &str) -> String {
    let item = format!(r#"{{"type":"tool_use","id":"{id}","name":"{name}","input":{input}}}"#);
    assistant(&item, "")
}

/// A `user` line with the result of a call that ended at 12 seconds.
fn result(id: &str, rest: &str, more: &str) -> String {
    let content = format!(r#"[{{"type":"tool_result","tool_use_id":"{id}"{rest}}}]"#);
    at(&user(&content, more), 12)
}

/// The line at another second.
fn at(line: &str, second: u64) -> String {
    line.replace(":10Z", &format!(":{second:02}Z"))
}

fn file(lines: &[&str]) -> Vec<u8> {
    lines.join("\n").into_bytes()
}

/// A line that begins a main session and is no entry.
fn start() -> String {
    user(r#""x""#, r#","isMeta":true"#)
}

/// The entries of the lines after `start`.
fn after_start(lines: &[&str]) -> Vec<Entry> {
    let start = start();
    entries_of(&file(&[&[start.as_str()], lines].concat()))
}

// REQ-CAPTURE-001: what a person typed, and what the program wrote in their name.
#[test]
fn a_prompt_is_a_user_line_that_was_typed() {
    let typed = |content: &str, more: &str, expected: Option<&str>| {
        let entries = after_start(&[&user(content, more)]);
        assert_eq!(entries.len(), usize::from(expected.is_some()), "{content}");
        for entry in entries {
            assert_eq!((entry.line, entry.kind), (2, Kind::Prompt));
            assert!(entry.text.as_deref() == expected, "{content}");
            assert!(entry.id.as_deref() == Some("u") && entry.tool.is_none());
            assert_eq!(entry.at.map(|at| at.seconds()), Some(10));
            assert!(entry.end.is_none() && entry.tokens.is_none() && !entry.shell);
        }
    };
    typed(r#""a""#, "", Some("a"));
    typed(r#""""#, "", Some(""));
    let tag = "<command-name>/x</command-name>";
    let quoted = format!("{tag:?}");
    typed(&quoted, "", Some(tag));
    typed(r#"[{"type":"text","text":"a"}]"#, "", Some("a"));
    let mixed = r#"[{"type":"text","text":"a"},{"type":"image"},{"type":"text","text":"b"}]"#;
    typed(mixed, "", Some("a\nb"));
    let odd = r#"[{"type":"text","text":7},{"type":"text"},{"text":"a"},"a",null]"#;
    typed(odd, "", None);
    for content in ["[]", "null", "7", "{}", r#"[{"type":"image"}]"#] {
        typed(content, "", None);
    }
    typed(r#""a""#, r#","isMeta":true"#, None);
    typed(r#""a""#, r#","isCompactSummary":true"#, None);
    let not_so = r#","isMeta":false,"isCompactSummary":false"#;
    typed(r#""a""#, not_so, Some("a"));
    let odd = r#","isMeta":"true","isCompactSummary":1"#;
    typed(r#""a""#, odd, Some("a"));
}

// REQ-CAPTURE-001: seen a few times: a result, and beside it what the person said to it.
#[test]
fn a_line_with_a_result_and_a_text_is_a_prompt_and_ends_the_call() {
    let content =
        r#"[{"type":"tool_result","tool_use_id":"c","content":"r"},{"type":"text","text":"a"}]"#;
    let entries = after_start(&[&call("c", "Bash", "{}"), &user(content, "")]);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].tool.as_ref().unwrap().status, Status::Success);
    assert!(entries[1].kind == Kind::Prompt && entries[1].text.as_deref() == Some("a"));
}

// REQ-CAPTURE-001
#[test]
fn a_response_is_an_assistant_line_with_text() {
    let text = |text: &str| assistant(&format!(r#"{{"type":"text","text":"{text}"}}"#), "");
    let entries = after_start(&[
        &text("a"),
        &assistant(r#"{"type":"thinking","thinking":"t","text":"t"}"#, ""),
        &assistant(r#"{"type":"redacted_thinking","data":"t"}"#, ""),
        &assistant(r#"{"type":"text"}"#, ""),
        &assistant("", ""),
        // Only what stands on the user's side can be a meta line.
        &text("b").replace("\"uuid\"", "\"isMeta\":true,\"uuid\""),
    ]);
    let got: Vec<_> = entries
        .iter()
        .map(|entry| (entry.line, entry.kind))
        .collect();
    assert_eq!(got, [(2, Kind::Response), (7, Kind::Response)]);
    assert!(entries[0].text.as_deref() == Some("a") && entries[0].id.as_deref() == Some("u"));
}

// REQ-CAPTURE-006: no line was seen with more than one item. One line is one entry, and a call is evidence for links.
#[test]
fn an_assistant_line_with_several_items_is_its_first_tool_call() {
    let text = r#"{"type":"text","text":"a"}"#;
    let item = |id| format!(r#"{{"type":"tool_use","id":"{id}","name":"Bash","input":{{}}}}"#);
    let items = [text, &item("1"), &item("2")].join(",");
    let results = [result("2", "", ""), result("1", "", "")];
    let entries = after_start(&[&assistant(&items, ""), &results[0], &results[1]]);
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!((entry.kind, entry.id.as_deref()), (Kind::Tool, Some("1")));
    assert!(entry.text.is_none());
    assert_eq!(entry.tool.as_ref().unwrap().status, Status::Success);
}

// REQ-CAPTURE-006: what the model processed anew, once for each of its replies.
#[test]
fn tokens_count_once_for_a_reply() {
    let text = r#"{"type":"text","text":"a"}"#;
    let usage = |id: &str, usage: &str| assistant(text, &format!(r#","id":{id},"usage":{usage}"#));
    let whole = r#"{"input_tokens":1,"output_tokens":20,"cache_creation_input_tokens":300,"cache_read_input_tokens":4000}"#;
    let entries = after_start(&[
        &usage(r#""m1""#, whole).replace(text, r#"{"type":"thinking"}"#),
        &usage(r#""m1""#, whole),
        &usage(r#""m2""#, whole),
        &usage(r#""m1""#, whole),
        &usage(r#""m3""#, r#"{"output_tokens":5,"input_tokens":-1}"#),
        // The first line that states a number counts.
        &usage(r#""m4""#, "null"),
        &usage(r#""m4""#, r#"{"cache_read_input_tokens":9}"#),
        &usage(r#""m4""#, r#"{"input_tokens":0}"#),
        &usage(r#""m4""#, r#"{"input_tokens":8}"#),
        // Without an ID nothing says which lines are one reply.
        &usage("null", whole),
        &usage(
            r#""m5""#,
            r#"{"input_tokens":18446744073709551615,"output_tokens":1}"#,
        ),
    ]);
    let tokens: Vec<_> = entries.iter().map(|entry| entry.tokens).collect();
    let largest = Some(u64::MAX);
    assert_eq!(
        tokens,
        [
            Some(321),
            Some(321),
            None,
            Some(5),
            None,
            None,
            Some(0),
            None,
            None,
            largest
        ]
    );
}

// REQ-CAPTURE-001, REQ-LINK-008: how a call ended is in a later line.
#[test]
fn a_tool_call_has_the_result_of_a_later_line() {
    use Status::{Cancelled, Failure, Pending, Success};
    let ok = r#","content":"r""#;
    let interrupted = r#","toolUseResult":{"interrupted":true}"#;
    let list =
        r#","content":[{"type":"text","text":"a"},{"type":"image"},{"type":"text","text":"b"}]"#;
    let error = r#","content":"r","is_error":true"#;
    let one = |rest: &str, more: &str| vec![result("c", rest, more)];
    let cases: Vec<(Vec<String>, Status, Option<&str>)> = vec![
        (vec![], Pending, None),
        (one(ok, ""), Success, Some("r")),
        (
            one(r#","content":"r","is_error":false"#, ""),
            Success,
            Some("r"),
        ),
        (one(error, ""), Failure, Some("r")),
        (
            one(r#","content":"r","is_error":"true""#, ""),
            Success,
            Some("r"),
        ),
        (one(ok, interrupted), Cancelled, Some("r")),
        (one(error, interrupted), Failure, Some("r")),
        (
            one(ok, r#","toolUseResult":{"interrupted":false}"#),
            Success,
            Some("r"),
        ),
        (
            one(ok, r#","toolUseResult":"interrupted""#),
            Success,
            Some("r"),
        ),
        (one(ok, r#","isMeta":true"#), Success, Some("r")),
        (one("", ""), Success, None),
        (one(r#","content":[]"#, ""), Success, None),
        (one(r#","content":"""#, ""), Success, Some("")),
        (one(list, ""), Success, Some("a\nb")),
        // The first of two counts, and one of another call does not.
        (
            vec![
                result("d", ok, ""),
                result("c", ok, ""),
                result("c", error, ""),
            ],
            Success,
            Some("r"),
        ),
        (vec![result("d", ok, "")], Pending, None),
        (
            vec![result("c", ok, "").replace("\"type\":\"user\"", "\"type\":\"assistant\"")],
            Pending,
            None,
        ),
        // In a main session, a line of a sub-agent is no part of the conversation.
        (one(ok, r#","isSidechain":true"#), Pending, None),
    ];
    for (index, (results, status, text)) in cases.iter().enumerate() {
        let call = call("c", "Bash", r#"{"command":"ls","description":"List"}"#);
        // The result before the call is one of nothing.
        let early = result("c", r#","content":"early""#, "");
        let mut lines = vec![early.as_str(), &call];
        lines.extend(results.iter().map(String::as_str));
        let entries = after_start(&lines);
        assert_eq!(entries.len(), 1, "case {index}");
        let entry = &entries[0];
        assert_eq!((entry.line, entry.kind), (3, Kind::Tool), "case {index}");
        assert!(entry.id.as_deref() == Some("c") && entry.text.is_none());
        assert_eq!(entry.at.map(|at| at.seconds()), Some(10));
        let end = entry.end.map(|end| end.seconds());
        assert_eq!(end, (*status != Pending).then_some(12), "case {index}");
        let tool = entry.tool.as_ref().unwrap();
        assert_eq!(tool.status, *status, "case {index}");
        assert!(tool.result.as_deref() == *text, "case {index}");
        assert!(tool.name.as_deref() == Some("Bash") && tool.summary.as_deref() == Some("List"));
        let command = tool.args.as_ref().and_then(|args| args.get("command"));
        assert!(command.is_some());
    }
}

// REQ-CAPTURE-001: a call without its members is still a call.
#[test]
fn a_tool_call_can_lack_everything() {
    let bare = assistant(r#"{"type":"tool_use"}"#, "");
    let odd = assistant(r#"{"type":"tool_use","id":7,"name":[],"input":"i"}"#, "");
    let entries = after_start(&[&bare, &odd, &result("7", "", "")]);
    assert_eq!(entries.len(), 2);
    for entry in &entries {
        let tool = entry.tool.as_ref().unwrap();
        assert!(entry.id.is_none() && tool.name.is_none() && tool.summary.is_none());
        assert_eq!((tool.status, entry.shell), (Status::Pending, false));
    }
}

// REQ-CAPTURE-001: two calls with one ID were never seen; each result is that of one call.
#[test]
fn calls_with_one_id_take_their_results_in_turn() {
    let one = call("c", "Bash", "{}");
    let [first, second] = ["1", "2"].map(|n| result("c", &format!(r#","content":"{n}""#), ""));
    let results = |lines: &[&str]| -> Vec<Option<String>> {
        let tools = after_start(lines)
            .into_iter()
            .map(|entry| entry.tool.unwrap());
        tools.map(|tool| tool.result).collect()
    };
    let some = |text: &str| Some(text.to_string());
    assert!(results(&[&one, &first, &one, &second]) == [some("1"), some("2")]);
    assert!(results(&[&one, &one, &first, &second]) == [some("1"), None]);
}

// REQ-LINK-008: the files that a call wrote are evidence, and a call that failed or never ended wrote none.
#[test]
fn the_files_of_a_call_are_those_that_it_wrote() {
    let diff = r#","toolUseResult":{"bashEditDiff":{"changedFiles":["/w/b","/w/a","/w/c"],"createdFiles":["/w/a",7],"deletedFiles":["/w/c","/w/d"]}}"#;
    let no_list = r#","toolUseResult":{"bashEditDiff":{"changedFiles":"/w/a"}}"#;
    let cases: &[(&str, &str, &str, &[&str])] = &[
        ("Edit", r#"{"file_path":"/w/a"}"#, "", &["/w/a"]),
        ("Write", r#"{"file_path":"/w/a"}"#, "", &["/w/a"]),
        ("MultiEdit", r#"{"file_path":"/w/a"}"#, "", &["/w/a"]),
        ("NotebookEdit", r#"{"notebook_path":"/w/a"}"#, "", &["/w/a"]),
        ("NotebookEdit", r#"{"file_path":"/w/a"}"#, "", &[]),
        ("Edit", r#"{"notebook_path":"/w/a"}"#, "", &[]),
        ("Read", r#"{"file_path":"/w/a"}"#, "", &[]),
        ("edit", r#"{"file_path":"/w/a"}"#, "", &[]),
        // A relative path stays as it is.
        ("Edit", r#"{"file_path":"a"}"#, "", &["a"]),
        ("Edit", r#"{"file_path":7}"#, "", &[]),
        ("Edit", r#"{"file_path":"/w/e"}"#, diff, &["/w/e"]),
        // The program names a created or deleted file among the changed ones too; each counts once.
        ("Bash", "{}", diff, &["/w/a", "/w/b", "/w/c", "/w/d"]),
        ("Bash", "{}", no_list, &[]),
        ("Bash", "{}", r#","toolUseResult":"/w/a""#, &[]),
        ("Bash", r#"{"file_path":"/w/a"}"#, "", &[]),
    ];
    for (index, (name, input, more, files)) in cases.iter().enumerate() {
        let call = call("c", name, input);
        let entry = |results: &[&str]| after_start(&[&[call.as_str()], results].concat()).remove(0);
        let done = entry(&[&result("c", "", more)]);
        assert!(done.files == *files, "case {index}");
        assert_eq!(done.shell, *name == "Bash", "case {index}");
        assert!(entry(&[]).files.is_empty(), "case {index}");
        let failed = entry(&[&result("c", r#","is_error":true"#, more)]);
        assert!(failed.files.is_empty(), "case {index}");
    }
    // The program cannot tell these from what others wrote, or its list of the changed files is cut.
    for (flag, count) in [
        (r#""shared":true"#, 0),
        (r#""shared":false"#, 4),
        (r#""unavailable":true"#, 0),
        (r#""unavailable":false"#, 4),
        // `files` has the first of the three changed files, and `moreFiles` counts those that it does not have.
        (r#""files":[{}],"moreFiles":2"#, 4),
        (r#""files":[{}],"moreFiles":3"#, 0),
        (r#""files":[{},{},{}],"moreFiles":0"#, 4),
        (r#""files":[{},{},{},{}]"#, 0),
        (r#""moreFiles":3"#, 4),
        (r#""moreFiles":4"#, 0),
        (r#""files":[{}],"moreFiles":18446744073709551615"#, 0),
    ] {
        let diff = diff.replace("{\"changed", &format!("{{{flag},\"changed"));
        let bash = call("c", "Bash", "{}");
        let entry = after_start(&[&bash, &result("c", "", &diff)]).remove(0);
        assert_eq!(entry.files.len(), count, "{flag}");
        // An edit says itself what it wrote.
        let edit = call("c", "Edit", r#"{"file_path":"/w/a"}"#);
        let entry = after_start(&[&edit, &result("c", "", &diff)]).remove(0);
        assert_eq!(entry.files.len(), 1, "{flag}");
    }
    let interrupted = diff.replace("{\"bash", "{\"interrupted\":true,\"bash");
    let bash = call("c", "Bash", "{}");
    let entry = after_start(&[&bash, &result("c", "", &interrupted)]).remove(0);
    assert_eq!(entry.files.len(), 4);
}

// REQ-LINK-008 (ARCHITECTURE section 5.2): a prompt means that every call before it is over.
#[test]
fn a_shell_call_without_a_result_ends_with_the_next_prompt() {
    let bash = |id| call(id, "Bash", "{}");
    let prompt = at(&user(r#""go on""#, ""), 40);
    let timeless = prompt.replace("\"timestamp\"", "\"time\"");
    let response = at(&assistant(r#"{"type":"text","text":"a"}"#, ""), 30);
    let ends = |lines: &[&str]| -> Vec<Option<u64>> {
        let start = start();
        let facts = facts_of(&file(&[&[start.as_str()], lines].concat()));
        let calls = facts.calls.items.iter();
        calls
            .map(|call| call.end.map(|end| end.seconds()))
            .collect()
    };
    assert_eq!(ends(&[&bash("a"), &prompt]), [Some(40)]);
    assert_eq!(
        ends(&[&bash("a"), &response, &bash("b"), &result("b", "", "")]),
        [None, Some(12)]
    );
    assert_eq!(
        ends(&[&bash("a"), &bash("b"), &response, &prompt]),
        [Some(40), Some(40)]
    );
    assert_eq!(ends(&[&bash("a"), &timeless, &prompt]), [None]);
    // A line that nobody typed says nothing of the kind.
    let meta = at(&start(), 20);
    assert_eq!(ends(&[&bash("a"), &meta]), [None]);
    // Its result came, but not when.
    let result = result("a", "", "").replace("\"timestamp\"", "\"time\"");
    assert_eq!(ends(&[&bash("a"), &result, &prompt]), [None]);
}

/// A first line with these members after the type.
fn first_line(members: &str) -> Vec<u8> {
    format!(r#"{{"type":"user",{members}}}"#).into_bytes()
}

// REQ-NFR-004, REQ-CAPTURE-003: reading just the session for import gives
// exactly the session or error of the full reader, even with a name from outside.
#[test]
fn session_lookup_agrees_with_the_full_reader() {
    let known = Known {
        session: Some("given"),
        ..Known::default()
    };
    let same = |format, bytes: &[u8], limits| {
        let expected = entries_known(format, bytes, limits, known)
            .map(|reader| reader.header().session.clone());
        assert_eq!(session_known(format, bytes, limits, known), expected);
    };
    let claude = start();
    for (format, line) in [
        (CLAUDE, claude.as_str()),
        (Format::GenericJsonl, HEADER),
        (
            Format::CodexJsonl,
            r#"{"type":"session_meta","payload":{"id":"t"}}"#,
        ),
        (
            Format::AntigravityJsonl,
            r#"{"step_index":0,"source":"s","type":"t","created_at":"x"}"#,
        ),
    ] {
        same(format, line.as_bytes(), LIMITS);
        same(format, b"", LIMITS);
        let compressed = [b"\x28\xb5\x2f\xfd\n".as_slice(), line.as_bytes()].concat();
        same(format, &compressed, LIMITS);
    }
    for before in [HEAD - 1, HEAD] {
        let bytes = "{}\n".repeat(before) + &claude;
        same(CLAUDE, bytes.as_bytes(), LIMITS);
    }
    let mut short = LIMITS;
    short.line.max_bytes = claude.len() - 1;
    same(CLAUDE, claude.as_bytes(), short);
    short.line.max_bytes = claude.len();
    same(CLAUDE, claude.as_bytes(), short);
    short.line.max_depth = 1;
    same(CLAUDE, claude.as_bytes(), short);
}

// REQ-CAPTURE-010: a sub-agent's file is a session of its own that names the one that started it.
#[test]
fn the_header_names_the_session_and_what_started_it() {
    let sub = r#","isSidechain":true,"agentId":"a""#;
    for (more, session, parent) in [
        ("", "claude-code:s", None),
        (sub, "claude-code:s.a", Some("claude-code:s")),
        (
            r#","isSidechain":false,"agentId":"a""#,
            "claude-code:s",
            None,
        ),
        (r#","isSidechain":true"#, "claude-code:s", None),
        (r#","isSidechain":true,"agentId":7"#, "claude-code:s", None),
        (r#","agentId":"a""#, "claude-code:s", None),
    ] {
        let bytes = first_line(&format!(r#""sessionId":"s","uuid":"u"{more}"#));
        let facts = facts_of(&bytes);
        assert_eq!(facts.session.as_str(), session, "{more}");
        let stated = facts.parent.as_ref().map(|key| key.as_str());
        assert_eq!(stated, parent, "{more}");
        let entries = entries(CLAUDE, &bytes, LIMITS).unwrap();
        assert_eq!(entries.header().session, facts.session);
        assert_eq!(entries.header().parent, facts.parent);
        let identity = session_known(CLAUDE, &bytes, LIMITS, Known::default());
        assert_eq!(identity, Ok(facts.session));
    }
}

// REQ-CAPTURE-010: the lines of a sub-agent are the conversation of its own file, and no part of a main one.
#[test]
fn lines_of_a_sub_agent_count_in_its_own_file_only() {
    let line = user(r#""p""#, r#","isSidechain":true,"agentId":"a""#);
    assert_eq!(entries_of(&file(&[&line, &line])).len(), 2);
    let main = file(&[&start(), &line, &user(r#""p""#, r#","agentId":"a""#)]);
    let lines: Vec<u64> = entries_of(&main).iter().map(|entry| entry.line).collect();
    assert_eq!(lines, [3]);
    // Not its model either.
    let model = assistant("", r#","model":"m""#);
    let model = model.replace("\"uuid\"", "\"isSidechain\":true,\"uuid\"");
    assert_eq!(facts_of(&file(&[&start(), &model])).provider.model(), None);
}

// REQ-CAPTURE-001, REQ-CAPTURE-010: an ID that no record can hold refuses the file, and the error does not quote it.
#[test]
fn an_id_outside_the_grammar_is_refused() {
    let long = |bytes| "x".repeat(bytes);
    let sub = |session: &str, agent: &str| {
        first_line(&format!(
            r#""sessionId":"{session}","uuid":"u","isSidechain":true,"agentId":"{agent}""#
        ))
    };
    let main = |session: &str| first_line(&format!(r#""sessionId":"{session}","uuid":"u""#));
    assert!(facts(CLAUDE, &main(&long(128)), LIMITS).is_ok());
    assert!(facts(CLAUDE, &sub(&long(100), &long(27)), LIMITS).is_ok());
    for (bytes, key) in [
        (main(""), "sessionId"),
        (main("SENTINEL!"), "sessionId"),
        (main(&long(129)), "sessionId"),
        (sub("SENTINEL!", "a"), "sessionId"),
        (sub("s", ""), "agentId"),
        (sub("s", "SENTINEL!"), "agentId"),
        (sub(&long(100), &long(28)), "agentId"),
    ] {
        let error = facts(CLAUDE, &bytes, LIMITS).expect_err("refused");
        assert_eq!(error, AdapterError::BadValue(key));
        let identity = session_known(CLAUDE, &bytes, LIMITS, Known::default());
        assert_eq!(identity, Err(error.clone()));
        let words = error.to_string();
        assert!(words.contains(key) && words.contains("Claude Code") && !words.contains("line 1"));
        assert!(!words.contains("SENTINEL"));
        assert_eq!(entries(CLAUDE, &bytes, LIMITS).map(|_| ()), Err(error));
        // The file is one of this format all the same, so the person is told what is wrong with it.
        assert_eq!(detect(&bytes, LIMITS), Some(CLAUDE));
    }
}

// REQ-CAPTURE-006
#[test]
fn the_provider_is_what_the_program_says_of_itself() {
    let program = r#""sessionId":"s","uuid":"u","entrypoint":"claude desktop","version":"2.1 b""#;
    let first = String::from_utf8(first_line(program)).unwrap();
    let model = |name: &str| assistant("", &format!(r#","model":{name}"#));
    let provider = |lines: &[&str]| facts_of(&file(lines)).provider;
    let other = "\"version\":\"9\",\"entrypoint\":\"x\",\"uuid\"";
    let got = provider(&[&first, &start().replace("\"uuid\"", other)]);
    assert_eq!(
        (got.kind(), got.agent()),
        ("claude-code", Some("claude-code"))
    );
    assert_eq!(
        (got.client(), got.version()),
        (Some("claude-desktop"), Some("2.1-b"))
    );
    assert_eq!(got.model(), None);
    // The last one that a record can hold, also from a line that is no entry.
    let models = [r#""m-1""#, r#""m-2[1m]""#, r#""<synthetic>""#, "7"].map(model);
    let got = provider(&[&first, &models[0], &models[1], &models[2], &models[3]]);
    assert_eq!(got.model(), Some("m-2-1m-"));
    let bare = facts_of(&first_line(r#""sessionId":"s","uuid":"u","version":7"#));
    assert_eq!(
        (bare.provider.client(), bare.provider.version()),
        (None, None)
    );
    assert!(bare.cwd.is_none() && bare.times.is_none());
}

// REQ-CAPTURE-001: what a person called the session, else what the program called it, else what a person typed first.
#[test]
fn the_title_is_one_that_a_person_would_recognise() {
    let title = |lines: &[&str]| {
        let start = start();
        facts_of(&file(&[&[start.as_str()], lines].concat())).title
    };
    let custom =
        |text: &str| format!(r#"{{"type":"custom-title","customTitle":{text},"sessionId":"s"}}"#);
    let generated =
        |text: &str| format!(r#"{{"type":"ai-title","aiTitle":{text},"sessionId":"s"}}"#);
    let prompt = |text: &str, more: &str| user(&format!("{text:?}"), more);
    let (c1, c2) = (custom(r#""c1""#), custom(r#"" c2\n""#));
    let (g1, g2) = (generated(r#""g1""#), generated(r#""g2""#));
    let (p1, p2) = (prompt("p1", ""), prompt("p2", ""));
    let blank = [custom(r#"" ""#), generated(r#""""#), prompt(" ", "")];
    let odd = [custom("7"), generated("null")];
    let side = prompt("side", r#","isSidechain":true"#);
    let cases: &[(&[&str], Option<&str>)] = &[
        (&[], None),
        (&[&c1, &g1, &p1, &c2, &g2, &p2], Some("c2")),
        (&[&g1, &p1, &g2], Some("g2")),
        (&[&p1, &p2], Some("p1")),
        // An empty one takes back what was there, and one that is no text says nothing.
        (&[&p1, &g1, &c1, &blank[0]], Some("g1")),
        (&[&p1, &g1, &blank[1]], Some("p1")),
        (&[&blank[2], &p1], Some("p1")),
        (&[&p1, &g1, &c1, &odd[0], &odd[1]], Some("c1")),
        (&[&p1, &g1, &odd[1]], Some("g1")),
        // The names of the members are part of the format, and so are those of the lines.
        (
            &[
                &c1.replace("customTitle", "aiTitle"),
                &g1.replace("ai-title", "title"),
            ],
            None,
        ),
        // Prompts that nobody typed.
        (&[&start(), &p1], Some("p1")),
        (
            &[&prompt("x", r#","isCompactSummary":true"#), &p1],
            Some("p1"),
        ),
        (
            &[&prompt("x", r#","scheduledTaskId":"t""#), &p1],
            Some("p1"),
        ),
        (&[&prompt("x", r#","textNotTyped":true"#), &p1], Some("p1")),
        (&[&prompt("<command-name>x", ""), &p1], Some("p1")),
        (&[&prompt(" <x>", "")], None),
        (&[&side, &p1], Some("p1")),
        (
            &[&prompt(
                "x",
                r#","scheduledTaskId":null,"textNotTyped":false"#,
            )],
            Some("x"),
        ),
        (&[&prompt("a < b", "")], Some("a < b")),
    ];
    for (index, (lines, expected)) in cases.iter().enumerate() {
        assert!(title(lines).as_deref() == *expected, "case {index}");
    }
    // They stay prompts all the same.
    let scheduled = prompt("x", r#","scheduledTaskId":"t""#);
    assert_eq!(after_start(&[&scheduled, &prompt("<x>", "")]).len(), 2);
    // A title is cut where a record would cut it, so a line of megabytes is not kept.
    let long = title(&[&custom(&format!("{:?}", "x".repeat(1000)))]);
    assert_eq!(long.map(|title| title.len()), Some(200));
}

// REQ-QUERY-001: how the session began, whatever its title is. It is the first prompt that a person typed, and its lines
// stay.
#[test]
fn the_first_prompt_is_kept_beside_a_name() {
    let prompt = |lines: &[&str]| {
        let start = start();
        let facts = facts_of(&file(&[&[start.as_str()], lines].concat()));
        let prompt = facts.prompt;
        prompt.map(|prompt| (prompt.start().to_string(), prompt.bytes()))
    };
    let custom = r#"{"type":"custom-title","customTitle":"c","sessionId":"s"}"#;
    let generated = r#"{"type":"ai-title","aiTitle":"g","sessionId":"s"}"#;
    let typed = |text: &str, more: &str| user(&format!("{text:?}"), more);
    let (p1, p2) = (typed(" p\n  1 ", ""), typed("p2", ""));
    let expected = Some(("p\n  1".to_string(), 5));
    let nobody = [
        typed("x", r#","isCompactSummary":true"#),
        typed("x", r#","scheduledTaskId":"t""#),
        typed("x", r#","textNotTyped":true"#),
        typed("x", r#","isSidechain":true"#),
        typed("<command-name>x", ""),
        typed(" \n<x>", ""),
        typed(" \t", ""),
    ];
    for names in [&[][..], &[custom], &[generated], &[generated, custom]] {
        for before in [&[][..], &nobody.each_ref().map(String::as_str)] {
            assert!(prompt(&[names, before, &[&p1, &p2]].concat()) == expected);
            assert!(prompt(&[before, &[&p1, &p2], names].concat()) == expected);
            assert!(prompt(&[names, before].concat()).is_none());
        }
    }
    // Only the start of a long one is kept, and the length of the whole.
    let long = prompt(&[&typed(&"x".repeat(5_000), ""), &p1]);
    assert!(long == Some(("x".repeat(1_024), 5_000)));
}

// REQ-CAPTURE-001: the lines before the conversation are not known in advance, so a bounded number is looked at.
#[test]
fn a_file_is_recognised_by_its_first_line_of_the_conversation() {
    let line = start();
    let found = |text: &str| detect(text.as_bytes(), LIMITS);
    assert_eq!(found(&line), Some(CLAUDE));
    assert_eq!(
        found(&line.replace("\"user\"", "\"assistant\"")),
        Some(CLAUDE)
    );
    assert_eq!(found(&format!("no JSON\n{{}}\n[]\n\n{line}")), Some(CLAUDE));
    // The generic format comes first, whatever follows its header.
    assert_eq!(
        found(&format!("{HEADER}\n{line}")),
        Some(Format::GenericJsonl)
    );
    for text in [
        String::new(),
        "\n".to_string(),
        r#"{"type":"mode","sessionId":"s"}"#.to_string(),
        line.replace("\"type\":\"user\"", "\"type\":\"attachment\""),
        line.replace("\"sessionId\":\"s\"", "\"sessionId\":7"),
        line.replace("\"sessionId\"", "\"session_id\""),
        line.replace("\"uuid\":\"u\"", "\"uuid\":null"),
        line.replace("\"uuid\"", "\"id\""),
        format!("[{line}]"),
    ] {
        assert_eq!(found(&text), None);
        let error = facts(CLAUDE, text.as_bytes(), LIMITS).expect_err("refused");
        assert_eq!(error, AdapterError::NoConversation);
        assert!(error.to_string().contains("Claude Code"));
    }

    let after = |lines: usize| "{}\n".repeat(lines) + &line;
    assert_eq!(found(&after(HEAD - 1)), Some(CLAUDE));
    assert_eq!(found(&after(HEAD)), None);
    assert!(facts(CLAUDE, after(HEAD).as_bytes(), LIMITS).is_err());
    assert!(facts(CLAUDE, after(HEAD - 1).as_bytes(), LIMITS).is_ok());
    // A lower limit of lines holds here too, and one for the length of a line.
    let few = |lines| Limits { lines, ..LIMITS };
    assert_eq!(detect(after(4).as_bytes(), few(5)), Some(CLAUDE));
    assert_eq!(detect(after(4).as_bytes(), few(4)), None);
    let mut short = LIMITS;
    short.line.max_bytes = line.len() - 1;
    assert_eq!(detect(line.as_bytes(), short), None);
    short.line.max_bytes = line.len();
    assert_eq!(detect(format!("{line}\n").as_bytes(), short), Some(CLAUDE));
}

#[test]
fn the_format_has_the_name_of_the_specification() {
    assert_eq!(Format::parse("claude-code-jsonl"), Ok(CLAUDE));
    assert_eq!(CLAUDE.as_str(), "claude-code-jsonl");
}

// REQ-NFR-008
#[test]
fn a_line_beyond_the_limits_is_no_entry_and_no_result() {
    let (call, result) = (
        call("c", "Bash", "{}"),
        result("c", r#","content":"long enough""#, ""),
    );
    let bytes = file(&[&start(), &call, &result, &user(r#""last""#, "")]);
    let read = |limits| {
        let mut entries = entries(CLAUDE, &bytes, limits).unwrap();
        let status = |entry: Entry| entry.tool.map(|tool| tool.status);
        let found: Vec<_> = entries.by_ref().map(status).collect();
        (found, entries.other_lines())
    };
    let lines = |lines| Limits { lines, ..LIMITS };
    assert_eq!(read(lines(4)), (vec![Some(Status::Success), None], 2));
    assert_eq!(read(lines(3)), (vec![Some(Status::Success)], 3));
    assert_eq!(read(lines(2)), (vec![Some(Status::Pending)], 3));
    assert_eq!(read(lines(1)), (vec![], 4));
    let mut short = LIMITS;
    short.line.max_bytes = result.len() - 1;
    assert!(call.len() < result.len());
    assert_eq!(read(short), (vec![Some(Status::Pending), None], 2));
}

// REQ-NFR-008: past the limit no result is looked for. The calls count, and the facts say that they are incomplete.
#[test]
fn past_the_limit_of_calls_a_call_is_pending() {
    let edit = |id| call(id, "Edit", r#"{"file_path":"/w/a"}"#);
    let (a, b) = (edit("a"), edit("b"));
    let (done_a, done_b) = (result("a", "", ""), result("b", "", ""));
    let bytes = file(&[&start(), &a, &b, &done_b, &done_a, &edit("c")]);
    let read = |calls| facts(CLAUDE, &bytes, Limits { calls, ..LIMITS }).unwrap();
    let whole = facts_of(&bytes);
    assert!(read(3) == whole && !whole.is_partial());
    let numbers = |facts: &Facts| (facts.tools, facts.edits.items.len(), facts.unpaired);
    assert_eq!(numbers(&whole), (3, 2, 0));
    assert!(read(1).is_partial() && read(0).is_partial());
    assert_eq!(numbers(&read(1)), (3, 1, 2));
    assert_eq!(numbers(&read(0)), (3, 0, 3));
}

// REQ-NFR-008: the line of a result is read again for its call, so the number of results in one line is bounded.
#[test]
fn of_the_results_in_one_line_the_first_sixteen_count() {
    let calls: Vec<String> = (0..17)
        .map(|n| call(&n.to_string(), "Bash", "{}"))
        .collect();
    let item = |n| format!(r#"{{"type":"tool_result","tool_use_id":"{n}","content":"r{n}"}}"#);
    let items: Vec<String> = (0..17).map(item).collect();
    let results = user(&format!("[{}]", items.join(",")), "");
    let mut lines: Vec<&str> = calls.iter().map(String::as_str).collect();
    lines.push(&results);
    let entries = after_start(&lines);
    assert_eq!(entries.len(), 17);
    for (n, entry) in entries.into_iter().enumerate() {
        let expected = (n < 16).then(|| format!("r{n}"));
        assert!(entry.tool.unwrap().result == expected, "call {n}");
    }
}

// REQ-NFR-008: a transcript has a million lines, and its directory can be long.
#[test]
fn a_directory_that_stays_the_same_is_kept_once() {
    let bash = call("c", "Bash", "{}");
    let elsewhere = bash.replace("\"/w\"", "\"/w/sub\"");
    let nowhere = bash.replace("\"/w\"", "7");
    let bytes = file(&[&start(), &bash, &elsewhere, &elsewhere, &nowhere]);
    let facts = facts_of(&bytes);
    let calls = facts.calls.items.iter();
    let cwds: Vec<&Arc<str>> = calls.filter_map(|call| call.cwd.as_ref()).collect();
    let header = facts.cwd.as_ref().unwrap();
    assert!(Arc::ptr_eq(header, cwds[0]) && Arc::ptr_eq(cwds[1], cwds[2]));
    // A line that names none is where the session is.
    assert!(Arc::ptr_eq(header, cwds[3]));
    assert!(cwds[0].as_ref() == "/w" && cwds[1].as_ref() == "/w/sub");
}

// REQ-REDACT-001: capture reads the redacted file. The IDs that join a call and its result come through.
#[test]
fn a_redacted_file_has_the_same_entries_but_for_the_secret() {
    let custom = Custom::new(&["rain or hose".to_string()], &[]).unwrap();
    let options = Options {
        custom: &custom,
        max_bytes: usize::MAX,
        line: LIMITS.line,
    };
    let source = read("main.jsonl");
    let redacted = redact_transcript(&source, &options).unwrap();
    let redacted = redacted.transcript.as_bytes();
    let (before, after) = (entries_of(&source), entries_of(redacted));
    assert_eq!(before.len(), after.len());
    for (a, b) in before.iter().zip(&after) {
        assert_eq!((a.line, a.kind, a.tokens), (b.line, b.kind, b.tokens));
        assert_eq!((a.at, a.end), (b.at, b.end));
        assert!(a.id == b.id && a.files == b.files);
        let status = |entry: &Entry| entry.tool.as_ref().map(|tool| tool.status);
        assert_eq!(status(a), status(b));
    }
    assert!(before[3] != after[3]);
}

// REQ-NFR-006: what is private does not get into a log or a failed assertion.
#[test]
fn debug_output_does_not_show_what_is_private() {
    let bytes = read("main.jsonl");
    let read = entries(CLAUDE, &bytes, LIMITS).unwrap();
    let shown = format!("{read:?} {:?} {:?}", facts_of(&bytes), entries_of(&bytes));
    for private in ["garden", "notes", "toolu", "copied"] {
        assert!(!shown.contains(private));
    }
    assert!(shown.starts_with("Entries { header: Header {"));
}

// REQ-PRIV-004. A call can carry private text even when there is no edit evidence.
#[test]
fn exclusion_also_sees_failed_and_unfinished_calls_and_each_item() {
    use register_adapters::{Known, tried_files};
    let pending = call("a", "Edit", r#"{"file_path":"private/a"}"#).replace("/w", "/other");
    let failed = call("b", "NotebookEdit", r#"{"notebook_path":"/w/private/b"}"#);
    let answer = result("b", r#","is_error":true"#, "");
    let more = assistant(
        r#"{"type":"tool_use","name":"Read","input":{"file_path":"public"}},{"type":"tool_use","name":"MultiEdit","input":{"file_path":"private/c"}}"#,
        "",
    );
    let bytes = file(&[&start(), &pending, &failed, &answer, &more]);
    let tried = tried_files(CLAUDE, &bytes, LIMITS, Known::default()).unwrap();
    let files: Vec<_> = tried
        .map(|(path, cwd)| (path, cwd.unwrap().to_string()))
        .collect();
    assert_eq!(
        files,
        [
            ("private/a".to_string(), "/other".to_string()),
            ("/w/private/b".to_string(), "/w".to_string()),
            ("private/c".to_string(), "/w".to_string()),
        ]
    );
    assert!(
        entries_of(&bytes)
            .iter()
            .all(|entry| entry.files.is_empty())
    );
}

// REQ-PRIV-004, REQ-LINK-008. Even with its answer present, the last call is past the evidence limit.
#[test]
fn exclusion_continues_past_one_hundred_thousand_claude_calls() {
    use register_adapters::{Known, tried_files};
    let mut bytes = format!("{}\n", call("z", "Read", "{}")).repeat(100_000);
    bytes.push_str(&call("a", "Write", r#"{"file_path":"/w/private/last"}"#));
    bytes.push('\n');
    bytes.push_str(&result("a", "", ""));
    let bytes = bytes.as_bytes();
    let mut tried = tried_files(CLAUDE, bytes, LIMITS, Known::default()).unwrap();
    assert_eq!(tried.next().unwrap().0, "/w/private/last");
    drop(tried);
    assert!(
        entries(CLAUDE, bytes, LIMITS)
            .unwrap()
            .all(|entry| entry.files.is_empty())
    );
}
