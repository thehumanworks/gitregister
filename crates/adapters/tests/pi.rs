//! Invented Pi session files, in the shapes of Pi 1.12 (session format v3).

mod support;

use register_adapters::{
    AdapterError, Format, Kind, Known, Limits, Moment, Status, detect, entries, facts, pi_fork,
    tried_files, write_view,
};
use register_core::json::Json;
use support::{check, difference, ensure, facts_json, manifest, parse_json};

const PI: Format = Format::PiJsonl;
const LIMITS: Limits = Limits::TRANSCRIPT;
const MAIN: &[u8] = include_bytes!("fixtures/pi/v3.jsonl");
const HEAD: &str =
    r#"{"type":"session","version":3,"id":"s","timestamp":"1970-01-01T00:00:00Z","cwd":"/work"}"#;

// REQ-CAPTURE-003
#[test]
fn pi_has_its_own_session_header() {
    assert!(PI.states_session());
    assert_eq!(PI.as_str(), "pi-jsonl");
    assert_eq!(Format::parse("pi-jsonl"), Ok(PI));
    assert_eq!(detect(MAIN, LIMITS), Some(PI));
    for (format, header) in [
        (Format::GenericJsonl, support::HEADER),
        (
            Format::CodexJsonl,
            r#"{"type":"session_meta","payload":{"id":"t"}}"#,
        ),
        (
            Format::ClaudeCodeJsonl,
            r#"{"type":"user","uuid":"u","sessionId":"s"}"#,
        ),
        (
            Format::AntigravityJsonl,
            r#"{"type":"t","source":"s","created_at":"t","step_index":1}"#,
        ),
    ] {
        assert_eq!(detect(header.as_bytes(), LIMITS), Some(format));
        assert!(entries(PI, header.as_bytes(), LIMITS).is_err());
        assert!(entries(format, MAIN, LIMITS).is_err());
    }
    for header in [
        r#"{"type":"session","id":"s"}"#,
        r#"{"type":"session","timestamp":"t","cwd":"/work"}"#,
        r#"{"type":"session","timestamp":"t","id":"s"}"#,
        r#"{"type":"session","cwd":"/work","id":"s"}"#,
        &format!("{{}}\n{HEAD}"),
    ] {
        assert_eq!(detect(header.as_bytes(), LIMITS), None);
        let error = entries(PI, header.as_bytes(), LIMITS).unwrap_err();
        assert!(error.to_string().contains("Pi"));
    }
    for version in ["", r#""version":1,"#, r#""version":2,"#] {
        let old = HEAD.replace(r#""version":3,"#, version);
        assert_eq!(detect(old.as_bytes(), LIMITS), Some(PI));
        assert_eq!(
            facts(PI, old.as_bytes(), LIMITS).unwrap().session.as_str(),
            "pi:s"
        );
    }
    let newer = HEAD.replace(":3,", ":4,");
    assert_eq!(detect(newer.as_bytes(), LIMITS), Some(PI));
    assert_eq!(
        entries(PI, newer.as_bytes(), LIMITS).unwrap_err(),
        AdapterError::Newer
    );
    for bad in [
        HEAD.replace(":3,", ":0,"),
        HEAD.replace(":3,", ":null,"),
        HEAD.replace(r#""s""#, r#""private text""#),
    ] {
        let error = entries(PI, bad.as_bytes(), LIMITS).unwrap_err();
        assert!(!error.to_string().contains("private text"));
    }
}

// REQ-CAPTURE-006, REQ-LINK-006
#[test]
fn pi_facts_and_the_view_agree_with_the_fixture() {
    let session = facts(PI, MAIN, LIMITS).unwrap();
    let expected = parse_json(include_str!("fixtures/pi/v3.facts.json"));
    assert_eq!(difference(&facts_json(&session), &expected), None);
    let all = entries(PI, MAIN, LIMITS).unwrap();
    let mut view = String::new();
    write_view(&manifest(&session), &[], Some(all.clone()), &mut view).unwrap();
    assert!(!view.contains("hidden"));
    let view = parse_json(&view);
    let Some(Json::Array(entries)) = view.get("transcript") else {
        panic!("no entries")
    };
    let ids: Vec<_> = entries
        .iter()
        .map(|e| e.get("id").unwrap().as_str().unwrap())
        .collect();
    assert_eq!(ids, ["u", "a", "e", "w", "s", "c"]);
    let all: Vec<_> = all.collect();
    assert_eq!(all[0].at.and_then(Moment::millis), Some(125));
    assert_eq!(all[1].text.as_deref(), Some("One moment."));
    assert_eq!(all[1].tokens, Some(20));
    assert_eq!(all[2].line, 4);
    assert_eq!(all[2].tokens, None);
    assert_eq!(all[2].end.map(Moment::seconds), Some(5));
    assert_eq!(
        all[2].tool.as_ref().unwrap().result.as_deref(),
        Some("edited")
    );
    assert_eq!(
        all[3].tool.as_ref().unwrap().result.as_deref(),
        Some("written")
    );
    assert_eq!(all[4].tokens, Some(10));
    assert_eq!(
        all[4].tool.as_ref().unwrap().result.as_deref(),
        Some("[main abcdef1] plant\n2 files changed")
    );
    assert_eq!(all[5].kind, Kind::Response);
    assert_eq!(all[5].text.as_deref(), Some("Done."));
}

fn attempts(bytes: &[u8], limits: Limits) -> Vec<String> {
    tried_files(PI, bytes, limits, Known::default())
        .unwrap()
        .map(|(path, cwd)| {
            assert_eq!(cwd.as_deref(), Some("/work"));
            path
        })
        .collect()
}

// REQ-PRIV-004, REQ-LINK-007
#[test]
fn exclusions_see_every_attempt_but_only_confirmed_edits_link() {
    let bytes = [HEAD,
        r#"{"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","name":"edit","id":"e","arguments":{"path":"a"}},{"type":"toolCall","name":"write","id":"w","arguments":{"path":"b"}},{"type":"toolCall","name":"write","id":"x","arguments":{"path":"c"}},{"type":"toolCall","name":"read","id":"r","arguments":{"path":"d"}}]}}"#,
        r#"{"type":"message","message":{"role":"toolResult","toolCallId":"e","isError":true,"content":"failed"}}"#,
        r#"{"type":"message","message":{"role":"toolResult","toolCallId":"w","isError":false}}"#,
    ].join("\n");
    let bytes = bytes.as_bytes();
    let limits = Limits { calls: 1, ..LIMITS };
    for limit in [limits, LIMITS] {
        assert_eq!(attempts(bytes, limit), ["a", "b", "c"]);
    }
    let partial = facts(PI, bytes, limits).unwrap();
    assert!(partial.is_partial());
    assert_eq!(partial.unpaired, 3);
    assert!(partial.edits.items.is_empty());
    let read: Vec<_> = entries(PI, bytes, LIMITS).unwrap().collect();
    assert_eq!(read[0].tool.as_ref().unwrap().status, Status::Failure);
    assert!(read[0].files.is_empty());
    assert_eq!(read[1].files, ["/work/b"]);
    assert_eq!(read[2].tool.as_ref().unwrap().status, Status::Pending);
    assert!(read[2].files.is_empty());
}

// REQ-LINK-007, REQ-PRIV-004
#[test]
fn copied_history_does_not_link_a_fork_to_another_checkouts_commits() {
    let fork = str::from_utf8(MAIN)
        .unwrap()
        .replace(
            r#""cwd":"/work""#,
            r#""cwd":"/work","parentSession":"/old/file.jsonl""#,
        )
        .replace("00:00:00.000", "00:00:06.500");
    let fork = fork.as_bytes();
    assert!(pi_fork(fork, LIMITS));
    assert!(!pi_fork(MAIN, LIMITS));
    let session = facts(PI, fork, LIMITS).unwrap();
    assert!(session.parent.is_none());
    assert!(session.edits.items.is_empty());
    assert!(session.calls.items.is_empty());
    assert_eq!(session.responses, 1);
    assert_eq!(session.tokens, Some(7));
    assert_eq!(attempts(fork, LIMITS), ["./beds/../beans", "/work/peas"]);
}

// REQ-CAPTURE-006
#[test]
fn metadata_is_not_a_prompt_and_usage_counts_once() {
    let file = [HEAD,
        r#"{"type":"model_change","modelId":"router"}"#,
        r#"{"type":"custom_message","content":"a"}"#,
        r#"{"type":"message","message":{"role":"system","content":"b"}}"#,
        r#"{"type":"message","message":{"role":"bashExecution","command":"git commit"}}"#,
        r#"{"type":"message","message":{"role":"assistant","content":[{"type":"thinking","thinking":"c"}],"usage":{"totalTokens":11}}}"#,
        r#"{"type":"message","message":{"role":"user","content":"Do it","timestamp":1234}}"#,
        r#"{"type":"message","message":{"role":"assistant","content":[{"type":"toolCall","id":"p","name":"powershell","arguments":{"command":"ls"}}]}}"#,
        r#"{"type":"usage","usage":{"totalTokens":17,"input":6}}"#,
        r#"{"type":"branch_summary","usage":{"input":1}}"#,
        r#"{"type":"compaction","usage":{"output":2}}"#,
        r#"{"type":"session_info","name":"Former title"}"#,
        r#"{"type":"session_info","name":""}"#,
        r#"{"type":"context_edit","replacement":null}"#,
        r#"{"type":"message","message":{"role":"user","content":"unfinished"#,
    ].join("\r\n");
    let session = facts(PI, file.as_bytes(), LIMITS).unwrap();
    assert_eq!(
        (session.prompts, session.responses, session.tools),
        (1, 0, 1)
    );
    assert_eq!(session.title.as_deref(), Some("Do it"));
    assert_eq!(session.provider.model(), Some("router"));
    assert_eq!(session.times.unwrap().started.seconds(), 1);
    assert_eq!(session.tokens, Some(31));
    assert_eq!(session.calls.items.len(), 1);
    assert_eq!(session.calls.items[0].command.as_deref(), Some("ls"));
}

// REQ-STORE-005
#[test]
fn a_line_can_hold_more_calls_than_a_file_can_have_entries() {
    let file = [HEAD, r#"{"type":"message","message":{"role":"assistant","content":[{"type":"text","text":"a"},{"type":"toolCall","name":"a","id":"1"},{"type":"toolCall","name":"b","id":"2"}]}}"#].join("\n");
    let read = |lines| entries(PI, file.as_bytes(), Limits { lines, ..LIMITS });
    assert_eq!(
        read(2).unwrap_err(),
        AdapterError::TooManyEntries { limit: 2 }
    );
    assert_eq!(read(3).unwrap().count(), 3);
    assert_eq!(read(1).unwrap().count(), 0);
}

// REQ-CAPTURE-005, REQ-CAPTURE-006
#[test]
fn out_of_order_results_pair_once_within_the_call_limit() {
    check(2000, 16, |rng, size| {
        let cap = rng.below(size + 1);
        let limits = Limits {
            calls: cap,
            ..LIMITS
        };
        let calls = (0..size)
            .map(|index| format!(r#"{{"type":"toolCall","name":"bash","id":"{index}"}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let mut file = format!(
            "{HEAD}\n{{\"type\":\"message\",\"message\":{{\"role\":\"assistant\",\"content\":[{calls}]}}}}\n"
        );
        let mut expected = vec![None; size];
        for n in 0..size * 2 {
            let id = rng.below(size + 2);
            if id < cap {
                expected[id].get_or_insert(n.to_string());
            }
            file.push_str(&format!("{{\"type\":\"message\",\"message\":{{\"role\":\"toolResult\",\"toolCallId\":\"{id}\",\"content\":\"{n}\",\"isError\":false}}}}\n"));
        }
        let mut read = entries(PI, file.as_bytes(), limits).unwrap();
        ensure(read.unpaired() == (size - cap) as u64, "limit")?;
        for result in expected {
            let entry = read.next().ok_or("missing call")?;
            let tool = entry.tool.ok_or("missing tool")?;
            ensure(tool.result == result, "wrong result")?;
            let status = if result.is_some() {
                Status::Success
            } else {
                Status::Pending
            };
            ensure(tool.status == status, "wrong status")?;
            if rng.one_in(4) {
                read = read.clone();
            }
        }
        ensure(read.next().is_none(), "extra call")
    });
}

// REQ-LINK-007
#[test]
fn ambiguous_or_stale_results_do_not_credit_an_edit() {
    let edit = r#"{"type":"toolCall","id":"x","name":"write","arguments":{"path":"notes"}}"#;
    let message = |items: &str| {
        format!(r#"{{"type":"message","message":{{"role":"assistant","content":[{items}]}}}}"#)
    };
    let one = message(edit);
    let two = message(&format!("{edit},{edit}"));
    let next = r#"{"type":"message","message":{"role":"user","content":"Next"}}"#;
    let result = r#"{"type":"message","message":{"role":"toolResult","toolCallId":"x","toolName":"write","isError":false}}"#;
    for file in [
        [HEAD, &two, result].join("\n"),
        [HEAD, &one, next, result].join("\n"),
        [HEAD, &one, &result.replace("write", "edit")].join("\n"),
        [HEAD, &one, &result.replace("false", "null")].join("\n"),
    ] {
        for calls in [1, 2] {
            let facts = facts(PI, file.as_bytes(), Limits { calls, ..LIMITS }).unwrap();
            assert!(facts.edits.items.is_empty());
        }
    }
    let file = [HEAD, &one, next, &one, result].join("\n");
    let read: Vec<_> = entries(PI, file.as_bytes(), LIMITS).unwrap().collect();
    assert!(read[0].files.is_empty());
    assert_eq!(read[2].files, ["/work/notes"]);
}

// REQ-LINK-007, REQ-PRIV-004
#[test]
fn local_paths_resolve_against_the_session_directory_only() {
    for (path, expected) in [
        ("../outside", "/outside"),
        ("./x//y/../z", "/work/x/z"),
        ("file://localhost/private/a%20b", "/private/a b"),
        ("file:///work/%23a?view#code", "/work/#a"),
        ("file:///work/p%3F#section", "/work/p?"),
        ("a#b?c", "/work/a#b?c"),
        ("file://remote/other", "file://remote/other"),
        ("~/home", "~/home"),
    ] {
        let file = str::from_utf8(MAIN)
            .unwrap()
            .replace("./beds/../beans", path);
        let session = facts(PI, file.as_bytes(), LIMITS).unwrap();
        assert_eq!(session.edits.items[0].path, expected);
    }
    let file = str::from_utf8(MAIN)
        .unwrap()
        .replace("/work", &format!("/{}", "x".repeat(4096)));
    let session = facts(PI, file.as_bytes(), LIMITS).unwrap();
    assert!(session.cwd.is_none());
    assert_eq!(session.edits.items[0].path, "./beds/../beans");
}

fn nested(calls: &str, complete: bool) -> String {
    let parent = r#"{"type":"message","timestamp":"1970-01-01T00:00:03Z","message":{"role":"assistant","content":[{"type":"toolCall","id":"p","name":"codemode","arguments":{}}],"usage":{"totalTokens":8}}}"#;
    let result = format!(
        r#"{{"type":"message","timestamp":"1970-01-01T00:00:09Z","message":{{"role":"toolResult","toolCallId":"p","toolName":"codemode","isError":true,"usage":{{"totalTokens":5}},"nestedCalls":{{"calls":[{calls}],"complete":{complete}}}}}}}"#
    );
    [HEAD, parent, &result].join("\n")
}

// REQ-LINK-007, REQ-PRIV-004, REQ-CAPTURE-006
#[test]
fn a_failed_parent_can_have_successful_nested_writes() {
    let calls = [
        r#"{"id":"p/1","name":"write","status":"ok","arguments":{"path":"one"}}"#,
        r#"{"id":"p/2","name":"edit","status":"error","arguments":{"path":"two"},"error":"not found"}"#,
        r#"{"id":"p/3","name":"bash","status":"ok","arguments":{"command":"pwd"},"durationMs":100}"#,
        r#"{"id":"p/4","name":"bash","status":"error","arguments":{"command":"git commit"}}"#,
    ];
    let file = nested(&calls.join(","), true);
    let file = file.as_bytes();
    let all: Vec<_> = entries(PI, file, LIMITS).unwrap().collect();
    assert_eq!(all.len(), 5);
    assert_eq!(all[0].tool.as_ref().unwrap().status, Status::Failure);
    assert_eq!(all[1].id.as_deref(), Some("p/1"));
    assert_eq!(all[1].files, ["/work/one"]);
    assert!(all[2].files.is_empty());
    assert_eq!(all[2].tool.as_ref().unwrap().status, Status::Failure);
    assert_eq!(
        all[2].tool.as_ref().unwrap().result.as_deref(),
        Some("not found")
    );
    let session = facts(PI, file, LIMITS).unwrap();
    assert_eq!(session.tokens, Some(13));
    assert_eq!(session.calls.items.len(), 1);
    assert_eq!(session.calls.items[0].command.as_deref(), Some("pwd"));
    assert_eq!(session.calls.items[0].start.unwrap().seconds(), 3);
    assert_eq!(session.calls.items[0].end.unwrap().seconds(), 9);
    assert!(!session.is_partial());
    assert_eq!(
        attempts(file, Limits { calls: 0, ..LIMITS }),
        ["one", "two"]
    );
    assert_eq!(
        entries(PI, file, Limits { lines: 3, ..LIMITS }).unwrap_err(),
        AdapterError::TooManyEntries { limit: 3 }
    );
}

// REQ-PRIV-004, REQ-LINK-007
#[test]
fn missing_nested_metadata_leaves_evidence_partial() {
    for (calls, complete) in [
        (
            r#"{"id":"p/1","name":"edit","status":"unfinished","arguments":{"path":"one"}}"#,
            true,
        ),
        (
            r#"{"id":"p/1","name":"write","status":"ok","argumentsBytes":12345}"#,
            true,
        ),
        (
            r#"{"id":"p/1","name":"write","status":"ok","arguments":{}}"#,
            true,
        ),
        ("", false),
        ("null", true),
    ] {
        let file = nested(calls, complete);
        let facts = facts(PI, file.as_bytes(), LIMITS).unwrap();
        assert!(facts.incomplete_tools && facts.is_partial());
        assert!(facts.edits.items.is_empty());
    }
}
