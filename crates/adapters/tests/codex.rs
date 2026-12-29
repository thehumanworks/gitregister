//! Codex rollout files against fixtures and tables. The fixtures hold invented threads with the shapes that version
//! 0.179 writes; their facts and views were worked out by hand from the rules, not printed by this crate.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use register_adapters::{
    AdapterError, Entry, Facts, Format, Kind, Limits, Status, detect, entries, facts, write_view,
};
use register_core::detect::Custom;
use register_core::json::{Json, write};
use register_core::redaction::{Options, redact_transcript};
use support::{HEADER, difference, facts_json, links, manifest, parse_json};

const CODEX: Format = Format::CodexJsonl;
const LIMITS: Limits = Limits::TRANSCRIPT;
/// How many lines are looked at for the first object.
const HEAD: usize = 1000;

fn directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codex/0.179")
}

fn read(name: &str) -> Vec<u8> {
    fs::read(directory().join(name)).unwrap_or_else(|_| panic!("cannot read {name}"))
}

fn facts_of(bytes: &[u8]) -> Facts {
    facts(CODEX, bytes, LIMITS).expect("a thread")
}

fn entries_of(bytes: &[u8]) -> Vec<Entry> {
    entries(CODEX, bytes, LIMITS).expect("a thread").collect()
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

// REQ-CAPTURE-002, REQ-CAPTURE-010
#[test]
fn each_fixture_has_the_expected_facts() {
    let names = fixtures(".jsonl");
    assert_eq!(names.len(), 4);
    assert_eq!(names, fixtures(".facts.json"));
    for name in names {
        let bytes = read(&format!("{name}.jsonl"));
        assert_eq!(detect(&bytes, LIMITS), Some(CODEX), "{name}");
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
        let transcript = entries(CODEX, &bytes, LIMITS).unwrap();
        let manifest = manifest(&facts_of(&bytes));
        write_view(&manifest, &links(), Some(transcript), &mut view).unwrap();
        let expected = assert_expected(&format!("{name}.view.json"), &parse_json(&view));
        assert!(view == write(&expected), "{name}: the view is not compact");
    }
}

// REQ-CAPTURE-002: a file that went through a program that writes other line ends.
#[test]
fn line_ends_with_a_carriage_return_change_nothing() {
    for name in fixtures(".jsonl") {
        let plain = String::from_utf8(read(&format!("{name}.jsonl"))).unwrap();
        let other = plain.replace('\n', "\r\n");
        assert!(facts_of(plain.as_bytes()) == facts_of(other.as_bytes()));
        assert!(entries_of(plain.as_bytes()) == entries_of(other.as_bytes()));
    }
}

/// A line of this type at 10 seconds.
fn line(kind: &str, payload: &str) -> String {
    format!(r#"{{"timestamp":"1970-01-01T00:00:10Z","type":"{kind}","payload":{payload}}}"#)
}

/// The same line with a number in the file.
fn numbered(line: &str, ordinal: u64) -> String {
    line.replacen('{', &format!(r#"{{"ordinal":{ordinal},"#), 1)
}

/// The line that states a thread, with more members.
fn meta(id: &str, more: &str) -> String {
    line(
        "session_meta",
        &format!(r#"{{"id":"{id}","cwd":"/w"{more}}}"#),
    )
}

/// An event with an item of this type, and more members beside the item.
fn item_with(kind: &str, members: &str, more: &str) -> String {
    let item = format!(r#"{{"type":"{kind}","id":"i"{members}}}"#);
    line(
        "event_msg",
        &format!(r#"{{"type":"item_completed","item":{item}{more}}}"#),
    )
}

fn item(kind: &str, members: &str) -> String {
    item_with(kind, members, "")
}

fn prompt(text: &str) -> String {
    let content = format!(r#","content":[{{"type":"text","text":{text:?}}}]"#);
    item("UserMessage", &content)
}

fn response(text: &str) -> String {
    let content = format!(r#","content":[{{"type":"Text","text":{text:?}}}]"#);
    item("AgentMessage", &content)
}

/// A command that did what it should, in the directory of the thread.
fn command() -> String {
    item(
        "CommandExecution",
        r#","command":["ls"],"cwd":"file:///w","status":"completed","exit_code":0"#,
    )
}

fn patch(path: &str) -> String {
    let changes = format!(r#","changes":{{"{path}":{{"type":"add"}}}},"status":"completed""#);
    item("FileChange", &changes)
}

fn turn(trigger: &str) -> String {
    let payload =
        format!(r#"{{"type":"task_started","turn_attribution":{{"turn_trigger":{trigger}}}}}"#);
    line("event_msg", &payload)
}

/// The numbers are input, of it cached, and output.
fn tokens(total: [u64; 3], last: [u64; 3]) -> String {
    let usage = |[input, cached, output]: [u64; 3]| {
        let sum = input.saturating_add(output);
        format!(
            r#"{{"input_tokens":{input},"cached_input_tokens":{cached},"output_tokens":{output},"reasoning_output_tokens":1,"total_tokens":{sum}}}"#
        )
    };
    let info = format!(
        r#"{{"total_token_usage":{},"last_token_usage":{}}}"#,
        usage(total),
        usage(last)
    );
    line(
        "event_msg",
        &format!(r#"{{"type":"token_count","info":{info}}}"#),
    )
}

fn file(lines: &[&str]) -> Vec<u8> {
    lines.join("\n").into_bytes()
}

/// The file of a main thread with these lines after the first.
fn thread(lines: &[&str]) -> Vec<u8> {
    file(&[&[meta("t", "").as_str()], lines].concat())
}

fn after_meta(lines: &[&str]) -> Vec<Entry> {
    entries_of(&thread(lines))
}

fn one(line: &str) -> Entry {
    let mut entries = after_meta(&[line]);
    assert_eq!(entries.len(), 1);
    entries.remove(0)
}

// REQ-CAPTURE-006: what a person and the model said, from the events alone.
#[test]
fn messages_are_prompts_and_responses() {
    let cases: &[(&str, Option<&str>)] = &[
        (r#"[{"type":"text","text":"a"}]"#, Some("a")),
        (r#"[{"type":"Text","text":"a"}]"#, Some("a")),
        (
            r#"[{"type":"text","text":"a"},{"type":"image","text":"x"},{"type":"text","text":"b"}]"#,
            Some("a\nb"),
        ),
        (r#"[{"type":"text","text":""}]"#, Some("")),
        (r#"[{"type":"local_image","path":"/w/a.png"}]"#, None),
        (
            r#"[{"type":"text","text":7},{"type":"text"},{"text":"a"},"a",null]"#,
            None,
        ),
        ("[]", None),
        ("null", None),
        ("7", None),
    ];
    for (kind, expected_kind) in [
        ("UserMessage", Kind::Prompt),
        ("AgentMessage", Kind::Response),
    ] {
        for (content, expected) in cases {
            let line = item_with(
                kind,
                &format!(r#","content":{content}"#),
                r#","started_at_ms":1,"completed_at_ms":2"#,
            );
            let entries = after_meta(&[&line]);
            assert_eq!(entries.len(), usize::from(expected.is_some()), "{content}");
            for entry in entries {
                assert_eq!((entry.line, entry.kind), (2, expected_kind));
                assert!(entry.text.as_deref() == *expected, "{content}");
                assert!(entry.id.as_deref() == Some("i") && entry.tool.is_none());
                assert_eq!(entry.at.map(|at| at.seconds()), Some(10));
                assert!(entry.end.is_none() && entry.files.is_empty() && !entry.shell);
                assert_eq!(entry.cwd.as_deref(), Some("/w"));
            }
        }
    }
}

// REQ-CAPTURE-006: the conversation is stated twice, and what was sent to the model is not shown beside what happened.
#[test]
fn other_items_and_other_lines_are_no_entries() {
    let sent = r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"a"}]}"#;
    let others = [
        item("Reasoning", r#","content":[{"type":"text","text":"a"}]"#),
        item("HookPrompt", r#","content":[{"type":"text","text":"a"}]"#),
        item("SubAgentActivity", ""),
        item("usermessage", r#","content":[{"type":"text","text":"a"}]"#),
        prompt("a").replace("item_completed", "item_started"),
        prompt("a").replace("event_msg", "response_item"),
        line("event_msg", r#"{"type":"item_completed"}"#),
        line("event_msg", r#"{"type":"item_completed","item":7}"#),
        line("event_msg", "null"),
        line("response_item", sent),
        line("world_state", "{}"),
        meta("t", ""),
        "[]".to_string(),
        "no JSON".to_string(),
        String::new(),
    ];
    let mut lines: Vec<&str> = others.iter().map(String::as_str).collect();
    let last = prompt("b");
    lines.push(&last);
    let bytes = thread(&lines);
    let entries = entries_of(&bytes);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].line, 17);
    assert_eq!(facts_of(&bytes).other_lines, 15);
}

// REQ-CAPTURE-002, REQ-LINK-008: a command is what a shell would be given, so that the link decision finds its words.
#[test]
fn a_command_is_a_shell_call() {
    let cases: &[(&str, Option<&str>)] = &[
        (r#"["ls"]"#, Some("ls")),
        (
            r#"["/bin/zsh","-lc","git status"]"#,
            Some("/bin/zsh -lc 'git status'"),
        ),
        (r#"["echo","it's"]"#, Some(r"echo 'it'\''s'")),
        (r#"["echo","\"a\""]"#, Some(r#"echo '"a"'"#)),
        (
            r#"["a","","$b","c;d","e\nf","*"]"#,
            Some("a '' '$b' 'c;d' 'e\nf' '*'"),
        ),
        (
            r#"["x_1-2.3/4:5,6+7=8@9%0"]"#,
            Some("x_1-2.3/4:5,6+7=8@9%0"),
        ),
        (r#"["a",7,"b"]"#, Some("a b")),
        ("[]", None),
        (r#""ls -l""#, None),
        ("null", None),
    ];
    for (command, expected) in cases {
        let entry = one(&item(
            "CommandExecution",
            &format!(r#","command":{command},"aggregated_output":"o""#),
        ));
        assert!(entry.shell && entry.kind == Kind::Tool && entry.files.is_empty());
        let tool = entry.tool.unwrap();
        assert_eq!(tool.name.as_deref(), Some("shell"));
        assert!(tool.summary.is_none() && tool.result.as_deref() == Some("o"));
        let got = tool.args.as_ref().and_then(|args| args.get("command"));
        assert_eq!(got.and_then(Json::as_str), *expected, "{command}");
        assert_eq!(tool.args.is_some(), expected.is_some(), "{command}");
    }
}

// REQ-CAPTURE-002
#[test]
fn a_call_ends_as_its_status_and_exit_code_say() {
    use Status::{Failure, Success, Unknown};
    for (members, expected) in [
        (r#","status":"completed","exit_code":0"#, Success),
        (r#","status":"completed""#, Success),
        (r#","status":"completed","exit_code":null"#, Success),
        (r#","status":"completed","exit_code":1"#, Failure),
        (r#","status":"completed","exit_code":-1"#, Failure),
        (r#","status":"failed","exit_code":0"#, Failure),
        (r#","status":"failed""#, Failure),
        (r#","exit_code":0"#, Success),
        (r#","exit_code":2"#, Failure),
        (r#","status":"else""#, Unknown),
        (r#","status":7"#, Unknown),
        ("", Unknown),
    ] {
        let tool = one(&item("CommandExecution", members)).tool.unwrap();
        assert_eq!(tool.status, expected, "{members}");
    }
    for (members, expected) in [
        (r#","status":"completed""#, Success),
        (r#","status":"failed""#, Failure),
        (r#","status":"declined""#, Unknown),
        ("", Unknown),
    ] {
        let tool = one(&item("FileChange", members)).tool.unwrap();
        assert_eq!(tool.status, expected, "{members}");
        let tool = one(&item("McpToolCall", members)).tool.unwrap();
        assert_eq!(tool.status, expected, "{members}");
    }
    let is_error = r#","status":"completed","result":{"isError":true}"#;
    let tool = one(&item("McpToolCall", is_error)).tool.unwrap();
    assert_eq!(tool.status, Failure);
}

// REQ-LINK-008: the program states the directory of a command as a URL. The link decision compares paths.
#[test]
fn the_directory_of_a_command_is_a_path() {
    for (stated, expected) in [
        (r#""file:///w/a""#, "/w/a"),
        (r#""file:///w/a%20b/%C3%A9%2f%25""#, "/w/a b/\u{e9}/%"),
        (r#""file://localhost/w/a""#, "/w/a"),
        (r#""file:///""#, "/"),
        // Not an escape, so it stands for itself.
        (r#""file:///w/100%""#, "/w/100%"),
        (r#""file:///w/%zz%4""#, "/w/%zz%4"),
        (r#""file:///w/\u00e9""#, "/w/\u{e9}"),
        (r#""/w/a%20b""#, "/w/a%20b"),
        // No path of this machine, or no text: it stays as it is and matches nothing.
        (r#""file://host/w""#, "file://host/w"),
        (r#""file:///w/%ff""#, "file:///w/%ff"),
        (r#""file:w""#, "file:w"),
        // Without one the thread's own counts.
        ("7", "/w"),
        ("null", "/w"),
    ] {
        let entry = one(&item("CommandExecution", &format!(r#","cwd":{stated}"#)));
        assert_eq!(entry.cwd.as_deref(), Some(expected), "{stated}");
    }
}

// REQ-CAPTURE-006, REQ-LINK-008
#[test]
fn a_call_has_the_times_of_its_item() {
    let millis = |entry: &Entry| {
        let of = |time: Option<register_adapters::Moment>| {
            time.map(|time| time.seconds() * 1000 + u64::from(time.millis().unwrap_or(0)))
        };
        (of(entry.at), of(entry.end))
    };
    let duration = r#","duration":{"secs":2,"nanos":500999999}"#;
    for (members, more, expected) in [
        (
            duration,
            r#","started_at_ms":3001,"completed_at_ms":8002"#,
            (3001, 8002),
        ),
        (duration, r#","completed_at_ms":8002"#, (5502, 8002)),
        (duration, r#","started_at_ms":3001"#, (3001, 10_000)),
        (duration, "", (7500, 10_000)),
        ("", "", (10_000, 10_000)),
        ("", r#","completed_at_ms":8002"#, (8002, 8002)),
        (
            r#","duration":{"secs":2}"#,
            r#","completed_at_ms":8002"#,
            (6002, 8002),
        ),
        (
            r#","duration":{"nanos":2000000}"#,
            r#","completed_at_ms":8002"#,
            (8000, 8002),
        ),
        // A duration that cannot be, and times that cannot be.
        (
            r#","duration":{"secs":18446744073709551615,"nanos":1}"#,
            "",
            (10_000, 10_000),
        ),
        (
            r#","duration":"2s""#,
            r#","completed_at_ms":18446744073709551615"#,
            (10_000, 10_000),
        ),
        ("", r#","completed_at_ms":"8002""#, (10_000, 10_000)),
    ] {
        for kind in ["CommandExecution", "McpToolCall", "FileChange"] {
            let entry = one(&item_with(kind, members, more));
            let expected = (Some(expected.0), Some(expected.1));
            assert_eq!(millis(&entry), expected, "{members}{more}");
        }
    }
    let timeless = |more: &str| {
        let line = item_with("CommandExecution", duration, more);
        millis(&one(&line.replace("\"timestamp\"", "\"time\"")))
    };
    assert_eq!(timeless(""), (None, None));
    assert_eq!(timeless(r#","started_at_ms":3001"#), (Some(3001), None));
}

// REQ-LINK-008: the files that a patch wrote are evidence, and a patch that failed wrote none.
#[test]
fn the_files_of_a_patch_are_those_that_it_wrote() {
    let changes = r#","changes":{"/w/a":{"type":"add"},"/w/b":{"type":"update","move_path":"/w/c"},"/w/d":{"type":"delete","move_path":null},"e":7}"#;
    let entry = |rest: &str| one(&item("FileChange", &format!("{changes}{rest}")));
    let done = entry(r#","status":"completed","stdout":"out","stderr":"""#);
    assert!(done.files == ["/w/a", "/w/b", "/w/c", "/w/d", "e"]);
    assert!(!done.shell);
    let tool = done.tool.unwrap();
    assert_eq!(tool.name.as_deref(), Some("apply_patch"));
    assert!(tool.args.unwrap().get("changes").is_some());
    for rest in [r#","status":"failed""#, r#","status":"declined""#, ""] {
        assert!(entry(rest).files.is_empty(), "{rest}");
    }
    for (rest, expected) in [
        (r#","stdout":"out","stderr":"""#, Some("out")),
        (r#","stdout":"","stderr":"err""#, Some("err")),
        (r#","stdout":"out","stderr":"err""#, Some("out\nerr")),
        (r#","stdout":"","stderr":"""#, None),
        (r#","stdout":7"#, None),
        ("", None),
    ] {
        let result = entry(rest).tool.unwrap().result;
        assert!(result.as_deref() == expected, "{rest}");
    }
    for changes in ["[]", "null", r#""/w/a""#, "{}"] {
        let rest = format!(r#","changes":{changes},"status":"completed""#);
        assert!(one(&item("FileChange", &rest)).files.is_empty());
    }
    assert!(one(&item("FileChange", "")).tool.unwrap().args.is_none());
}

// REQ-CAPTURE-006
#[test]
fn a_call_of_a_server_names_server_and_tool() {
    let name = |members: &str| one(&item("McpToolCall", members)).tool.unwrap().name;
    for (members, expected) in [
        (r#","server":"s","tool":"t""#, Some("s.t")),
        (r#","tool":"t""#, Some("t")),
        (r#","server":"s""#, Some("s")),
        (r#","server":7"#, None),
    ] {
        assert!(name(members).as_deref() == expected, "{members}");
    }
    for (members, expected) in [
        (
            r#","result":{"content":[{"type":"text","text":"a"},{"type":"image"},{"type":"text","text":"b"}]}"#,
            Some("a\nb"),
        ),
        (
            r#","result":{"content":[]},"error":{"message":"e"}"#,
            Some("e"),
        ),
        (r#","result":null,"error":{"message":"e"}"#, Some("e")),
        (r#","error":"e""#, None),
        ("", None),
    ] {
        let entry = one(&item("McpToolCall", members));
        assert!(!entry.shell && entry.files.is_empty() && entry.cwd.as_deref() == Some("/w"));
        assert!(
            entry.tool.unwrap().result.as_deref() == expected,
            "{members}"
        );
    }
    let args = one(&item("McpToolCall", r#","arguments":{"a":[1]}"#)).tool;
    assert!(args.unwrap().args.unwrap().get("a").is_some());
}

// REQ-CAPTURE-006: what the model processed anew, once for each of its replies, on the last response.
#[test]
fn the_tokens_stand_on_the_last_response() {
    let (a, b) = (response("a"), response("b"));
    let (first, second) = (
        tokens([10, 4, 3], [10, 4, 3]),
        tokens([110, 54, 23], [100, 50, 20]),
    );
    let stated = |lines: &[&str]| -> Vec<Option<u64>> {
        let entries = after_meta(lines);
        entries.iter().map(|entry| entry.tokens).collect()
    };
    let command = command();
    // The program repeats an event when nothing new was used.
    let lines: &[&str] = &[&a, &first, &command, &first, &b, &second, &command, &second];
    assert_eq!(stated(lines), [None, None, Some(79), None]);
    // A thread that the model did not answer has used them all the same.
    assert_eq!(
        stated(&[&prompt("p"), &command, &first, &second]),
        [None, Some(79)]
    );
    assert_eq!(stated(&[&a, &b]), [None, None]);
    assert_eq!(stated(&[&first]), []);
    // The total starts again when a thread is taken up later, and goes on from the thread that this one goes on from.
    let again = tokens([5, 1, 2], [5, 1, 2]);
    assert_eq!(stated(&[&a, &first, &second, &again]), [Some(85)]);
    assert_eq!(stated(&[&a, &second]), [Some(70)]);
    let odd = [
        line("event_msg", r#"{"type":"token_count","info":null}"#),
        line("event_msg", r#"{"type":"token_count"}"#),
        second.replace("total_tokens", "x"),
        second.replace("last_token_usage", "x"),
        second.replace("event_msg", "response_item"),
        second.replace("token_count", "tokens"),
    ];
    for odd in &odd {
        assert_eq!(stated(&[&a, &first, odd]), [Some(9)]);
    }
    // More from the cache than there was, and numbers at the end of the range.
    assert_eq!(stated(&[&a, &tokens([1, 9, 2], [1, 9, 2])]), [Some(2)]);
    let most = [u64::MAX, 0, 1];
    assert_eq!(stated(&[&a, &tokens(most, most)]), [Some(u64::MAX)]);
    let none = second.replace("\"cached_input_tokens\"", "\"x\"");
    assert_eq!(stated(&[&a, &none]), [Some(120)]);
}

/// The kind of the lines that count, by the text or the file on them.
fn own_files(lines: &[&str]) -> Vec<String> {
    let entries = entries_of(&file(lines)).into_iter();
    entries.flat_map(|entry| entry.files).collect()
}

// REQ-LINK-008, REQ-CAPTURE-010: what another thread did before this one began is its evidence and not this one's.
#[test]
fn history_of_another_thread_is_no_part_of_this_one() {
    let fork = |start: &str| {
        meta(
            "t",
            &format!(r#","subagent_history_start_ordinal":{start}"#),
        )
    };
    let (a, b, c) = (patch("/w/a"), patch("/w/b"), patch("/w/c"));
    let other = meta("other", "");
    let (a2, b3, c4) = (numbered(&a, 2), numbered(&b, 3), numbered(&c, 4));
    let first = |start: &str| numbered(&fork(start), 0);
    // Where the program says it, by the numbers of the lines, whatever lines there are.
    for (start, expected) in [
        ("0", &["/w/a", "/w/b", "/w/c"][..]),
        ("2", &["/w/a", "/w/b", "/w/c"]),
        ("3", &["/w/b", "/w/c"]),
        ("4", &["/w/c"]),
        ("5", &[]),
    ] {
        assert!(own_files(&[&first(start), &a2, &b3, &c4]) == expected);
        assert!(own_files(&[&first(start), &numbered(&other, 1), &a2, &b3, &c4]) == expected);
    }
    // A line without a number belongs to those before it.
    assert!(own_files(&[&first("3"), &a, &b3, &c]) == ["/w/b", "/w/c"]);
    // Where it does not, every line is this one's, also when a later line states a thread.
    let plain = meta("t", "");
    for stated in [&plain, &other, &line("session_meta", "{}")] {
        for first in [&plain, &fork("null"), &fork(r#""3""#)] {
            assert!(own_files(&[first, &a2, stated, &b3]) == ["/w/a", "/w/b"]);
        }
    }
}

// REQ-LINK-008, REQ-CAPTURE-010: some versions state the end of the file as the end of the history. A turn that began after
// the thread did is the thread's own all the same, and so is all that follows it.
#[test]
fn a_turn_that_is_not_older_than_the_thread_ends_the_history() {
    let id = |millis: &str| format!("01a1a0a3-{millis}-7d11-8a22-1b2c3d4e5f60");
    let (thread, older, same, younger) = (id("0280"), id("027f"), id("0280"), id("0281"));
    let first = |thread: &str, start: u64| {
        let start = format!(r#","subagent_history_start_ordinal":{start}"#);
        numbered(&meta(thread, &start), 0)
    };
    let of_turn = |line: &str, turn: &str| {
        let turn = format!(r#""payload":{{"turn_id":"{turn}","#);
        line.replacen("\"payload\":{", &turn, 1)
    };
    let (a, b, c) = (patch("/w/a"), patch("/w/b"), patch("/w/c"));
    let files = |thread: &str, start: u64, lines: &[&str]| {
        let mut all = vec![first(thread, start)];
        all.extend((1..).zip(lines).map(|(at, line)| numbered(line, at)));
        own_files(&all.iter().map(String::as_str).collect::<Vec<_>>())
    };
    let old = of_turn(&a, &older);
    for turn in [&same, &younger, &younger.to_uppercase()] {
        let own = of_turn(&b, turn);
        assert!(files(&thread, 4, &[&old, &own, &c]) == ["/w/b", "/w/c"]);
        // Also one that says nothing of its turn, or that of an older one.
        assert!(files(&thread, 4, &[&own, &old]) == ["/w/b", "/w/a"]);
        // An event of any type can be the first of a turn, and nothing else can.
        let started = of_turn(&turn_started(), turn);
        assert!(files(&thread, 4, &[&old, &started, &c]) == ["/w/c"]);
        for kind in ["turn_context", "response_item", "session_meta"] {
            let other = started.replace("event_msg", kind);
            assert!(files(&thread, 4, &[&old, &other, &c]).is_empty(), "{kind}");
        }
        // The number that is stated wins when it comes first.
        assert!(files(&thread, 1, &[&old, &own, &c]) == ["/w/a", "/w/b", "/w/c"]);
        assert!(files(&thread, 2, &[&a, &old, &own]) == ["/w/a", "/w/b"]);
    }
    assert!(files(&thread, 4, &[&old, &old, &a]).is_empty());
    // Without a time in the one or the other the number alone counts.
    let own = of_turn(&b, &younger);
    for turn in ["", "turn-2", "f1a1a0a3-0281-4d11-8a22-1b2c3d4e5f60"] {
        let unknown = of_turn(&b, turn);
        assert!(
            files(&thread, 4, &[&old, &unknown, &c]).is_empty(),
            "{turn}"
        );
        assert!(
            files(&thread, 3, &[&old, &unknown, &c]) == ["/w/c"],
            "{turn}"
        );
    }
    for thread in ["t", "01a1a0a3-0280-4d11-8a22-1b2c3d4e5f60"] {
        assert!(files(thread, 4, &[&old, &own, &c]).is_empty(), "{thread}");
        assert!(files(thread, 3, &[&old, &own, &c]) == ["/w/c"], "{thread}");
    }
    // A thread without a stated number has no history, whatever its turns are.
    let plain = meta(&thread, "");
    assert!(own_files(&[&plain, &old, &own]) == ["/w/a", "/w/b"]);
}

fn turn_started() -> String {
    turn(r#""user""#)
}

// REQ-CAPTURE-006: neither the model, the title nor the tokens of the other thread are this one's.
#[test]
fn history_of_another_thread_gives_no_facts() {
    let model = |name: &str| line("turn_context", &format!(r#"{{"model":"{name}"}}"#));
    let theirs = [
        turn(r#""guardian_review""#),
        model("m-1"),
        prompt("theirs"),
        response("theirs"),
        tokens([9, 0, 9], [9, 0, 9]),
    ];
    let mut before = vec![meta("t", r#","subagent_history_start_ordinal":6"#)];
    before.extend(theirs);
    let facts = |own: &[String]| {
        let lines = [&before[..], own].concat();
        let lines = (0..)
            .zip(&lines)
            .map(|(ordinal, line)| numbered(line, ordinal));
        facts_of(lines.collect::<Vec<_>>().join("\n").as_bytes())
    };
    let none = facts(&[]);
    assert_eq!((none.prompts, none.responses, none.tokens), (0, 0, None));
    assert!(none.title.is_none() && none.prompt.is_none());
    assert!(none.provider.model().is_none());
    assert_eq!(none.other_lines, before.len() as u64 - 1);
    let own = facts(&[
        line("world_state", "{}"),
        model("m-2"),
        prompt("ours"),
        response("ours"),
        tokens([9, 0, 9], [1, 0, 2]),
    ]);
    assert_eq!((own.prompts, own.responses, own.tokens), (1, 1, Some(3)));
    assert!(own.title.as_deref() == Some("ours"));
    assert!(own.prompt.is_some_and(|prompt| prompt.start() == "ours"));
    assert_eq!(own.provider.model(), Some("m-2"));
}

// REQ-CAPTURE-002: the program can go on with a thread in a new file. The files joined in order are one transcript.
#[test]
fn the_files_of_one_thread_joined_read_as_one() {
    let base = r#","history_base":{"thread_id":"t","end_ordinal_exclusive":5,"end_byte_offset":9}"#;
    let parts = [
        vec![
            numbered(&meta("t", ""), 0),
            numbered(&prompt("first"), 1),
            numbered(&patch("/w/a"), 2),
            numbered(&response("one"), 3),
            numbered(&tokens([10, 4, 3], [10, 4, 3]), 4),
        ],
        vec![
            numbered(&meta("t", base), 5),
            numbered(&tokens([10, 4, 3], [10, 4, 3]), 6),
            numbered(&prompt("second"), 7),
            numbered(&command(), 8),
            numbered(&response("two"), 9),
            numbered(&tokens([110, 54, 23], [100, 50, 20]), 10),
        ],
        // Not every one says what it goes on from, and then its numbers start again.
        vec![
            numbered(&meta("t", ""), 0),
            numbered(&prompt("third"), 1),
            numbered(&patch("/w/b"), 2),
        ],
    ];
    let bytes = |part: &[String]| (part.join("\n") + "\n").into_bytes();
    let joined = facts_of(&bytes(&parts.concat()));
    assert_eq!(joined.session.as_str(), "codex:t");
    let of_joined = (joined.prompts, joined.responses, joined.tools);
    assert_eq!(of_joined, (3, 2, 3));
    // An event that is repeated at the start of a file counts once.
    assert_eq!(joined.tokens, Some(9 + 70));
    assert!(joined.title.as_deref() == Some("first"));
    let files: Vec<_> = joined.edits.items.iter().map(|edit| &edit.path).collect();
    assert!(files == ["/w/a", "/w/b"]);
    let kinds = |bytes: &[u8]| -> Vec<Kind> {
        let entries = entries_of(bytes).into_iter();
        entries.map(|entry| entry.kind).collect()
    };
    let one_by_one = parts.iter().flat_map(|part| kinds(&bytes(part)));
    assert_eq!(
        kinds(&bytes(&parts.concat())),
        one_by_one.collect::<Vec<_>>()
    );
}

// REQ-CAPTURE-002: Codex compresses its older files. A person is told what the file is and what to do.
#[test]
fn a_compressed_file_is_refused_with_advice() {
    let mark = [0x28, 0xb5, 0x2f, 0xfd];
    let whole = [&mark[..], b"\x04\x00\n", meta("t", "").as_bytes()].concat();
    for bytes in [&mark[..], &whole] {
        assert_eq!(detect(bytes, LIMITS), None);
        for format in [Format::GenericJsonl, Format::ClaudeCodeJsonl, CODEX] {
            let error = entries(format, bytes, LIMITS).map(|_| ()).expect_err("");
            assert_eq!(error, AdapterError::Compressed);
            assert_eq!(facts(format, bytes, LIMITS), Err(error));
        }
    }
    let words = AdapterError::Compressed.to_string();
    assert!(
        words.contains("compressed") && words.contains("`zstd -dc <file> > <another place>.jsonl`")
    );
    // Only at the start, and only the whole mark.
    let late = [b"\n", &mark[..]].concat();
    for bytes in [&mark[..3], &late] {
        let error = facts(CODEX, bytes, LIMITS).expect_err("refused");
        assert_eq!(error, AdapterError::NoThread);
    }
}

/// A line of what was sent to the model or came from it.
fn sent(kind: &str, members: &str) -> String {
    line("response_item", &format!(r#"{{"type":"{kind}"{members}}}"#))
}

fn message(role: &str, content: &str, more: &str) -> String {
    sent(
        "message",
        &format!(r#","id":"m","role":"{role}","content":{content}{more}"#),
    )
}

// REQ-CAPTURE-002: a writer that states no items.
#[test]
fn a_file_without_items_is_read_by_what_was_sent() {
    let text = r#"[{"type":"input_text","text":"a"},{"type":"input_image"},{"type":"input_text","text":"b"}]"#;
    let kinds = |kinds: &str| {
        format!(r#","internal_chat_message_metadata_passthrough":{{"content_item_kinds":{kinds}}}"#)
    };
    for (role, more, expected) in [
        ("user", String::new(), Some((Kind::Prompt, "a\nb"))),
        ("assistant", String::new(), Some((Kind::Response, "a\nb"))),
        ("developer", String::new(), None),
        ("tool", String::new(), None),
        // The program says which parts it wrote itself.
        (
            "user",
            kinds(r#"["user.text","user.image","current_time.reminder"]"#),
            Some((Kind::Prompt, "a")),
        ),
        ("user", kinds(r#"["agents_md.instructions","x","y"]"#), None),
        // A list that does not say it for every part says nothing.
        ("user", kinds(r#"["x","y"]"#), Some((Kind::Prompt, "a\nb"))),
        ("user", kinds("7"), Some((Kind::Prompt, "a\nb"))),
        (
            "assistant",
            kinds(r#"["unknown","unknown","unknown"]"#),
            Some((Kind::Response, "a\nb")),
        ),
    ] {
        let entries = after_meta(&[&message(role, text, &more)]);
        let got = entries
            .first()
            .map(|entry| (entry.kind, entry.text.as_deref().unwrap()));
        assert!(got == expected, "{role}{more}");
        for entry in entries {
            assert!(entry.id.as_deref() == Some("m") && entry.cwd.as_deref() == Some("/w"));
            assert_eq!(entry.at.map(|at| at.seconds()), Some(10));
        }
    }
    let output = message("assistant", r#"[{"type":"output_text","text":"a"}]"#, "");
    assert!(one(&output).text.as_deref() == Some("a"));
    // One item anywhere, and the file is read by its items.
    for line in [prompt("b"), item("Reasoning", "")] {
        let entries = after_meta(&[&output, &line, &output]);
        assert!(entries.iter().all(|entry| entry.line == 3));
    }
    let carried = [
        meta("t", r#","subagent_history_start_ordinal":2"#),
        numbered(&prompt("theirs"), 1),
        numbered(&output, 2),
    ];
    let carried: Vec<&str> = carried.iter().map(String::as_str).collect();
    assert!(entries_of(&file(&carried)).is_empty());
}

// REQ-CAPTURE-002, REQ-LINK-008: such a call says neither that it ran a shell nor what it wrote, so it is no evidence.
#[test]
fn a_call_that_was_sent_has_the_output_of_a_later_line() {
    let call = |id: &str, args: &str| {
        sent(
            "function_call",
            &format!(r#","call_id":"{id}","name":"shell","arguments":{args}"#),
        )
    };
    let output = |kind: &str, id: &str, output: &str| {
        sent(kind, &format!(r#","call_id":"{id}","output":{output}"#)).replace(":10Z", ":12Z")
    };
    let ok = output("function_call_output", "c", r#""r""#);
    let list = r#"[{"type":"input_text","text":"a"},{"type":"input_text","text":"b"}]"#;
    let c = call("c", r#""{\"command\":\"ls\"}""#);
    let cases: Vec<(Vec<String>, Status, Option<&str>)> = vec![
        (vec![], Status::Pending, None),
        (vec![ok.clone()], Status::Unknown, Some("r")),
        (
            vec![output("custom_tool_call_output", "c", list)],
            Status::Unknown,
            Some("a\nb"),
        ),
        (
            vec![output("function_call_output", "c", "null")],
            Status::Unknown,
            None,
        ),
        (
            vec![
                output("function_call_output", "d", r#""x""#),
                ok.clone(),
                output("function_call_output", "c", r#""y""#),
            ],
            Status::Unknown,
            Some("r"),
        ),
        (
            vec![output("message", "c", r#""x""#)],
            Status::Pending,
            None,
        ),
    ];
    for (index, (outputs, status, text)) in cases.iter().enumerate() {
        let early = output("function_call_output", "c", r#""early""#);
        let mut lines = vec![early.as_str(), &c];
        lines.extend(outputs.iter().map(String::as_str));
        let entries = after_meta(&lines);
        assert_eq!(entries.len(), 1, "case {index}");
        let entry = &entries[0];
        assert!(!entry.shell && entry.files.is_empty() && entry.id.as_deref() == Some("c"));
        assert_eq!(entry.at.map(|at| at.seconds()), Some(10));
        let end = entry.end.map(|end| end.seconds());
        assert_eq!(end, (*status != Status::Pending).then_some(12));
        let tool = entry.tool.as_ref().unwrap();
        assert_eq!(tool.status, *status, "case {index}");
        assert!(tool.result.as_deref() == *text, "case {index}");
        assert!(tool.name.as_deref() == Some("shell"));
        let command = tool.args.as_ref().and_then(|args| args.get("command"));
        assert_eq!(command.and_then(Json::as_str), Some("ls"));
    }
    let args = |line: &str| one(line).tool.unwrap().args;
    let text = |text: &str| Some(Json::String(text.to_string()));
    assert!(args(&call("c", r#""{""#)) == text("{"));
    assert!(args(&call("c", "7")).is_none());
    let custom = sent("custom_tool_call", r#","input":"{\"a\":1}""#);
    assert!(args(&custom) == text(r#"{"a":1}"#));
    // The arguments stand two levels deeper in a view than a line of a transcript may be deep.
    let nested = |depth: usize| "[".repeat(depth) + &"]".repeat(depth);
    let quoted = |depth| format!("{:?}", nested(depth));
    assert!(matches!(
        args(&call("c", &quoted(62))),
        Some(Json::Array(_))
    ));
    assert!(args(&call("c", &quoted(63))) == text(&nested(63)));
}

// REQ-NFR-008: past the limit no output is looked for. The calls count, and the facts say that they are incomplete.
#[test]
fn past_the_limit_of_calls_a_call_that_was_sent_is_pending() {
    let call = |id| sent("function_call", &format!(r#","call_id":"{id}""#));
    let output = |id| {
        sent(
            "function_call_output",
            &format!(r#","call_id":"{id}","output":"r""#),
        )
    };
    let lines = [call("a"), output("a"), call("b"), output("b"), call("c")];
    let mut lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let numbers = |lines: &[&str], calls| {
        let bytes = thread(lines);
        let limits = Limits { calls, ..LIMITS };
        let facts = facts(CODEX, &bytes, limits).unwrap();
        let entries = entries(CODEX, &bytes, limits).unwrap();
        let ended = entries.filter(|entry| entry.end.is_some()).count();
        assert_eq!(facts.is_partial(), facts.unpaired > 0);
        (facts.tools, ended, facts.unpaired)
    };
    assert_eq!(numbers(&lines, 3), (3, 2, 0));
    assert_eq!(numbers(&lines, 1), (3, 1, 2));
    assert_eq!(numbers(&lines, 0), (3, 0, 3));
    // Where there are items, those calls are not read, and nothing is missing.
    let patch = patch("/w/a");
    lines.push(&patch);
    assert_eq!(numbers(&lines, 0), (1, 1, 0));
}

// REQ-CAPTURE-010: a thread that a sub-agent worked in names the one that started it.
#[test]
fn the_header_names_the_thread_and_what_started_it() {
    let spawn = |id: &str| {
        format!(
            r#","source":{{"subagent":{{"thread_spawn":{{"parent_thread_id":{id},"depth":1}}}}}}"#
        )
    };
    for (more, parent) in [
        (String::new(), None),
        (r#","source":"exec""#.to_string(), None),
        (r#","parent_thread_id":"p""#.to_string(), Some("codex:p")),
        (spawn(r#""q""#), Some("codex:q")),
        (
            r#","parent_thread_id":"p""#.to_string() + &spawn(r#""q""#),
            Some("codex:p"),
        ),
        (
            r#","parent_thread_id":null"#.to_string() + &spawn(r#""q""#),
            Some("codex:q"),
        ),
        (spawn("7"), None),
        (r#","source":{"subagent":{"other":"x"}}"#.to_string(), None),
        // A fork is a session that a person began.
        (r#","forked_from_id":"p""#.to_string(), None),
        (r#","session_id":"p""#.to_string(), None),
    ] {
        let bytes = file(&[&meta("t", &more)]);
        let facts = facts_of(&bytes);
        assert_eq!(facts.session.as_str(), "codex:t", "{more}");
        let stated = facts.parent.as_ref().map(|key| key.as_str());
        assert_eq!(stated, parent, "{more}");
        assert_eq!(facts.other_lines, 0);
        let entries = entries(CODEX, &bytes, LIMITS).unwrap();
        assert_eq!(entries.header().session, facts.session);
        assert_eq!(entries.header().parent, facts.parent);
    }
}

// REQ-CAPTURE-002, REQ-CAPTURE-010: an ID that no record can hold refuses the file, and the error does not quote it.
#[test]
fn an_id_outside_the_grammar_is_refused() {
    let long = |bytes| "x".repeat(bytes);
    let parent = |id: &str| meta("t", &format!(r#","parent_thread_id":"{id}""#));
    assert!(facts(CODEX, meta(&long(128), "").as_bytes(), LIMITS).is_ok());
    assert!(facts(CODEX, parent(&long(128)).as_bytes(), LIMITS).is_ok());
    for (line, key) in [
        (meta("", ""), "id"),
        (meta("SENTINEL!", ""), "id"),
        (meta(&long(129), ""), "id"),
        (parent(""), "parent_thread_id"),
        (parent("SENTINEL!"), "parent_thread_id"),
        (parent(&long(129)), "parent_thread_id"),
        // No session started itself.
        (parent("t"), "parent_thread_id"),
    ] {
        let bytes = line.as_bytes();
        let error = facts(CODEX, bytes, LIMITS).expect_err("refused");
        assert_eq!(error, AdapterError::BadValue(key));
        let words = error.to_string();
        assert!(words.contains(&format!("`{key}`")) && words.contains("Codex"));
        assert!(!words.contains("SENTINEL") && !words.contains("Claude"));
        assert_eq!(entries(CODEX, bytes, LIMITS).map(|_| ()), Err(error));
        // The file is one of this format all the same, so the person is told what is wrong with it.
        assert_eq!(detect(bytes, LIMITS), Some(CODEX));
    }
}

// REQ-CAPTURE-006
#[test]
fn the_provider_is_what_the_program_says_of_itself() {
    let program = r#","originator":"Codex Desktop","cli_version":"0.180.0-alpha.5""#;
    let model = |name: &str| line("turn_context", &format!(r#"{{"model":{name}}}"#));
    let provider = |lines: &[&str]| facts_of(&file(lines)).provider;
    let first = meta("t", program);
    let again = meta("t", r#","originator":"x","cli_version":"9""#);
    let got = provider(&[&first, &again]);
    assert_eq!((got.kind(), got.agent()), ("codex", Some("codex")));
    assert_eq!(got.client(), Some("Codex-Desktop"));
    assert_eq!(got.version(), Some("0.180.0-alpha.5"));
    assert_eq!(got.model(), None);
    // The last one that a record can hold.
    let models = [r#""m-1""#, r#""m-2[1m]""#, r#""<none>""#, "7"].map(model);
    let got = provider(&[&first, &models[0], &models[1], &models[2], &models[3]]);
    assert_eq!(got.model(), Some("m-2-1m-"));
    let other = models[0].replace("turn_context", "world_state");
    assert_eq!(provider(&[&first, &other]).model(), None);
    let bare = facts_of(line("session_meta", r#"{"id":"t","cli_version":7}"#).as_bytes());
    let fields = (bare.provider.client(), bare.provider.version());
    assert_eq!(fields, (None, None));
    assert!(bare.cwd.is_none() && bare.times.is_none() && bare.directories.items.is_empty());
}

// REQ-CAPTURE-002: what a person typed first.
#[test]
fn the_title_is_one_that_a_person_would_recognise() {
    let title = |lines: &[&str]| facts_of(&thread(lines)).title;
    let (p1, p2, x) = (prompt("p\n1"), prompt("p2"), prompt("x"));
    let user = turn(r#""user""#);
    let automatic = [
        "guardian_review",
        "app_update_resume",
        "resume_interrupted_task",
        "plugin_onboarding",
    ]
    .map(|trigger| turn(&format!("{trigger:?}")));
    let blank = prompt(" ");
    let (tag, spaced) = (prompt("<x>"), prompt(" <x>"));
    let (less, response) = (prompt("a < b"), response("r"));
    let cases: Vec<(Vec<&str>, Option<&str>)> = vec![
        (vec![], None),
        (vec![&response, &p1, &p2], Some("p 1")),
        (vec![&blank, &p1], Some("p 1")),
        (vec![&tag, &spaced, &p1], Some("p 1")),
        (vec![&spaced], None),
        (vec![&less], Some("a < b")),
        (vec![&automatic[0], &x, &x, &user, &p1], Some("p 1")),
        (vec![&automatic[1], &x, &user, &p1], Some("p 1")),
        (vec![&automatic[2], &x, &user, &p1], Some("p 1")),
        (vec![&automatic[3], &x, &user, &p1], Some("p 1")),
        (vec![&user, &p1, &automatic[0], &p2], Some("p 1")),
    ];
    for (index, (lines, expected)) in cases.iter().enumerate() {
        assert!(title(lines).as_deref() == *expected, "case {index}");
    }
    // A turn that says nothing of what began it, or an event that is no turn, is one like any other.
    for odd in [turn("null"), turn("7"), turn(r#""goal""#)] {
        assert!(title(&[&odd, &p1]).as_deref() == Some("p 1"));
        assert!(title(&[&automatic[0], &odd, &p1]).as_deref() == Some("p 1"));
    }
    let other = automatic[0].replace("task_started", "task_complete");
    assert!(title(&[&other, &p1]).as_deref() == Some("p 1"));
    // They stay prompts all the same.
    assert_eq!(after_meta(&[&automatic[0], &x, &tag]).len(), 2);
    // Older versions say it of the whole thread.
    let of_source = |source: &str| {
        let first = meta("t", &format!(r#","thread_source":"{source}""#));
        facts_of(&file(&[&first, &p1])).title
    };
    assert!(of_source("guardian_review").is_none());
    assert!(of_source("subagent").as_deref() == Some("p 1"));
    // Without items, by what was sent.
    let content = |text: &str| format!(r#"[{{"type":"input_text","text":"{text}"}}]"#);
    let sent = |text: &str| message("user", &content(text), "");
    let answer = message("assistant", &content("r"), "");
    let lines = [answer, sent("<x>"), sent("s")];
    assert!(title(&[&lines[0], &lines[1], &lines[2]]).as_deref() == Some("s"));
    assert!(title(&[&lines[2], &p1]).as_deref() == Some("p 1"));
    // A title is cut where a record would cut it, so a line of megabytes is not kept.
    let long = title(&[&prompt(&"x".repeat(1000))]);
    assert_eq!(long.map(|title| title.len()), Some(200));
}

// REQ-QUERY-001: how the session began: the prompt that the title is made of, with its lines, and nothing that the program
// began or wrote.
#[test]
fn the_first_prompt_is_kept_beside_the_title() {
    let first_of = |bytes: &[u8]| {
        let prompt = facts_of(bytes).prompt;
        prompt.map(|prompt| (prompt.start().to_string(), prompt.bytes()))
    };
    let first = |lines: &[&str]| first_of(&thread(lines));
    let (p1, p2, x) = (prompt(" p\n  1\n"), prompt("p2"), prompt("x"));
    let expected = Some(("p\n  1".to_string(), 5));
    let user = turn(r#""user""#);
    let automatic = turn(r#""guardian_review""#);
    let (blank, tag, spaced) = (prompt(" \n"), prompt("<x>"), prompt(" \n<x>"));
    assert!(first(&[&response("r"), &p1, &p2]) == expected);
    assert!(first(&[&blank, &tag, &spaced, &p1]) == expected);
    assert!(first(&[&automatic, &x, &user, &p1]) == expected);
    assert!(first(&[&user, &p1, &automatic, &x]) == expected);
    assert!(first(&[&blank, &tag, &spaced, &automatic, &x]).is_none());
    let of_source = |source: &str| {
        let meta = meta("t", &format!(r#","thread_source":"{source}""#));
        first_of(&file(&[&meta, &p1]))
    };
    assert!(of_source("guardian_review").is_none());
    assert!(of_source("subagent") == expected);
    // What was sent does not count in a file that says what happened.
    let content = r#"[{"type":"input_text","text":"sent"}]"#;
    let sent = message("user", content, "");
    assert!(first(&[&sent]) == Some(("sent".to_string(), 4)));
    assert!(first(&[&sent, &p1]) == expected);
    let long = first(&[&prompt(&"x".repeat(5_000)), &p1]);
    assert!(long == Some(("x".repeat(1_024), 5_000)));
}

// REQ-CAPTURE-002: by the first object of the file.
#[test]
fn a_file_is_recognised_by_its_first_object() {
    let first = meta("t", "");
    let found = |text: &str| detect(text.as_bytes(), LIMITS);
    assert_eq!(found(&first), Some(CODEX));
    let late = format!("no JSON\n[]\n\n{first}\n{}", prompt("a"));
    assert_eq!(found(&late), Some(CODEX));
    let facts_late = facts_of(late.as_bytes());
    assert_eq!((facts_late.prompts, facts_late.other_lines), (1, 3));
    assert_eq!(
        found(&format!("{HEADER}\n{first}")),
        Some(Format::GenericJsonl)
    );
    let claude = r#"{"type":"user","sessionId":"s","uuid":"u"}"#;
    assert_eq!(
        found(&format!("{claude}\n{first}")),
        Some(Format::ClaudeCodeJsonl)
    );
    for text in [
        String::new(),
        "\n".to_string(),
        format!("{{}}\n{first}"),
        format!("[{first}]"),
        line("session_meta", "{}"),
        line("session_meta", r#"{"id":7}"#),
        line("session_meta", "null"),
        line("event_msg", r#"{"id":"t"}"#),
        r#"{"payload":{"id":"t"}}"#.to_string(),
        r#"{"type":"session_meta","id":"t"}"#.to_string(),
    ] {
        assert_eq!(found(&text), None);
        let error = facts(CODEX, text.as_bytes(), LIMITS).expect_err("refused");
        assert_eq!(error, AdapterError::NoThread);
        assert!(error.to_string().contains("Codex"));
    }

    let after = |lines: usize| "[]\n".repeat(lines) + &first;
    assert_eq!(found(&after(HEAD - 1)), Some(CODEX));
    assert_eq!(found(&after(HEAD)), None);
    assert!(facts(CODEX, after(HEAD).as_bytes(), LIMITS).is_err());
    let few = |lines| Limits { lines, ..LIMITS };
    assert_eq!(detect(after(4).as_bytes(), few(5)), Some(CODEX));
    assert_eq!(detect(after(4).as_bytes(), few(4)), None);
    let mut short = LIMITS;
    short.line.max_bytes = first.len() - 1;
    assert_eq!(detect(first.as_bytes(), short), None);
    short.line.max_bytes = first.len();
    assert_eq!(detect(format!("{first}\n").as_bytes(), short), Some(CODEX));
}

#[test]
fn the_format_has_the_name_of_the_specification() {
    assert_eq!(Format::parse("codex-jsonl"), Ok(CODEX));
    assert_eq!(CODEX.as_str(), "codex-jsonl");
    let error = Format::parse("codex").expect_err("no such format");
    for format in [Format::GenericJsonl, Format::ClaudeCodeJsonl, CODEX] {
        assert!(error.to_string().contains(format.as_str()));
    }
}

// REQ-NFR-008
#[test]
fn a_line_beyond_the_limits_is_no_entry() {
    let (first, a, b) = (meta("t", ""), prompt("a"), response("a longer text"));
    let bytes = file(&[&first, &a, &b, &tokens([1, 0, 1], [1, 0, 1])]);
    let read = |limits| {
        let mut entries = entries(CODEX, &bytes, limits).unwrap();
        let tokens: Vec<_> = entries.by_ref().map(|entry| entry.tokens).collect();
        (tokens, entries.other_lines())
    };
    let lines = |lines| Limits { lines, ..LIMITS };
    assert_eq!(read(lines(4)), (vec![None, Some(2)], 1));
    assert_eq!(read(lines(3)), (vec![None, None], 1));
    assert_eq!(read(lines(2)), (vec![None], 2));
    assert_eq!(read(lines(1)), (vec![], 3));
    let mut short = LIMITS;
    short.line.max_bytes = b.len() - 1;
    assert!(a.len() < b.len() && first.len() < b.len());
    assert_eq!(read(short), (vec![None], 2));
}

// REQ-NFR-008: a transcript has a million lines, and its directory can be long.
#[test]
fn a_directory_that_stays_the_same_is_kept_once() {
    let here = command();
    let elsewhere = here.replace("file:///w", "file:///w/sub");
    let facts = facts_of(&thread(&[&here, &elsewhere, &elsewhere]));
    let calls = facts.calls.items.iter();
    let cwds: Vec<&Arc<str>> = calls.filter_map(|call| call.cwd.as_ref()).collect();
    let header = facts.cwd.as_ref().unwrap();
    assert!(Arc::ptr_eq(header, cwds[0]) && Arc::ptr_eq(cwds[1], cwds[2]));
    assert!(cwds[0].as_ref() == "/w" && cwds[1].as_ref() == "/w/sub");
}

// REQ-REDACT-001: capture reads the redacted file.
#[test]
fn a_redacted_file_has_the_same_entries_but_for_the_secret() {
    let custom = Custom::new(&["copy the notes".to_string()], &[]).unwrap();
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
    for (index, (a, b)) in before.iter().zip(&after).enumerate() {
        assert_eq!((a.line, a.kind, a.tokens), (b.line, b.kind, b.tokens));
        assert_eq!((a.at, a.end), (b.at, b.end));
        assert!(a.id == b.id && a.files == b.files && a.cwd == b.cwd);
        assert_eq!(a == b, index != 1, "entry {index}");
    }
}

// REQ-NFR-006: what is private does not get into a log or a failed assertion.
#[test]
fn debug_output_does_not_show_what_is_private() {
    let bytes = read("main.jsonl");
    let read = entries(CODEX, &bytes, LIMITS).unwrap();
    let shown = format!("{read:?} {:?} {:?}", facts_of(&bytes), entries_of(&bytes));
    for private in ["garden", "notes", "exec-", "weather"] {
        assert!(!shown.contains(private));
    }
    assert!(shown.starts_with("Entries { header: Header {"));
}

// REQ-PRIV-004, REQ-LINK-008. No success or result is needed to exclude the contents of a patch.
#[test]
fn exclusion_sees_unfinished_and_failed_changes_and_moves() {
    use register_adapters::{Known, tried_files};
    let pending = patch("private/a").replace("item_completed", "item_started");
    let failed = item(
        "FileChange",
        r#","changes":{"private/b":{"move_path":"private/c"}},"status":"failed""#,
    );
    let prose = prompt("*** Update File: not-a-call");
    let custom = sent(
        "custom_tool_call",
        r#","name":"apply_patch","input":"*** Begin Patch\n*** Add File: private/d\n*** End Patch""#,
    );
    let bytes = thread(&[&pending, &failed, &prose, &custom]);
    let tried = tried_files(CODEX, &bytes, LIMITS, Known::default()).unwrap();
    let files: Vec<_> = tried
        .map(|(file, cwd)| {
            assert_eq!(cwd.as_deref(), Some("/w"));
            file
        })
        .collect();
    assert_eq!(files, ["private/a", "private/b", "private/c", "private/d"]);
    assert!(
        entries_of(&bytes)
            .iter()
            .all(|entry| entry.files.is_empty())
    );
}

// REQ-PRIV-004. The response-item index stops pairing results. Exclusion still sees the call.
#[test]
fn exclusion_continues_past_one_hundred_thousand_codex_calls() {
    use register_adapters::{Known, tried_files};
    let mut bytes = meta("t", "");
    let call = sent("function_call", r#","name":"read","call_id":"z""#);
    bytes.push_str(&format!("\n{call}").repeat(100_000));
    bytes.push('\n');
    bytes.push_str(&sent("function_call", r#","name":"apply_patch","call_id":"a","arguments":"{\"input\":\"*** Begin Patch\\n*** Update File: private/last\\n*** Move to: /w/private/moved\\n*** End Patch\"}""#));
    let bytes = bytes.as_bytes();
    let tried = tried_files(CODEX, bytes, LIMITS, Known::default()).unwrap();
    let files: Vec<_> = tried.map(|(file, _)| file).collect();
    assert_eq!(files, ["private/last", "/w/private/moved"]);
    assert!(
        entries(CODEX, bytes, LIMITS)
            .unwrap()
            .all(|entry| entry.files.is_empty())
    );
}
