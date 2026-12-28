//! A history that was replaced or is gone: nothing is merged and nothing sent until the user says which one counts
//! (REQ-LEDGER-005).

use super::*;
use crate::make::link;

/// Two clones in step, with one transcript on the remote.
pub(super) fn in_step(git_program: PathBuf) -> Two {
    let two = Two::sharing("all", git_program);
    two.a.did("codex:1", "one", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    two.sync(&two.b, &[], 0);
    two
}

/// Removes everything of the register from the remote, as `git push --mirror` from a clone without the store's refs does.
pub fn mirror(two: &Two) {
    git(&two.b.code, &["push", "-q", "--mirror", &two.remote]);
    assert!(two.refs().is_empty());
}

// REQ-LEDGER-005
#[test]
fn a_replaced_history_waits_for_the_user() {
    for git_program in gits() {
        let two = in_step(git_program);
        let other = two.plant(None, &[link(7, 7, 0)]);
        two.a.did("codex:2", "two", 1, "HEAD");
        let before = (two.refs(), two.a.ledger(), two.a.trusted());
        let one = two.sync(&two.a, &[], 2);
        assert_eq!(ends(&one), as_ends("replaced", "not tried"));
        assert!(text(&one, "error").contains("'gitregister sync --accept origin'"));
        assert_eq!((two.refs(), two.a.ledger(), two.a.trusted()), before);
        assert_eq!(two.a.error(), Some("replaced"));

        let one = two.sync(&two.a, &["--accept"], 0);
        assert_eq!(ends(&one), as_ends("merged", "done"));
        // Everything that this clone has and may share is on top of the new start.
        assert_eq!((sent(&one), two.a.error()), ([2, 2, 0, 0], None));
        assert_eq!(two.records_on_remote().len(), 5);
        let parents = git(&two.remote, &["rev-list", "--parents", "-1", LEDGER_REF]);
        assert!(parents.contains(other.as_str()));
        // It can be said again, and then there is nothing to accept.
        let ran = two.run(&two.a, &["sync", "origin", "--accept"]);
        assert_eq!(ran.status, 0);
        assert!(ran.err.contains("nothing to accept"), "{}", ran.err);
    }
}

// REQ-LEDGER-005, REQ-SYNC-003: what the remote lost comes back as it was, the refs of the sessions too.
#[test]
fn a_missing_history_is_restored() {
    for git_program in gits() {
        let two = in_step(git_program);
        let before = two.refs();
        assert_eq!(before.len(), 2);
        mirror(&two);
        let one = two.sync(&two.a, &[], 2);
        assert_eq!(ends(&one), as_ends("missing", "not tried"));
        assert_eq!(two.a.error(), Some("missing"));
        assert!(two.refs().is_empty());
        let kept = two.a.kept();

        let dry = two.sync(&two.a, &["--restore", "--dry-run"], 0);
        assert!(two.refs().is_empty() && two.a.error() == Some("missing"));
        let one = two.sync(&two.a, &["--restore"], 0);
        assert_eq!(text(&one, "published"), "done");
        assert_eq!((sent(&one), transcripts(&one).len()), ([1, 1, 0, 0], 1));
        for name in ["records", "transcripts", "refs", "held"] {
            assert_eq!(dry.get(name), one.get(name), "{name}");
        }
        assert_eq!((two.refs(), two.a.kept()), (before.clone(), kept));
        assert_eq!(two.a.error(), None);
        let ran = two.run(&two.a, &["sync", "origin", "--restore"]);
        assert_eq!(ran.status, 0);
        assert!(ran.err.contains("nothing to restore"), "{}", ran.err);
        // The transcript alone is missing, and it is one that this clone captured.
        let name = session_name("codex:1");
        git(&two.remote, &["update-ref", "-d", &name]);
        for more in [&["--dry-run"][..], &[]] {
            let restore = [&["sync", "origin", "--json", "--restore"], more].concat();
            let ran = two.run(&two.a, &restore);
            assert_eq!(transcripts(&about(&ran, "origin")), ["codex:1"]);
            assert!(!ran.err.contains("nothing to restore"), "{}", ran.err);
        }
        assert_eq!(two.refs(), before);
    }
}

// REQ-LEDGER-005: the other answer to a missing history.
#[test]
fn a_missing_history_is_accepted() {
    let two = in_step(gits()[0].clone());
    mirror(&two);
    two.a.ok(&["private", "codex:1"]);
    let one = two.sync(&two.a, &["--accept"], 0);
    // What is private by now does not go to the new start.
    assert_eq!(ends(&one), as_ends("no ledger", "nothing to send"));
    assert!(two.refs().is_empty() && two.a.error().is_none());
    assert_eq!(two.sync(&two.a, &[], 0).get("error"), None);
}

// REQ-SYNC-001: to restore is to send, so it needs the consent.
#[test]
fn to_restore_needs_the_consent() {
    let two = in_step(gits()[0].clone());
    mirror(&two);
    two.a.ok(&["share", "origin", "none"]);
    let one = two.sync(&two.a, &["--restore"], 2);
    assert_eq!(ends(&one), as_ends("missing", "not shared"));
    assert!(text(&one, "error").contains("'gitregister share origin <level>'"));
    assert!(two.refs().is_empty());
    two.a.ok(&["share", "origin", "ledger"]);
    two.sync(&two.a, &["--restore"], 0);
    assert_eq!(two.refs().len(), 1);
}

// REQ-SYNC-003: both are about one remote that is named, and about one answer.
#[test]
fn the_answer_is_for_one_remote() {
    let two = Two::new(gits()[0].clone());
    let before = two.a.everything();
    for (arguments, says) in [
        (&["sync", "--accept"][..], "'--accept' is about one remote"),
        (&["sync", "--restore"], "'--restore' is about one remote"),
        (
            &["sync", "origin", "--accept", "--restore"],
            "only one of them",
        ),
        (
            &["sync", "elsewhere"],
            "there is no remote 'elsewhere' here",
        ),
    ] {
        let refused = two.a.refused(arguments);
        assert!(refused.contains(says), "{refused}");
    }
    assert_eq!(two.a.everything(), before);
    // Nothing was accepted before, so there is nothing to restore, and it goes on.
    two.a.ok(&["share", "origin", "all"]);
    two.a.did("codex:1", "one", 1, "HEAD");
    let one = two.sync(&two.a, &["--restore"], 0);
    assert_eq!(ends(&one), as_ends("no ledger", "done"));
}
