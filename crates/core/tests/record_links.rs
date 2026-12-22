//! The rules of FORMATS section 3.1 for links, and the evidence tags.

use register_core::ids::{CommitId, RecordId, SessionKey, Time};
use register_core::record::{Body, Evidence, Forge, Link, LinkKind, Record, RecordError, Rewrite};
use register_kernel::sha256;

const KINDS: [LinkKind; 5] = [
    LinkKind::Agent,
    LinkKind::Assisted,
    LinkKind::Rewritten,
    LinkKind::Derived,
    LinkKind::Manual,
];

fn commit(digit: &str, len: usize) -> CommitId {
    CommitId::new(&digit.repeat(len)).unwrap()
}

fn session() -> SessionKey {
    SessionKey::new("claude-code:5f0c2a9e").unwrap()
}

fn record_id(n: usize) -> RecordId {
    RecordId::new(&sha256::hex_digest(&n.to_be_bytes())).unwrap()
}

fn tags(text: &str) -> Vec<Evidence> {
    text.split_whitespace()
        .map(|tag| Evidence::parse(tag).unwrap_or_else(|| panic!("{tag}")))
        .collect()
}

fn link(
    kind: LinkKind,
    evidence: Vec<Evidence>,
    origin: Option<CommitId>,
    after: Vec<RecordId>,
) -> Result<Link, RecordError> {
    let at = Time::new(1_766_430_000).unwrap();
    Link::new(
        commit("a", 40),
        session(),
        kind,
        evidence,
        origin,
        after,
        at,
    )
}

// REQ-LINK-004, REQ-LINK-006
#[test]
fn each_kind_takes_the_evidence_and_origin_of_its_row() {
    use LinkKind::*;
    let env = "env:claude-code";
    let cases = [
        // (kind, evidence, accepted without an origin, accepted with one)
        (Agent, env, true, false),
        (Agent, "tool-commit", true, false),
        (Agent, "env:claude-code tool-commit", true, false),
        (Agent, "env:claude-code files:3", true, false),
        (
            Agent,
            "env:claude-code tool-commit files:99999",
            true,
            false,
        ),
        (Agent, "scan tool-commit", true, false),
        (Agent, "scan tool-commit files:3", true, false),
        (Agent, "", false, false),
        (Agent, "files:3", false, false),
        (Agent, "scan", false, false),
        (Agent, "scan files:3", false, false),
        (Agent, "scan env:claude-code", false, false),
        (Agent, "scan env:claude-code tool-commit", false, false),
        (Agent, "tool-commit files:3 files:4", false, false),
        (Agent, "tool-commit trailer", false, false),
        (Assisted, "files:1", true, false),
        (Assisted, "files:1 scan", true, false),
        (Assisted, "", false, false),
        (Assisted, "scan", false, false),
        (Assisted, "files:1 files:2", false, false),
        (Assisted, "files:1 tool-commit", false, false),
        (Rewritten, "rewrite:amend", false, true),
        (Rewritten, "rewrite:rebase", false, true),
        (Rewritten, "", false, false),
        (Rewritten, "rewrite:amend rewrite:rebase", false, false),
        (Rewritten, "rewrite:amend files:1", false, false),
        (Derived, "trailer", true, false),
        (Derived, "forge:github:1", false, true),
        (Derived, "forge:gitlab:9007199254740991", false, true),
        (Derived, "patch-id", false, true),
        (Derived, "range", false, true),
        (Derived, "", false, false),
        (Derived, "trailer range", false, false),
        (Derived, "forge:github:1 forge:github:2", false, false),
        (Manual, "", true, false),
        (Manual, "trailer", false, false),
    ];
    for (kind, evidence, without, with) in cases {
        let origin = Some(commit("b", 40));
        let result = link(kind, tags(evidence), None, vec![]);
        assert_eq!(result.is_ok(), without, "{kind:?} [{evidence}]: {result:?}");
        let result = link(kind, tags(evidence), origin, vec![]);
        assert_eq!(result.is_ok(), with, "{kind:?} [{evidence}] with an origin");
    }
}

