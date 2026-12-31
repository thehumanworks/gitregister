//! Which agent marks a process, and which session it names (ARCHITECTURE section 5.2).

mod support;

use std::collections::BTreeMap;

use register_core::marker::{Markers, read};
use support::{Rng, check};

const CLAUDE: &str = "CLAUDECODE";
const CLAUDE_ID: &str = "CLAUDE_CODE_SESSION_ID";
const CODEX: &str = "CODEX_THREAD_ID";
const PI_FILE: &str = "PI_SESSION_FILE";
const PI_ID: &str = "PI_SESSION_ID";

/// The variables that are set, and the expected markers.
type Case<'a> = (Vec<(&'a str, &'a str)>, Vec<(&'a str, Option<&'a str>)>);

/// The markers in an environment of these variables, as providers and session IDs.
fn found(variables: &[(&str, &str)]) -> Vec<(String, Option<String>)> {
    let markers = read(|name| {
        let mut all = variables.iter();
        let (_, value) = all.find(|(given, _)| *given == name)?;
        Some(value.to_string())
    });
    markers.as_map().clone().into_iter().collect()
}

// REQ-LINK-005, REQ-CAPTURE-001, REQ-CAPTURE-002
#[test]
fn each_variable_marks_or_names_as_the_table_says() {
    let longest = "a".repeat(128);
    let too_long = "a".repeat(129);
    let id = "5f0c2a9e-7b1d-4c3a-9e2f-0a1b2c3d4e5f";
    let (claude, codex) = ("claude-code", "codex");
    let pi_file = (PI_FILE, "/home/user/sessions/renamed.jsonl");
    #[rustfmt::skip]
    let cases: Vec<Case> = vec![
        (vec![], vec![]),
        // Without the marker the name says nothing.
        (vec![(CLAUDE_ID, id)], vec![]),
        (vec![(CLAUDE, ""), (CLAUDE_ID, id)], vec![]),
        (vec![(CLAUDE, "1")], vec![(claude, None)]),
        // Any value marks.
        (vec![(CLAUDE, "0")], vec![(claude, None)]),
        (vec![(CLAUDE, " ")], vec![(claude, None)]),
        (vec![(CLAUDE, "1"), (CLAUDE_ID, id)], vec![(claude, Some(id))]),
        (vec![(CLAUDE, "1"), (CLAUDE_ID, &longest)], vec![(claude, Some(&longest))]),
        (vec![(CLAUDE, "1"), (CLAUDE_ID, &too_long)], vec![(claude, None)]),
        (vec![(CLAUDE, "1"), (CLAUDE_ID, "")], vec![(claude, None)]),
        (vec![(CLAUDE, "1"), (CLAUDE_ID, "a b")], vec![(claude, None)]),
        (vec![(CLAUDE, "1"), (CLAUDE_ID, "a\nb")], vec![(claude, None)]),
        (vec![(CODEX, id)], vec![(codex, Some(id))]),
        (vec![(CODEX, "")], vec![]),
        (vec![(CODEX, "a/b")], vec![(codex, None)]),
        (vec![(CODEX, "t1"), (CLAUDE, "1"), (CLAUDE_ID, "s1")],
            vec![(claude, Some("s1")), (codex, Some("t1"))]),
        (vec![(CODEX, "t1"), (CLAUDE, "1")], vec![(claude, None), (codex, Some("t1"))]),
        // Only Pi's shell tools with a persistent session. Process markers alone also reach user commands.
        (vec![("AI_AGENT", "pi"), ("PI_CODING_AGENT", "true")], vec![]),
        (vec![(PI_ID, id)], vec![]),
        (vec![(PI_ID, id), (PI_FILE, "")], vec![]),
        (vec![(PI_ID, id), (PI_FILE, "relative.jsonl")], vec![]),
        (vec![(PI_ID, id), (PI_FILE, "/bad\0path")], vec![]),
        (vec![pi_file], vec![]),
        (vec![pi_file, (PI_ID, "")], vec![]),
        (vec![pi_file, (PI_ID, "bad/id")], vec![]),
        (vec![pi_file, (PI_ID, &too_long)], vec![]),
        (vec![pi_file, (PI_ID, id)], vec![("pi", Some(id))]),
        (vec![pi_file, (PI_ID, "custom.id_1"), (CODEX, "t1")],
            vec![(codex, Some("t1")), ("pi", Some("custom.id_1"))]),
        // The names of the variables are exact.
        (vec![("claudecode", "1"), ("CLAUDE_CODE", "1"), ("CODEX", "1")], vec![]),
    ];
    for (variables, expected) in cases {
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(provider, name)| (provider.to_string(), name.map(str::to_string)))
            .collect();
        assert_eq!(found(&variables), expected, "{variables:?}");
    }
}

