//! The evidence `files:<n>`.

use std::collections::BTreeMap;

use register_core::ids::Time;
use register_core::link::Edit;

use crate::case::{Case, edit, time};

const ONE: &str = "claude-code:one";
const A: &str = "/work/project/src/a.rs";
const NEW: &str = "/work/project/src/new.rs";
const YES: &str = "assisted files:1";
const TOO_EARLY: &str = "NoCall NoMarker BeforePrevious";
const TOO_LATE: &str = "NoCall NoMarker AfterCommit";

fn of(edits: &[Edit<'_>]) -> String {
    Case::new().session(ONE, edits, &[]).of(ONE)
}

// REQ-LINK-007: after the previous commit that changed the path, which was at 50, and not after this one, at 100.
#[test]
fn an_edit_counts_between_the_previous_commit_and_this_one() {
    let cases = [
        (A, 0, TOO_EARLY),
        (A, 49, TOO_EARLY),
        (A, 50, TOO_EARLY),
        (A, 51, YES),
        (A, 99, YES),
        (A, 100, YES),
        (A, 101, TOO_LATE),
        // No commit changed this one before.
        (NEW, 0, YES),
        (NEW, 50, YES),
        (NEW, 100, YES),
        (NEW, 101, TOO_LATE),
    ];
    for (path, at, expected) in cases {
        assert_eq!(of(&[edit(at, path)]), expected, "{path} {at}");
    }
}

// REQ-LINK-007: after an intervening commit, one edit before it and one after this commit are nothing together.
#[test]
fn the_edit_that_counts_is_one_edit() {
    assert_eq!(of(&[edit(40, A), edit(110, A)]), TOO_EARLY);
    assert_eq!(of(&[edit(40, A), edit(60, A), edit(110, A)]), YES);
    // The previous commit has a later time than this one, because a clock was wrong.
    let mut case = Case::new().session(ONE, &[edit(90, A), edit(110, A)], &[]);
    case.commit.changed = [("src/a.rs".as_bytes(), Some(time(105)))].into();
    assert_eq!(case.of(ONE), TOO_EARLY);
}

// REQ-LINK-007: nothing shows that an edit without a time was made between the two commits.
#[test]
fn an_edit_without_a_time_is_no_evidence() {
    for path in [A, NEW] {
        let edit = Edit { at: None, path };
        assert_eq!(of(&[edit]), "NoCall NoMarker NoTime", "{path}");
    }
    let edits = [Edit { at: None, path: A }, edit(90, NEW)];
    assert_eq!(of(&edits), YES);
}

// REQ-LINK-006: the number is that of the files, not of the edits.
#[test]
fn each_path_counts_once() {
    let other = "/work/project/README.md";
    let twice = "/work/project/./src/a.rs";
    assert_eq!(of(&[edit(90, A), edit(95, A), edit(96, twice)]), YES);
    assert_eq!(of(&[edit(90, A), edit(90, NEW)]), "assisted files:2");
    let mixed = [edit(40, A), edit(90, NEW), edit(90, other)];
    assert_eq!(of(&mixed), YES);
    assert_eq!(of(&[]), "NoCall NoMarker NoEdit");
}

// REQ-LINK-006: 99,999 also stands for more.
#[test]
fn the_number_has_a_limit() {
    let paths: Vec<String> = (0..100_001).map(|n| format!("/work/project/{n}")).collect();
    let edits: Vec<Edit<'_>> = paths.iter().map(|path| edit(90, path)).collect();
    let changed = paths.iter().map(|path| &path["/work/project/".len()..]);
    let changed: BTreeMap<&[u8], Option<Time>> =
        changed.map(|path| (path.as_bytes(), None)).collect();
    let cases = [
        (99_998, "assisted files:99998"),
        (99_999, "assisted files:99999"),
        (100_000, "assisted files:99999"),
        (100_001, "assisted files:99999"),
    ];
    for (count, expected) in cases {
        let mut case = Case::new().session(ONE, &edits[..count], &[]);
        case.commit.changed = changed.clone();
        assert_eq!(case.of(ONE), expected);
    }
}