/// The table "Rules per kind", written out as the list of all sets it allows.
fn table_allows(kind: LinkKind, evidence: &[&str], has_origin: bool) -> bool {
    let is = |text: &str| {
        let mut expected: Vec<&str> = text.split_whitespace().collect();
        let mut given = evidence.to_vec();
        expected.sort_unstable();
        given.sort_unstable();
        expected == given
    };
    let any = |sets: &[&str]| sets.iter().any(|set| is(set));
    match (kind, has_origin) {
        (LinkKind::Agent, false) => ["", "files:1", "files:2"].iter().any(|files| {
            is(&format!("env:claude-code {files}"))
                || is(&format!("tool-commit {files}"))
                || is(&format!("env:claude-code tool-commit {files}"))
                || is(&format!("scan tool-commit {files}"))
        }),
        (LinkKind::Assisted, false) => any(&["files:1", "files:2", "files:1 scan", "files:2 scan"]),
        (LinkKind::Rewritten, true) => any(&["rewrite:amend", "rewrite:rebase"]),
        (LinkKind::Derived, false) => is("trailer"),
        (LinkKind::Derived, true) => any(&["forge:github:1", "patch-id", "range"]),
        (LinkKind::Manual, false) => evidence.is_empty(),
        _ => false,
    }
}

// REQ-LINK-006
#[test]
fn every_set_of_tags_is_judged_as_the_table_says() {
    let all = [
        "env:claude-code",
        "tool-commit",
        "files:1",
        "scan",
        "trailer",
        "rewrite:amend",
        "forge:github:1",
        "patch-id",
        "range",
        "files:2",
        "rewrite:rebase",
    ];
    let mut accepted = 0;
    for kind in KINDS {
        for subset in 0..1_usize << all.len() {
            let chosen: Vec<&str> = (0..all.len())
                .filter(|bit| subset >> bit & 1 == 1)
                .map(|bit| all[bit])
                .collect();
            for origin in [None, Some(commit("b", 40))] {
                let expected = table_allows(kind, &chosen, origin.is_some());
                let result = link(kind, tags(&chosen.join(" ")), origin.clone(), vec![]);
                assert_eq!(result.is_ok(), expected, "{kind:?} {chosen:?} {origin:?}");
                accepted += usize::from(expected);
            }
        }
    }
    // 12 agent, 4 assisted, 2 rewritten, 4 derived, 1 manual.
    assert_eq!(accepted, 23);
}

// REQ-LINK-001, REQ-LINK-006
#[test]
fn an_origin_is_another_commit_of_the_same_repository_format() {
    let evidence = || tags("range");
    let with = |origin| link(LinkKind::Derived, evidence(), Some(origin), vec![]);
    assert!(with(commit("b", 40)).is_ok());
    assert_eq!(
        with(commit("a", 40)),
        Err(RecordError::Rule("the origin must differ from the commit"))
    );
    assert_eq!(
        with(commit("b", 64)),
        Err(RecordError::Rule(
            "the origin must be as long as the commit ID"
        ))
    );
}

// REQ-LINK-009
#[test]
fn only_a_manual_link_names_voids_and_at_most_16() {
    let ids = |range: std::ops::Range<usize>| range.map(record_id).collect::<Vec<_>>();
    // No ledger is asked whether these IDs are voids.
    for count in [1, 16] {
        let answered = link(LinkKind::Manual, vec![], None, ids(0..count)).unwrap();
        let mut sorted = ids(0..count);
        sorted.sort();
        assert_eq!(answered.after(), sorted);
    }
    assert_eq!(
        link(LinkKind::Manual, vec![], None, ids(0..17)),
        Err(RecordError::Rule("after holds at most 16 IDs"))
    );
    // Repeats do not count.
    let repeated = [ids(0..16), ids(0..16)].concat();
    assert!(link(LinkKind::Manual, vec![], None, repeated).is_ok());

    for (kind, evidence) in [
        (LinkKind::Agent, "tool-commit"),
        (LinkKind::Assisted, "files:1"),
        (LinkKind::Derived, "trailer"),
    ] {
        assert!(link(kind, tags(evidence), None, vec![]).is_ok());
        assert_eq!(
            link(kind, tags(evidence), None, ids(0..1)),
            Err(RecordError::Rule("only a manual link can have after"))
        );
    }
    let origin = Some(commit("b", 40));
    assert!(
        link(
            LinkKind::Rewritten,
            tags("rewrite:amend"),
            origin,
            ids(0..1)
        )
        .is_err()
    );
}

// REQ-LINK-004, REQ-STORE-006
#[test]
fn the_order_and_repeats_of_evidence_do_not_change_the_record() {
    let id = |evidence: &str| {
        let link = link(LinkKind::Agent, tags(evidence), None, vec![]).unwrap();
        assert_eq!(link.evidence(), tags("env:claude-code files:3 tool-commit"));
        Record::new(Body::Link(link)).unwrap().id().clone()
    };
    let sorted = id("env:claude-code files:3 tool-commit");
    for other in [
        "tool-commit files:3 env:claude-code",
        "files:3 env:claude-code tool-commit",
        "tool-commit env:claude-code tool-commit files:3 files:3 env:claude-code",
    ] {
        assert_eq!(id(other), sorted, "{other}");
    }

    let after = |ids: &[usize]| {
        let ids = ids.iter().copied().map(record_id).collect();
        let link = link(LinkKind::Manual, vec![], None, ids).unwrap();
        Record::new(Body::Link(link)).unwrap().id().clone()
    };
    assert_eq!(after(&[3, 1, 2, 1, 3]), after(&[1, 2, 3]));
}

