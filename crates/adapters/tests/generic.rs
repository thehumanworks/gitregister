//! The generic format against its fixtures: each `<name>.jsonl` has its facts and its view beside it, or why it is
//! refused. They were written from FORMATS sections 5.1 and 5.2, not printed by this crate.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use register_adapters::{
    AdapterError, Entry, Facts, Format, Kind, Limits, Links, detect, entries, facts, write_summary,
    write_view,
};
use register_core::json::{Json, JsonError, write};
use register_core::record::{derive_prompt, derive_title};
use support::{HEADER, difference, facts_json, links, manifest, parse_json};

const GENERIC: Format = Format::GenericJsonl;
const LIMITS: Limits = Limits::TRANSCRIPT;

fn directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/generic")
}

fn read(name: &str) -> Vec<u8> {
    fs::read(directory().join(name)).unwrap_or_else(|_| panic!("cannot read {name}"))
}

fn expected(name: &str) -> Json {
    parse_json(&String::from_utf8(read(name)).unwrap())
}

fn facts_of(bytes: &[u8]) -> Facts {
    facts(GENERIC, bytes, LIMITS).expect("a transcript")
}

fn entries_of(bytes: &[u8]) -> Vec<Entry> {
    entries(GENERIC, bytes, LIMITS)
        .expect("a transcript")
        .collect()
}

fn view_of(bytes: &[u8]) -> String {
    let mut out = String::new();
    let transcript = entries(GENERIC, bytes, LIMITS).expect("a transcript");
    write_view(
        &manifest(&facts_of(bytes)),
        &links(),
        Some(transcript),
        &mut out,
    )
    .unwrap();
    out
}

fn transcript(lines: &[&str]) -> Vec<u8> {
    let mut text = HEADER.to_string();
    for line in lines {
        text.push('\n');
        text.push_str(line);
    }
    text.into_bytes()
}

fn assert_same(name: &str, got: &Json, expected: &Json) {
    if let Some(place) = difference(got, expected) {
        panic!("{name} differs at {place}");
    }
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

#[test]
fn every_fixture_says_what_is_expected_of_it() {
    let with_facts = fixtures(".facts.json");
    assert_eq!(with_facts, fixtures(".view.json"));
    let refused = fixtures(".refused.json");
    assert!(with_facts.is_disjoint(&refused));
    let all: BTreeSet<String> = with_facts.union(&refused).cloned().collect();
    assert_eq!(all, fixtures(".jsonl"));
    assert_eq!(all.len(), 15);
}

// REQ-CAPTURE-003, REQ-NFR-007
#[test]
fn each_fixture_has_the_expected_facts() {
    for name in fixtures(".facts.json") {
        let got = facts_json(&facts_of(&read(&format!("{name}.jsonl"))));
        let expected = expected(&format!("{name}.facts.json"));
        assert_same(&format!("{name}.facts.json"), &got, &expected);
    }
}

// REQ-CAPTURE-006
#[test]
fn each_fixture_has_the_expected_view() {
    for name in fixtures(".view.json") {
        let got = view_of(&read(&format!("{name}.jsonl")));
        let expected = expected(&format!("{name}.view.json"));
        assert_same(&format!("{name}.view.json"), &parse_json(&got), &expected);
        assert!(got == write(&expected), "{name}: the view is not compact");
    }
}

// REQ-CAPTURE-006
#[test]
fn without_a_transcript_the_view_is_a_summary() {
    let manifest = manifest(&facts_of(&read("example.jsonl")));
    let mut got = String::new();
    write_view(
        &manifest,
        &links(),
        None::<std::iter::Empty<Entry>>,
        &mut got,
    )
    .unwrap();
    let expected = expected("example.summary.json");
    assert_same("example.summary.json", &parse_json(&got), &expected);
}

// REQ-SERVE-002: from the ledger alone it is the same summary without the title. Without an entry there is only the key.
#[test]
fn the_ledger_alone_gives_a_summary() {
    let manifest = manifest(&facts_of(&read("example.jsonl")));
    let session = manifest.body().session();
    let of = |body, links: Links<'_>| {
        let mut got = String::new();
        write_summary(session, body, links, &mut got).unwrap();
        got
    };
    let links = links();
    let expected = write(&expected("example.summary.json"));
    let untitled = expected.replacen("\"title\":\"Pick up issue 1.\"", "\"title\":null", 1);
    assert_ne!(untitled, expected);
    assert_eq!(of(Some(manifest.body()), Links::Whole(&links)), untitled);
    let unknown = of(None, Links::NotRead);
    for part in [
        "\"provider\":{\"kind\":\"my-agent\",\"label\":\"my-agent\",\"agent\":null,\"model\":null,\"client\":null,\"version\":null}",
        "\"startedAt\":null,\"endedAt\":null",
        "\"links\":[],\"metrics\":{\"steps\":null,\"tokens\":null,\"costUsd\":null,\"activeDurationMs\":null}",
        "\"redacted\":[\"transcript\",\"links\"]",
        "\"nativeId\":\"run_42\"",
    ] {
        assert!(unknown.contains(part), "{part}: {unknown}");
    }
}

