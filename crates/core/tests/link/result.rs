//! Kinds, evidence and the record that a decision becomes.

use register_core::link::{Observer, decide};
use register_core::record::LinkKind;

use crate::case::{CLAUDE, Case, ID, call, edit, key, say, time};

const ONE: &str = "claude-code:one";

// REQ-LINK-006, REQ-LINK-007, REQ-LINK-008: the two tables of ARCHITECTURE section 5.2, and the sets of evidence of
// FORMATS section 3.1.
#[test]
fn the_kind_follows_from_the_evidence() {
    let edits = [edit(90, "/work/project/src/a.rs")];
    // One that names a Git command; one that only shows the session at work; none.
    let commits = &[call(90, 110, "git commit")][..];
    let works = &[call(90, 110, "make")][..];
    // The number of edits, what a hook without and with the marker says, and what a scan says.
    let cases = [
        (
            commits,
            1,
            "agent files:1 tool-commit",
            "agent env:claude-code files:1 tool-commit",
            "agent files:1 scan tool-commit",
        ),
        (
            commits,
            0,
            "agent tool-commit",
            "agent env:claude-code tool-commit",
            "agent scan tool-commit",
        ),
        (
            works,
            1,
            "assisted files:1",
            "agent env:claude-code files:1",
            "assisted files:1 scan",
        ),
        (
            works,
            0,
            "NotGit NoMarker NoEdit",
            "agent env:claude-code",
            "NotGit Scan NoEdit",
        ),
        (
            &[],
            1,
            "assisted files:1",
            "assisted files:1",
            "assisted files:1 scan",
        ),
        (
            &[],
            0,
            "NoCall NoMarker NoEdit",
            "NoCall NotWorking NoEdit",
            "NoCall Scan NoEdit",
        ),
    ];
    for (calls, edited, without, with, scan) in cases {
        let case = Case::new().session(ONE, &edits[..edited], calls);
        assert_eq!(case.of(ONE), without);
        let case = case.marker(CLAUDE);
        assert_eq!(case.of(ONE), with);
        let scanned = decide(&case.commit, &case.sessions, &Observer::Scan, time(200)).unwrap();
        assert_eq!(say(&scanned[&key(ONE)]), scan);
    }
}

// REQ-LINK-006
#[test]
fn the_link_names_the_commit_the_session_and_the_time_of_the_observation() {
    let case = Case::new().session(ONE, &[], &[call(90, 110, "git commit")]);
    let decided = case.decide();
    let link = decided[&key(ONE)].as_ref().unwrap();
    assert_eq!(link.commit().as_str(), ID);
    assert_eq!(link.session(), &key(ONE));
    assert_eq!(link.kind(), LinkKind::Agent);
    assert_eq!(link.at(), time(200));
    assert_eq!(link.origin(), None);
    assert!(link.after().is_empty());
}

// REQ-LINK-007
#[test]
fn no_session_and_an_empty_commit_have_no_link() {
    assert!(Case::new().decide().is_empty());
    let mut case = Case::new().session(ONE, &[edit(90, "/work/project/src/a.rs")], &[]);
    case.commit.changed.clear();
    assert_eq!(case.of(ONE), "NoCall NoMarker OtherFiles");
}