// REQ-LINK-006
#[test]
fn a_tag_and_its_evidence_are_the_same_in_both_directions() {
    let pairs = [
        ("env:codex", Evidence::Env("codex".to_string())),
        ("tool-commit", Evidence::ToolCommit),
        ("files:1", Evidence::Files(1)),
        ("files:99999", Evidence::Files(99_999)),
        ("scan", Evidence::Scan),
        ("trailer", Evidence::Trailer),
        ("rewrite:amend", Evidence::Rewrite(Rewrite::Amend)),
        ("rewrite:rebase", Evidence::Rewrite(Rewrite::Rebase)),
        ("forge:github:128", Evidence::Forge(Forge::GitHub, 128)),
        (
            "forge:gitlab:9007199254740991",
            Evidence::Forge(Forge::GitLab, 9_007_199_254_740_991),
        ),
        ("patch-id", Evidence::PatchId),
        ("range", Evidence::Range),
    ];
    for (tag, evidence) in pairs {
        assert_eq!(evidence.tag(), tag);
        assert_eq!(Evidence::parse(tag), Some(evidence));
    }
}

// REQ-LINK-006, REQ-NFR-008
#[test]
fn a_tag_of_any_other_form_is_no_evidence() {
    let bad = [
        "",
        "env",
        "env:",
        "env:Codex",
        "env:codex:1",
        "tool-commit:1",
        "Scan",
        "scan ",
        "trailer:",
        "files",
        "files:",
        "files:0",
        "files:01",
        "files:+1",
        "files:-1",
        "files: 1",
        "files:1 ",
        "files:1.0",
        "files:1a",
        "files:\u{0661}",
        "files:100000",
        "files:4294967297",
        "files:18446744073709551617",
        "forge:github",
        "forge:github:",
        "forge:github:0",
        "forge:github:+1",
        "forge:github:01",
        "forge:github:9007199254740992",
        "forge:github:18446744073709551617",
        "forge:github:1:2",
        "forge:gitea:1",
        "forge:1",
        "rewrite",
        "rewrite:",
        "rewrite:squash",
        "patch-id:1",
        "range:1",
    ];
    for tag in bad {
        assert_eq!(Evidence::parse(tag), None, "{tag:?}");
    }
}

// REQ-LINK-006
#[test]
fn a_link_refuses_evidence_that_has_no_valid_tag() {
    let cases = [
        (LinkKind::Assisted, Evidence::Files(0), None),
        (LinkKind::Assisted, Evidence::Files(100_000), None),
        (LinkKind::Agent, Evidence::Env("a b".to_string()), None),
        (
            LinkKind::Derived,
            Evidence::Forge(Forge::GitHub, 0),
            Some(commit("b", 40)),
        ),
        (
            LinkKind::Derived,
            Evidence::Forge(Forge::GitLab, 9_007_199_254_740_992),
            Some(commit("b", 40)),
        ),
    ];
    for (kind, evidence, origin) in cases {
        assert_eq!(
            link(kind, vec![evidence], origin, vec![]),
            Err(RecordError::BadValue("evidence"))
        );
    }
    assert_eq!(
        link(LinkKind::Agent, tags("env:codex"), None, vec![]),
        Err(RecordError::Rule(
            "the env evidence must name the provider of the session"
        ))
    );
}

// REQ-LINK-001, REQ-LINK-002, REQ-LINK-006
#[test]
fn a_link_gives_back_what_it_was_made_of() {
    let origin = commit("b", 40);
    let link = link(
        LinkKind::Rewritten,
        tags("rewrite:rebase"),
        Some(origin.clone()),
        vec![],
    )
    .unwrap();
    assert_eq!(link.commit(), &commit("a", 40));
    assert_eq!(link.session(), &session());
    assert_eq!(link.kind(), LinkKind::Rewritten);
    assert_eq!(link.kind().as_str(), "rewritten");
    assert_eq!(link.evidence(), [Evidence::Rewrite(Rewrite::Rebase)]);
    assert_eq!(link.origin(), Some(&origin));
    assert_eq!(link.after(), []);
    assert_eq!(link.at().seconds(), 1_766_430_000);
}
