//! Where a session file of Claude Code lies, by the ID of the session and the directory it worked in.

use register_adapters::{Candidate, Name, claude_transcripts};

const ID: &str = "5b1e6f0a-1c2d-4e3f-8a9b-0c1d2e3f4a5b";

fn exact(name: &str) -> Name {
    Name::Exact(name.to_string())
}

fn pattern(prefix: &str, suffix: &str) -> Name {
    Name::Pattern {
        prefix: prefix.to_string(),
        suffix: suffix.to_string(),
    }
}

// REQ-CAPTURE-001: the program names the directory of a project after its path.
#[test]
fn a_main_session_lies_in_the_directory_of_its_project() {
    let of_length = |length: usize| "/".to_string() + &"a".repeat(length - 1);
    let mangled = |length: usize| "-".to_string() + &"a".repeat(length - 1);
    let accents = "/é".repeat(150);
    for (worktree, project) in [
        ("/work/garden", exact("-work-garden")),
        ("/work/My Garden", exact("-work-My-Garden")),
        ("/work/.garden_2/v1.0", exact("-work--garden-2-v1-0")),
        ("/work/jardín/日本", exact("-work-jard-n---")),
        ("/", exact("-")),
        (r"C:\work", exact("C--work")),
        (&of_length(200), exact(&mangled(200))),
        // What comes after the first 200 characters is a hash that is not documented.
        (&of_length(201), pattern(&mangled(200), "")),
        (&(of_length(200) + "é"), pattern(&mangled(200), "")),
        // Characters count, not bytes.
        (&accents, pattern(&"-".repeat(200), "")),
        (&accents[..300], exact(&"-".repeat(200))),
    ] {
        let expected = Candidate {
            directory: "/home/me/.claude/projects".to_string(),
            names: vec![project, exact(&format!("{ID}.jsonl"))],
        };
        for config in ["/home/me/.claude", "/home/me/.claude/"] {
            let got = claude_transcripts(ID, worktree, config);
            assert_eq!(got, std::slice::from_ref(&expected), "{worktree}");
        }
    }
}

// REQ-CAPTURE-010: beside the session that started it, or with the others of one workflow.
#[test]
fn a_sub_agent_lies_below_the_session_that_started_it() {
    let got = claude_transcripts(&format!("{ID}.a1b2"), "/w", "/c");
    let below = |names: &[Name]| Candidate {
        directory: "/c/projects".to_string(),
        names: [&[exact("-w"), exact(ID), exact("subagents")], names].concat(),
    };
    let file = exact("agent-a1b2.jsonl");
    let expected = [
        below(std::slice::from_ref(&file)),
        below(&[exact("workflows"), pattern("wf_", ""), file]),
    ];
    assert_eq!(got, expected);
}

// REQ-CAPTURE-001: an ID comes from the environment of a process, so it may be anything.
#[test]
fn an_id_that_is_none_gives_nothing() {
    let long = "x".repeat(129);
    for id in [
        "",
        "a/b",
        "../../etc/passwd",
        "a b",
        "é",
        ".",
        "..",
        ".a",
        "a.",
        &long,
    ] {
        assert_eq!(claude_transcripts(id, "/w", "/c"), [], "{id}");
    }
    assert_eq!(claude_transcripts(&long[1..], "/w", "/c").len(), 1);
}

#[test]
fn a_name_is_matched_whole() {
    for (name, text, expected) in [
        (exact("a"), "a", true),
        (exact("a"), "ab", false),
        (
            pattern("rollout-", "-7.jsonl"),
            "rollout-2026-7.jsonl",
            true,
        ),
        (
            pattern("rollout-", "-7.jsonl"),
            "rollout-2026-17.jsonl",
            false,
        ),
        (
            pattern("rollout-", "-7.jsonl"),
            "x-rollout-2026-7.jsonl",
            false,
        ),
        // The two ends do not share a character.
        (pattern("rollout-", "-7.jsonl"), "rollout-7.jsonl", false),
        (pattern("ab", ""), "ab", true),
        (pattern("", ""), "", true),
    ] {
        assert_eq!(name.matches(text), expected, "{text}");
    }
}

// REQ-CAPTURE-007: the names of years, months and days, which have ASCII digits alone.
#[test]
fn a_name_of_digits_has_as_many_as_it_should() {
    for (count, text, expected) in [
        (2, "07", true),
        (4, "2026", true),
        (2, "7", false),
        (2, "007", false),
        (2, "0a", false),
        (2, "+7", false),
        (2, " 7", false),
        // Two bytes that are one digit elsewhere.
        (2, "\u{667}", false),
        (0, "", true),
    ] {
        assert_eq!(Name::Digits(count).matches(text), expected, "{text}");
    }
}
