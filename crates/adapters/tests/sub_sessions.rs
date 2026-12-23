//! Where the sessions lie that a session started.

use register_adapters::{Candidate, Format, Moment, Name, sub_session, sub_sessions};
use register_core::ids::SessionKey;

const FORMATS: [Format; 3] = [
    Format::ClaudeCodeJsonl,
    Format::CodexJsonl,
    Format::GenericJsonl,
];

fn exact(name: &str) -> Name {
    Name::Exact(name.to_string())
}

fn pattern(prefix: &str, suffix: &str) -> Name {
    Name::Pattern {
        prefix: prefix.to_string(),
        suffix: suffix.to_string(),
    }
}

fn below(directory: &str, names: &[Name]) -> Candidate {
    Candidate {
        directory: directory.to_string(),
        names: names.to_vec(),
    }
}

fn time(text: &str) -> Moment {
    Moment::parse(text).unwrap()
}

// REQ-CAPTURE-010: in the directory named after the session, and there in one for each run of a workflow.
#[test]
fn sub_agents_of_claude_code_lie_beside_the_session() {
    let format = Format::ClaudeCodeJsonl;
    let now = time("2026-11-03T10:00:00Z");
    let file = pattern("agent-", ".jsonl");
    let places = |directory: &str| {
        let workflows = [
            exact("subagents"),
            exact("workflows"),
            pattern("", ""),
            file.clone(),
        ];
        [
            below(directory, &[exact("subagents"), file.clone()]),
            below(directory, &workflows),
        ]
    };
    for (path, directory) in [
        ("/p/one.jsonl", "/p/one"),
        ("/p/one/subagents/agent-a.jsonl", "/p/one/subagents/agent-a"),
        ("one.jsonl", "one"),
    ] {
        assert_eq!(sub_sessions(format, path, now), places(directory));
    }
    for path in ["/p/one.json", "/p/one", ""] {
        assert_eq!(sub_sessions(format, path, now), []);
    }
    let session = SessionKey::new("claude-code:one").unwrap();
    let of = |name| sub_session(format, &session, name).map(|key| key.as_str().to_string());
    assert_eq!(of("agent-a1.jsonl").unwrap(), "claude-code:one.a1");
    for name in [
        "agent-a1.meta.json",
        "a1.jsonl",
        "agent-.jsonl/x",
        "agent-a b.jsonl",
        "",
    ] {
        assert_eq!(of(name), None, "{name}");
    }
}

// REQ-CAPTURE-010: in the directory of any day from that of the session to the one that is tomorrow in UTC.
#[test]
fn threads_that_codex_started_lie_in_the_days_since() {
    let format = Format::CodexJsonl;
    let file = pattern("rollout-", ".jsonl");
    let day = |year: &str, month: &str, day: &str| {
        below(
            "/c/sessions",
            &[exact(year), exact(month), exact(day), file.clone()],
        )
    };
    let now = time("2027-01-01T23:59:59Z");
    let found = sub_sessions(format, "/c/sessions/2026/12/31/rollout-x.jsonl", now);
    let expected = [
        day("2026", "12", "31"),
        day("2027", "01", "01"),
        day("2027", "01", "02"),
    ];
    assert_eq!(found, expected);
    // The clock of the machine was set back.
    let found = sub_sessions(format, "/c/sessions/2027/02/01/rollout-x.jsonl", now);
    assert_eq!(found, [day("2027", "02", "01")]);
    // Of many days the first ones, because a thread starts others while it runs.
    let found = sub_sessions(format, "/c/sessions/2020/02/28/rollout-x.jsonl", now);
    assert_eq!(found.len(), 1000);
    assert_eq!(found[1], day("2020", "02", "29"));
    // No day.
    for directory in [
        "/c",
        "/c/2026/13/01",
        "/c/2026/02/30",
        "/c/26/12/31",
        "/2026/12",
        "",
    ] {
        let found = sub_sessions(format, &format!("{directory}/rollout-x.jsonl"), now);
        assert_eq!(
            found,
            [below(directory, std::slice::from_ref(&file))],
            "{directory}"
        );
    }
    let session = SessionKey::new("codex:one").unwrap();
    assert_eq!(sub_session(format, &session, "rollout-x.jsonl"), None);
}

// REQ-CAPTURE-010, REQ-VER-002: any path has an answer, and the open format says nothing about other files.
#[test]
fn every_path_has_an_answer() {
    let now = time("9999-12-31T23:59:59Z");
    for path in [
        "",
        "/",
        "//",
        ".jsonl",
        "/.jsonl",
        "é/é.jsonl",
        "/9999/12/31/x",
        "1/1/1/1",
    ] {
        for format in FORMATS {
            let found = sub_sessions(format, path, now);
            assert!(found.len() <= 2, "{path}");
            assert!(format != Format::GenericJsonl || found.is_empty());
        }
    }
}