/// The form of an error in the files `*.refused.json`.
fn refusal(error: &AdapterError) -> &'static str {
    match error {
        AdapterError::HeaderNotJson(JsonError::ByteOrderMark(0)) => {
            r#"{"line":1,"error":"header-not-json","reason":"byte-order-mark"}"#
        }
        AdapterError::Newer => r#"{"line":1,"error":"newer"}"#,
        _ => "another error",
    }
}

// REQ-CAPTURE-003, REQ-NFR-007
#[test]
fn the_fixtures_that_cannot_be_read_are_refused() {
    for name in fixtures(".refused.json") {
        let bytes = read(&format!("{name}.jsonl"));
        let error = facts(GENERIC, &bytes, LIMITS).expect_err("refused");
        let expected = expected(&format!("{name}.refused.json"));
        assert!(refusal(&error) == write(&expected), "{name}: {error}");
        let entries = entries(GENERIC, &bytes, LIMITS).map(|_| ());
        assert_eq!(entries, Err(error), "{name}");
    }
}

// REQ-CAPTURE-003
#[test]
fn a_header_that_does_not_fit_is_refused_and_the_error_says_why() {
    use AdapterError::{BadValue, Empty, HeaderNotJson, MissingKey, Newer, NotAHeader, WrongType};
    let long_provider = format!(
        r#"{{"gitregister":"transcript","v":1,"provider":"{}","session":"s"}}"#,
        "a".repeat(33)
    );
    let long_parent = format!(
        r#"{{"gitregister":"transcript","v":1,"provider":"a","session":"s","parent":"{}"}}"#,
        "p".repeat(129)
    );
    let cases: &[(&str, AdapterError, &str)] = &[
        ("", Empty, "empty"),
        ("\n", HeaderNotJson(JsonError::UnexpectedEnd(0)), "line 1"),
        (
            "hello",
            HeaderNotJson(JsonError::ExpectedValue(0)),
            "line 1",
        ),
        ("[]", NotAHeader, r#""gitregister":"transcript""#),
        ("{}", NotAHeader, "line 1"),
        (r#"{"type":"user","v":2}"#, NotAHeader, "line 1"),
        (r#"{"gitregister":1,"v":1}"#, NotAHeader, "line 1"),
        (
            r#"{"gitregister":"Transcript","v":1}"#,
            NotAHeader,
            "line 1",
        ),
        (r#"{"gitregister":"transcript"}"#, MissingKey("v"), "`v`"),
        (
            r#"{"gitregister":"transcript","v":"1"}"#,
            WrongType("v"),
            "`v`",
        ),
        (
            r#"{"gitregister":"transcript","v":1.0}"#,
            WrongType("v"),
            "`v`",
        ),
        (
            r#"{"gitregister":"transcript","v":-1}"#,
            WrongType("v"),
            "`v`",
        ),
        (
            r#"{"gitregister":"transcript","v":2e0}"#,
            WrongType("v"),
            "`v`",
        ),
        (
            r#"{"gitregister":"transcript","v":null}"#,
            WrongType("v"),
            "`v`",
        ),
        (
            r#"{"gitregister":"transcript","v":0}"#,
            BadValue("v"),
            "`v`",
        ),
        (
            r#"{"gitregister":"transcript","v":2}"#,
            Newer,
            "update gitregister",
        ),
        // A newer version may have other keys, so nothing else is asked of it. This number fits no integer type.
        (
            r#"{"gitregister":"transcript","v":99999999999999999999999,"provider":5}"#,
            Newer,
            "update gitregister",
        ),
        (
            r#"{"gitregister":"transcript","v":1,"session":"s"}"#,
            MissingKey("provider"),
            "`provider`",
        ),
        (
            r#"{"gitregister":"transcript","v":1,"provider":"a"}"#,
            MissingKey("session"),
            "`session`",
        ),
        (
            r#"{"gitregister":"transcript","v":1,"provider":null,"session":"s"}"#,
            WrongType("provider"),
            "`provider`",
        ),
        (
            r#"{"gitregister":"transcript","v":1,"provider":"a","session":42}"#,
            WrongType("session"),
            "`session`",
        ),
        (
            r#"{"gitregister":"transcript","v":1,"provider":"My-Agent","session":"s"}"#,
            BadValue("provider"),
            "`provider`",
        ),
        (&long_provider, BadValue("provider"), "`provider`"),
        (
            r#"{"gitregister":"transcript","v":1,"provider":"a","session":"a:b"}"#,
            BadValue("session"),
            "`session`",
        ),
        (
            r#"{"gitregister":"transcript","v":1,"provider":"a","session":""}"#,
            BadValue("session"),
            "`session`",
        ),
        // REQ-CAPTURE-010
        (
            r#"{"gitregister":"transcript","v":1,"provider":"a","session":"s","parent":"s"}"#,
            BadValue("parent"),
            "`parent`",
        ),
        (
            r#"{"gitregister":"transcript","v":1,"provider":"a","session":"s","parent":""}"#,
            BadValue("parent"),
            "`parent`",
        ),
        (
            r#"{"gitregister":"transcript","v":1,"provider":"a","session":"s","parent":"a:r"}"#,
            BadValue("parent"),
            "`parent`",
        ),
        (&long_parent, BadValue("parent"), "`parent`"),
        (
            r#"{"gitregister":"transcript","v":1,"provider":"a","session":"s","parent":7}"#,
            WrongType("parent"),
            "`parent`",
        ),
        (
            r#"{"gitregister":"transcript","v":1,"provider":"a","session":"s","parent":null}"#,
            WrongType("parent"),
            "`parent`",
        ),
    ];
    for (index, (text, expected, words)) in cases.iter().enumerate() {
        let error = facts(GENERIC, text.as_bytes(), LIMITS).expect_err("refused");
        assert_eq!(&error, expected, "case {index}");
        assert!(error.to_string().contains(words), "case {index}");
        let entries = entries(GENERIC, text.as_bytes(), LIMITS).map(|_| ());
        assert_eq!(entries, Err(error), "case {index}");
    }
}

// REQ-CAPTURE-010: the parent is of the provider of the session, and the longest ID is allowed.
#[test]
fn the_header_can_name_the_session_that_started_this_one() {
    let native = "p".repeat(128);
    for (more, parent) in [
        (String::new(), None),
        (r#","parent":"r""#.to_string(), Some("a:r".to_string())),
        // The names are case-sensitive.
        (r#","parent":"S""#.to_string(), Some("a:S".to_string())),
        (
            format!(r#","parent":"{native}""#),
            Some(format!("a:{native}")),
        ),
        // Of two members with one name the first counts, as everywhere in the format.
        (
            r#","parent":"r","parent":7"#.to_string(),
            Some("a:r".to_string()),
        ),
    ] {
        let text =
            format!(r#"{{"gitregister":"transcript","v":1,"provider":"a","session":"s"{more}}}"#);
        let bytes = text.as_bytes();
        let facts = facts_of(bytes);
        let stated = facts.parent.as_ref().map(|key| key.as_str());
        assert_eq!(stated, parent.as_deref());
        let entries = entries(GENERIC, bytes, LIMITS).expect("a transcript");
        assert_eq!(entries.header().parent, facts.parent);
        assert_eq!(facts.session.as_str(), "a:s");
        // The view of FORMATS 5.2 has no field for it.
        assert!(view_of(bytes) == view_of(HEADER.as_bytes()));
    }
}

// REQ-CAPTURE-003: an error names keys and rules, never what the file holds.
#[test]
fn an_error_does_not_quote_the_file() {
    for text in [
        "SENTINEL",
        r#"{"SENTINEL":1}"#,
        r#"{"gitregister":"SENTINEL"}"#,
        r#"{"gitregister":"transcript","v":"SENTINEL"}"#,
        r#"{"gitregister":"transcript","v":1,"provider":"SENTINEL","session":"s"}"#,
        r#"{"gitregister":"transcript","v":1,"provider":"a","session":"SENTINEL!"}"#,
        r#"{"gitregister":"transcript","v":1,"provider":"a","session":"s","parent":"SENTINEL!"}"#,
    ] {
        let error = facts(GENERIC, text.as_bytes(), LIMITS).expect_err("refused");
        assert!(!format!("{error} {error:?}").contains("SENTINEL"));
    }
}

// REQ-CAPTURE-003
#[test]
fn the_formats_have_the_names_of_the_specification() {
    assert_eq!(Format::parse("generic-jsonl"), Ok(GENERIC));
    assert_eq!(GENERIC.as_str(), "generic-jsonl");
    for name in ["gemini-jsonl", "", "Generic-jsonl"] {
        let error = Format::parse(name).expect_err("not read by this version");
        assert_eq!(error, AdapterError::UnsupportedFormat);
        assert!(error.to_string().contains("generic-jsonl"));
    }
}

// REQ-CAPTURE-003
#[test]
fn the_format_is_recognised_by_its_header() {
    let is_generic = |bytes: &[u8]| detect(bytes, LIMITS) == Some(GENERIC);
    assert!(is_generic(&read("example.jsonl")));
    assert!(is_generic(&read("header-only.jsonl")));
    assert!(is_generic(&read("crlf.jsonl")));
    // The format is known; `facts` says that the version is not.
    assert!(is_generic(&read("version-2.jsonl")));
    assert!(is_generic(br#"{"v":0,"gitregister":"transcript"}"#));
    assert!(!is_generic(&read("byte-order-mark.jsonl")));
    for text in [
        "",
        "\n",
        "[]",
        r#""gitregister""#,
        r#"{"gitregister":"transcripts"}"#,
        r#"{"type":"user","message":{"gitregister":"transcript"}}"#,
    ] {
        assert!(!is_generic(text.as_bytes()));
    }
    let second_line = ["{}\n", HEADER].concat();
    assert!(!is_generic(second_line.as_bytes()));
}

// REQ-NFR-008
#[test]
fn a_header_beyond_the_limits_is_refused() {
    let mut limits = LIMITS;
    limits.line.max_bytes = HEADER.len() - 1;
    let error = facts(GENERIC, HEADER.as_bytes(), limits).expect_err("refused");
    assert_eq!(
        error,
        AdapterError::HeaderNotJson(JsonError::TooLong(HEADER.len() - 1))
    );
    assert_eq!(detect(HEADER.as_bytes(), limits), None);
    limits.line.max_bytes = HEADER.len();
    assert!(facts(GENERIC, HEADER.as_bytes(), limits).is_ok());
}

// REQ-NFR-008: lines beyond the length and the depth of FORMATS section 5 are text.
#[test]
fn a_line_beyond_the_limits_is_no_entry() {
    let prompt = |text: &str| format!(r#"{{"kind":"prompt","text":"{text}"}}"#);
    let around = prompt("").len();
    let longest = prompt(&"x".repeat(8 * 1024 * 1024 - around));
    let too_long = prompt(&"x".repeat(8 * 1024 * 1024 - around + 1));
    // The object of the line is the first of the 64 levels.
    let nested = |levels: usize| {
        let (open, close) = ("[".repeat(levels), "]".repeat(levels));
        format!(r#"{{"kind":"tool","tool":{{"args":{open}{close}}}}}"#)
    };
    let (deepest, too_deep) = (nested(62), nested(63));
    let bytes = transcript(&[&longest, &too_long, &deepest, &too_deep, &prompt("last")]);
    let entries = entries_of(&bytes);
    let lines: Vec<u64> = entries.iter().map(|entry| entry.line).collect();
    assert_eq!(lines, [2, 4, 6]);
    assert_eq!(
        entries[0].text.as_ref().map(String::len),
        Some(8 * 1024 * 1024 - around)
    );
    let facts = facts_of(&bytes);
    assert_eq!((facts.prompts, facts.tools, facts.other_lines), (2, 1, 2));
    // The view wraps the arguments in five more levels, and is written whole.
    let view = view_of(&transcript(&[&deepest]));
    assert!(view.contains(&format!(
        r#""args":{}{},"summary""#,
        "[".repeat(62),
        "]".repeat(62)
    )));
}

// REQ-NFR-008: 1,000,000 lines, the header among them.
#[test]
fn a_line_after_the_last_one_that_is_read_is_no_entry() {
    let mut bytes = HEADER.as_bytes().to_vec();
    bytes.resize(bytes.len() + 999_999, b'\n');
    for _ in 0..3 {
        bytes.extend_from_slice(b"{\"kind\":\"prompt\"}\n");
    }
    let entries = entries_of(&bytes);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].line, 1_000_000);
    let got = facts_of(&bytes);
    assert_eq!((got.prompts, got.other_lines), (1, 999_998 + 2));

    let mut limits = LIMITS;
    limits.lines = 3;
    let bytes = transcript(&[r#"{"kind":"prompt"}"#; 5]);
    let got = facts(GENERIC, &bytes, limits).unwrap();
    assert_eq!((got.prompts, got.other_lines), (2, 3));
}

// REQ-NFR-008
#[test]
fn past_their_limits_edits_calls_and_directories_are_counted() {
    assert_eq!((LIMITS.edits, LIMITS.calls), (100_000, 100_000));
    let bytes = transcript(&[
        r#"{"kind":"tool","files":["/a","/b","/c"],"shell":true,"cwd":"/w2"}"#,
        r#"{"kind":"tool","files":["/d"],"shell":true,"cwd":"/w1"}"#,
        r#"{"kind":"tool","shell":true,"cwd":"/w3"}"#,
        r#"{"kind":"prompt","cwd":"/w1"}"#,
    ]);
    let whole = facts_of(&bytes);
    assert!(!whole.is_partial());
    assert_eq!(whole.edits.left_out, 0);
    let sizes = |facts: &Facts| {
        [
            (facts.edits.items.len(), facts.edits.left_out),
            (facts.calls.items.len(), facts.calls.left_out),
            (facts.directories.items.len(), facts.directories.left_out),
        ]
    };
    assert_eq!(sizes(&whole), [(4, 0), (3, 0), (3, 0)]);

    let exact = Limits {
        edits: 4,
        calls: 3,
        directories: 3,
        ..LIMITS
    };
    assert!(facts(GENERIC, &bytes, exact).unwrap() == whole);
    let fewer = |edits, calls, directories| {
        let limits = Limits {
            edits,
            calls,
            directories,
            ..LIMITS
        };
        facts(GENERIC, &bytes, limits).unwrap()
    };
    let got = fewer(2, 3, 3);
    assert!(got.is_partial());
    assert_eq!(sizes(&got), [(2, 2), (3, 0), (3, 0)]);
    assert!(got.edits.items[..] == whole.edits.items[..2]);
    let got = fewer(4, 1, 3);
    assert!(got.is_partial());
    assert_eq!(sizes(&got), [(4, 0), (1, 2), (3, 0)]);
    assert!(got.calls.items[..] == whole.calls.items[..1]);
    let got = fewer(4, 3, 2);
    assert!(got.is_partial());
    assert_eq!(sizes(&got), [(4, 0), (3, 0), (2, 1)]);
    // The first two, in order of their names.
    assert!(*got.directories.items[0] == *"/w1" && *got.directories.items[1] == *"/w2");
    assert_eq!(sizes(&fewer(0, 0, 0)), [(0, 4), (0, 3), (0, 4)]);
}

// REQ-NFR-008: a header may be megabytes long, and a transcript has a million lines.
#[test]
fn the_directory_of_the_header_is_kept_once() {
    let bytes = [
        r#"{"gitregister":"transcript","v":1,"provider":"a","session":"s","cwd":"/w"}"#,
        r#"{"kind":"tool","shell":true}"#,
        r#"{"kind":"tool","shell":true,"cwd":"/w"}"#,
    ]
    .join("\n");
    let facts = facts_of(bytes.as_bytes());
    let header = facts.cwd.as_ref().unwrap();
    assert!(Arc::ptr_eq(
        header,
        facts.calls.items[0].cwd.as_ref().unwrap()
    ));
    assert!(Arc::ptr_eq(header, &facts.directories.items[0]));
    assert_eq!(facts.directories.items.len(), 1);
}

// REQ-NFR-008 (ARCHITECTURE section 5.2, "Output"): of an output the facts have the words that can be a commit ID.
#[test]
fn an_output_with_too_many_words_makes_the_facts_partial() {
    let facts_with = |words: usize| {
        let output: String = (0..words).map(|word| format!("{word:06}AB ")).collect();
        let output = output.repeat(2) + "other text";
        let tool = format!(r#""tool":{{"result":"{output}"}}"#);
        facts_of(&transcript(&[&format!(
            r#"{{"kind":"tool","shell":true,{tool}}}"#
        )]))
    };
    for (words, kept) in [(0, 0), (2, 2), (4096, 4096), (4097, 4096)] {
        let facts = facts_with(words);
        let output = facts.calls.items[0].output.as_ref().unwrap();
        assert_eq!(output.iter().count(), kept);
        assert!(
            output
                .iter()
                .all(|word| word.len() == 8 && word.ends_with("ab"))
        );
        assert_eq!(facts.is_partial(), words > kept);
    }
}

// REQ-NFR-008: a sum that a record cannot hold is the largest number that it can.
#[test]
fn the_sum_of_tokens_stops_at_the_largest_integer_of_a_record() {
    let tokens = |lines: &[&str]| facts_of(&transcript(lines)).tokens;
    let largest = 9_007_199_254_740_991;
    let line = |tokens: u64| format!(r#"{{"kind":"response","tokens":{tokens}}}"#);
    assert_eq!(tokens(&[&line(largest - 1), &line(1)]), Some(largest));
    assert_eq!(tokens(&[&line(largest), &line(1)]), Some(largest));
    assert_eq!(tokens(&[&line(u64::MAX), &line(u64::MAX)]), Some(largest));
    assert_eq!(tokens(&[&line(0)]), Some(0));
    assert_eq!(
        tokens(&[r#"{"kind":"response","tokens":18446744073709551616}"#]),
        None
    );
}

#[test]
fn the_title_comes_from_the_first_prompt_only() {
    let first = |lines: &[&str]| facts_of(&transcript(lines)).title;
    let (a, b, none) = (
        r#"{"kind":"prompt","text":"a"}"#,
        r#"{"kind":"prompt","text":"b"}"#,
        r#"{"kind":"prompt"}"#,
    );
    let response = r#"{"kind":"response","text":"r"}"#;
    assert!(first(&[response, a, b]).as_deref() == Some("a"));
    assert!(first(&[none, b]).is_none());
    assert!(first(&[response]).is_none());
}

// REQ-QUERY-001: how the session began: the first prompt that has any text, with its lines.
#[test]
fn the_first_prompt_with_a_text_is_kept() {
    let first = |lines: &[&str]| {
        let prompt = facts_of(&transcript(lines)).prompt;
        prompt.map(|prompt| (prompt.start().to_string(), prompt.bytes()))
    };
    let (a, b, none, blank) = (
        r#"{"kind":"prompt","text":" a\n  b\n"}"#,
        r#"{"kind":"prompt","text":"b"}"#,
        r#"{"kind":"prompt"}"#,
        r#"{"kind":"prompt","text":" \n"}"#,
    );
    let response = r#"{"kind":"response","text":"r"}"#;
    let expected = Some(("a\n  b".to_string(), 5));
    assert!(first(&[response, a, b]) == expected);
    assert!(first(&[none, blank, a, b]) == expected);
    assert!(first(&[none, blank, response]).is_none());
    let long = format!(r#"{{"kind":"prompt","text":"{}"}}"#, "x".repeat(5_000));
    assert!(first(&[&long]) == Some(("x".repeat(1_024), 5_000)));
}

// REQ-QUERY-001, FORMATS section 5.1: the title is that of the first `prompt` entry alone, the first prompt is that of the
// first `prompt` entry that gives one.
#[test]
fn after_a_blank_first_prompt_the_second_is_the_prompt_and_not_the_title() {
    let facts = facts_of(&transcript(&[
        r#"{"kind":"prompt","text":" \t\r\n "}"#,
        r#"{"kind":"prompt","text":"Fix it"}"#,
    ]));
    assert!(facts.prompt == derive_prompt("Fix it") && facts.prompt.is_some());
    assert!(facts.title.as_deref().and_then(derive_title).is_none());
}

#[test]
fn an_entry_has_what_its_line_says() {
    let bytes = transcript(&[
        r#"{"kind":"tool","at":5,"end":"1970-01-01T00:00:06.25Z","text":"t","tool":{"name":"n","args":[1],"summary":"s","result":"r","status":"success"},"files":["f"],"shell":true,"cwd":"c","tokens":3}"#,
        r#"{"kind":"response","at":7,"end":8,"tool":{"name":"n"},"files":["f"],"shell":true}"#,
    ]);
    let entries = entries_of(&bytes);
    let tool = &entries[0];
    assert_eq!((tool.line, &tool.id, tool.kind), (2, &None, Kind::Tool));
    assert_eq!(
        tool.at.map(|at| (at.seconds(), at.millis())),
        Some((5, None))
    );
    assert_eq!(
        tool.end.map(|at| (at.seconds(), at.millis())),
        Some((6, Some(250)))
    );
    assert!(tool.text.as_deref() == Some("t") && tool.cwd.as_deref() == Some("c"));
    assert!(tool.files == ["f"] && tool.shell);
    assert_eq!(tool.tokens, Some(3));
    // What says something about a tool call says nothing on another kind of line.
    let response = &entries[1];
    assert_eq!((response.line, response.kind), (3, Kind::Response));
    assert!(response.end.is_none() && response.tool.is_none());
    assert!(response.files.is_empty() && !response.shell);
}

#[test]
fn an_edit_has_the_time_its_call_started_or_else_finished() {
    let bytes = transcript(&[
        r#"{"kind":"tool","at":5,"end":9,"files":["a"]}"#,
        r#"{"kind":"tool","end":7,"files":["b"]}"#,
        r#"{"kind":"tool","files":["c"]}"#,
        // Past the last time of a record.
        r#"{"kind":"tool","at":100000000000,"files":["d"]}"#,
    ]);
    let facts = facts_of(&bytes);
    let times = facts.edits.items.iter().map(|edit| edit.at);
    let seconds: Vec<_> = times.map(|at| at.map(|at| at.seconds())).collect();
    assert_eq!(seconds, [Some(5), Some(7), None, None]);
    let times = facts.times.unwrap();
    assert_eq!((times.started.seconds(), times.ended.seconds()), (5, 9));
}

// REQ-LINK-008 (ARCHITECTURE section 5.2): a prompt means that every call before it is over.
#[test]
fn a_shell_call_without_a_result_ends_with_the_next_prompt() {
    let ends = |lines: &[&str]| -> Vec<Option<u64>> {
        let facts = facts_of(&transcript(lines));
        let calls = facts.calls.items.iter();
        calls
            .map(|call| call.end.map(|end| end.seconds()))
            .collect()
    };
    let call = |tool: &str| format!(r#"{{"kind":"tool","at":5,"shell":true{tool}}}"#);
    let open = call("");
    let response = r#"{"kind":"response","at":20}"#;
    let (prompt, later) = (
        r#"{"kind":"prompt","at":30}"#,
        r#"{"kind":"prompt","at":40}"#,
    );
    let timeless = r#"{"kind":"prompt"}"#;
    let ended = r#"{"kind":"tool","at":6,"end":7,"shell":true}"#;
    assert_eq!(ends(&[&open, prompt, later]), [Some(30)]);
    assert_eq!(ends(&[prompt, &open, ended, response]), [None, Some(7)]);
    assert_eq!(
        ends(&[&open, response, &open, ended, prompt]),
        [Some(30), Some(30), Some(7)]
    );
    assert_eq!(ends(&[&open, prompt, &open, later]), [Some(30), Some(40)]);
    // The next prompt does not say when, so nobody knows.
    assert_eq!(ends(&[&open, timeless, prompt]), [None]);
    for (tool, end) in [
        (r#","tool":{}"#, Some(30)),
        (r#","tool":{"status":"pending"}"#, Some(30)),
        (r#","tool":{"status":"odd"}"#, Some(30)),
        // The result is there, and only its time is not.
        (r#","tool":{"result":"r"}"#, None),
        (r#","tool":{"status":"success"}"#, None),
        (r#","tool":{"status":"failure"}"#, None),
        (r#","tool":{"status":"cancelled"}"#, None),
    ] {
        assert_eq!(ends(&[&call(tool), prompt]), [end], "{tool}");
    }
    // Only the list of calls has it: the entry stays as the transcript has it.
    assert!(entries_of(&transcript(&[&open, prompt]))[0].end.is_none());
}

#[test]
fn of_two_members_with_one_key_the_first_counts() {
    let bytes = [
        r#"{"gitregister":"transcript","v":1,"provider":"a","provider":"b","session":"s"}"#,
        r#"{"kind":"prompt","kind":"tool","at":true,"at":5,"text":"a","text":"b"}"#,
    ]
    .join("\n");
    assert_eq!(facts_of(bytes.as_bytes()).session.as_str(), "a:s");
    let entry = &entries_of(bytes.as_bytes())[0];
    assert_eq!((entry.kind, entry.at), (Kind::Prompt, None));
    assert!(entry.text.as_deref() == Some("a"));
}

// REQ-NFR-006: what is private does not get into a log or a failed assertion.
#[test]
fn debug_output_shows_sizes_and_not_what_is_private() {
    let bytes = [
        r#"{"gitregister":"transcript","v":1,"provider":"a","session":"s","cwd":"/SENTINEL"}"#,
        r#"{"kind":"prompt","text":"SENTINEL"}"#,
        r#"{"kind":"tool","text":"SENTINEL","tool":{"name":"SENTINEL","args":{"command":"SENTINEL"},"summary":"SENTINEL","result":"SENTINEL"},"files":["/SENTINEL"],"shell":true,"cwd":"/SENTINEL/2"}"#,
    ]
    .join("\n");
    let bytes = bytes.as_bytes();
    let facts = facts_of(bytes);
    let read = entries(GENERIC, bytes, LIMITS).unwrap();
    let shown = format!(
        "{facts:?} {:?} {read:?} {:?}",
        entries_of(bytes),
        read.header()
    );
    assert!(!shown.contains("SENTINEL"));
    assert!(shown.contains("line: 3") && shown.contains("kind: Tool"));
    // The parts of an entry and of a reader say their sizes too.
    assert!(shown.contains("Tool { name: Some(8), args: true, summary: Some(8), result: Some(8)"));
    let header = r#"Header { session: SessionKey { text: "a:s""#;
    assert!(shown.contains(&format!("Entries {{ header: {header}")));
    assert!(shown.contains("cwd: Some(9) }, other_lines: 0, .. }"));
    let header = format!("{:?}", read.header());
    assert!(header.starts_with("Header {") && header.ends_with("cwd: Some(9) }"));
    assert!(shown.contains("title: Some(8), prompt: Some(Prompt { start: 8, bytes: 8 })"));
    let edit = format!("{:?}", facts.edits.items[0]);
    let call = format!("{:?}", facts.calls.items[0]);
    assert!(!edit.contains("SENTINEL") && edit.contains("path: 9"));
    assert!(!call.contains("SENTINEL") && call.contains("output: Some(HexWords(0))"));
}