// REQ-LINK-005: the sessions of the trailers, in the order of the providers.
#[test]
fn only_a_marker_with_a_name_gives_a_session() {
    let sessions = |entries: &[(&str, Option<&str>)]| {
        let entries = entries.iter();
        let map = entries.map(|(provider, name)| (provider.to_string(), name.map(str::to_string)));
        let keys = Markers::new(map.collect()).unwrap().sessions();
        keys.iter()
            .map(|key| key.as_str().to_string())
            .collect::<Vec<_>>()
    };
    assert!(sessions(&[]).is_empty());
    assert!(sessions(&[("claude-code", None)]).is_empty());
    assert_eq!(
        sessions(&[("codex", Some("t")), ("claude-code", Some("s"))]),
        ["claude-code:s", "codex:t"]
    );
    assert_eq!(
        sessions(&[("codex", Some("t")), ("claude-code", None)]),
        ["codex:t"]
    );
}

// REQ-NFR-008
#[test]
fn markers_hold_only_valid_names() {
    let new = |provider: &str, name: Option<&str>| {
        Markers::new(BTreeMap::from([(
            provider.to_string(),
            name.map(str::to_string),
        )]))
    };
    assert!(new("another-agent", None).is_some());
    assert!(new("another-agent", Some("x")).is_some());
    for (provider, name) in [
        ("", None),
        ("Codex", None),
        ("a:b", Some("x")),
        ("codex", Some("")),
        ("codex", Some("a:b")),
    ] {
        assert_eq!(new(provider, name), None, "{provider:?} {name:?}");
    }
}

// REQ-LINK-005: whatever the environment holds, the markers are sorted, one for a provider at most, and valid.
#[test]
fn markers_are_sorted_unique_and_valid_for_any_environment() {
    let generate = |rng: &mut Rng, size: usize| {
        let mut value = || {
            let len = rng.below(size + 1);
            let text = (0..len).map(|_| *rng.pick(&['a', 'Z', '9', '.', '-', ':', ' ', '\u{e9}']));
            let text: String = text.collect();
            (rng.below(4) > 0).then_some(text)
        };
        let file = value().map(|part| format!("/sessions/{part}.jsonl"));
        [
            (CLAUDE, value()),
            (CLAUDE_ID, value()),
            (CODEX, value()),
            (PI_FILE, file),
            (PI_ID, value()),
        ]
    };
    check(5000, 140, generate, |variables| {
        let set: Vec<(&str, &str)> = variables
            .iter()
            .filter_map(|(name, value)| Some((*name, value.as_deref()?)))
            .collect();
        let markers = found(&set);
        let is_set = |name: &str| {
            set.iter()
                .any(|(set, value)| *set == name && !value.is_empty())
        };
        let pi = is_set(PI_FILE)
            && set
                .iter()
                .any(|(name, value)| *name == PI_ID && register_kernel::names::is_native_id(value));
        let expected = usize::from(is_set(CLAUDE)) + usize::from(is_set(CODEX)) + usize::from(pi);
        markers.len() == expected
            && markers.windows(2).all(|pair| pair[0].0 < pair[1].0)
            && Markers::new(markers.iter().cloned().collect()).is_some()
    });
}
