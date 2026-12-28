//! Whether the ledger of a remote is merged.

use register_core::ids::CommitId;
use register_core::sync::receive::{Decision, Facts, Last, decide, is_as_left, is_cut_short};
use register_core::sync::{FileError, Parsed, Trusted};

use crate::support::{Rng, check};
use crate::world::{commit, time};

// REQ-LEDGER-005: the note counts, or the ref in the store where that goes on from it; when the note is lost the ref does; one that
// cannot be read allows nothing.
#[test]
fn the_accepted_commit_is_the_one_of_the_note_or_of_the_ref() {
    let trusted = Trusted {
        at: time(5),
        commit: commit('a'),
    };
    let known = || Some(Ok(Parsed::Known(trusted.clone())));
    let (a, c) = (commit('a'), commit('c'));
    // The note, the ref, whether the ref goes on from the note, and the answer.
    let rows = [
        (None, None, false, Last::Nothing),
        (None, Some(&c), false, Last::Commit(c.clone())),
        (known(), None, false, Last::Commit(a.clone())),
        (known(), Some(&c), false, Last::Commit(a.clone())),
        // A program was ended after it had moved the ref and before it wrote the note.
        (known(), Some(&c), true, Last::Commit(c.clone())),
        (known(), Some(&a), true, Last::Commit(a.clone())),
        (known(), None, true, Last::Commit(a.clone())),
        (Some(Ok(Parsed::Newer)), Some(&c), true, Last::Unreadable),
        (
            Some(Err(FileError::NotExact)),
            Some(&c),
            true,
            Last::Unreadable,
        ),
        (
            Some(Err(FileError::NotExact)),
            None,
            false,
            Last::Unreadable,
        ),
    ];
    for (file, kept, continues, expected) in rows {
        assert_eq!(Last::find(file, kept, continues), expected);
    }
    assert_eq!(Last::Commit(a.clone()).commit(), Some(&a));
    assert_eq!(Last::Nothing.commit(), None);
    assert_eq!(Last::Unreadable.commit(), None);
}

// REQ-LEDGER-005, REQ-SYNC-006
#[test]
fn each_state_of_a_remote_has_one_answer() {
    use Decision::{Invalid, Merge, Missing, NoLedger, Replaced, Unchanged};
    let (a, c) = (commit('a'), commit('c'));
    let (nothing, last, unreadable) = (Last::Nothing, Last::Commit(a.clone()), Last::Unreadable);
    // What was accepted, what the remote has, whether it continues that, whether it is valid, and then the answer without
    // and with the word of the user.
    let rows = [
        (&nothing, None, false, true, NoLedger, NoLedger),
        (&last, None, false, true, Missing, NoLedger),
        (&unreadable, None, false, true, Missing, NoLedger),
        (&nothing, Some(&c), false, true, Merge, Merge),
        (&nothing, Some(&c), false, false, Invalid, Invalid),
        (&last, Some(&a), true, true, Unchanged, Unchanged),
        // The caller need not ask whether a commit continues itself.
        (&last, Some(&a), false, true, Unchanged, Unchanged),
        (&last, Some(&a), true, false, Invalid, Invalid),
        (&last, Some(&c), true, true, Merge, Merge),
        (&last, Some(&c), true, false, Invalid, Invalid),
        (&last, Some(&c), false, true, Replaced, Merge),
        (&last, Some(&c), false, false, Replaced, Invalid),
        (&unreadable, Some(&c), true, true, Replaced, Merge),
        (&unreadable, Some(&c), false, false, Replaced, Invalid),
    ];
    for (last, seen, continues, is_valid, without, with) in rows {
        let facts = |accept| Facts {
            last,
            seen,
            continues,
            is_valid,
            accept,
        };
        assert_eq!(decide(&facts(false)), without, "{:?}", facts(false));
        assert_eq!(decide(&facts(true)), with, "{:?}", facts(true));
    }
}

/// Facts in any combination.
#[derive(Debug)]
struct Case {
    last: Last,
    seen: Option<CommitId>,
    continues: bool,
    is_valid: bool,
    accept: bool,
}

fn case(rng: &mut Rng, _: usize) -> Case {
    let id = |rng: &mut Rng| commit(*rng.pick(&['a', 'b', 'c']));
    Case {
        last: match rng.below(4) {
            0 => Last::Nothing,
            1 => Last::Unreadable,
            _ => Last::Commit(id(rng)),
        },
        seen: (rng.below(4) > 0).then(|| id(rng)),
        continues: rng.below(2) == 0,
        is_valid: rng.below(4) > 0,
        accept: rng.below(2) == 0,
    }
}

// REQ-LEDGER-005: nothing gets in that does not continue the accepted ledger, unless the user takes it, and nothing that is
// not valid gets in at all.
#[test]
fn only_what_continues_the_accepted_ledger_is_merged() {
    check(5_000, 1, case, |case| {
        let answer = decide(&Facts {
            last: &case.last,
            seen: case.seen.as_ref(),
            continues: case.continues,
            is_valid: case.is_valid,
            accept: case.accept,
        });
        let is_same = case.seen.is_some() && case.last.commit() == case.seen.as_ref();
        let is_allowed = match &case.last {
            Last::Nothing => true,
            Last::Commit(_) => is_same || case.continues,
            Last::Unreadable => false,
        };
        let goes_on = matches!(answer, Decision::Merge | Decision::Unchanged);
        // What was accepted is never forgotten by itself.
        let is_kept = case.last == Last::Nothing || case.accept || answer != Decision::NoLedger;
        goes_on == (case.seen.is_some() && case.is_valid && (is_allowed || case.accept))
            && (answer == Decision::Unchanged) == (goes_on && is_same)
            && is_kept
            && (case.seen.is_none()) == matches!(answer, Decision::NoLedger | Decision::Missing)
    });
}

// REQ-LEDGER-005: a push is noted only when both notes are still what the run left there.
#[test]
fn both_notes_say_whether_somebody_accepted_something_meanwhile() {
    let (a, b) = (commit('a'), commit('b'));
    let noted = |commit: &CommitId| {
        let trusted = Trusted {
            at: time(5),
            commit: commit.clone(),
        };
        Some(Ok(Parsed::Known(trusted)))
    };
    let rows = [
        (None, None, None, true),
        (Some(&a), noted(&a), Some(&a), true),
        // Another program accepted `b`, or was ended between its two writes.
        (Some(&a), noted(&b), Some(&b), false),
        (Some(&a), noted(&a), Some(&b), false),
        (Some(&a), noted(&b), Some(&a), false),
        (None, noted(&b), None, false),
        (None, None, Some(&b), false),
        // It took a missing ledger as the new start, and one of the two is gone.
        (Some(&a), noted(&a), None, false),
        (Some(&a), None, Some(&a), false),
        (Some(&a), None, None, false),
        (Some(&a), Some(Ok(Parsed::Newer)), Some(&a), false),
        (None, Some(Err(FileError::NotExact)), None, false),
    ];
    for (left, file, kept, expected) in rows {
        let is_left = is_as_left(left, file.as_ref(), kept);
        assert_eq!(is_left, expected, "{left:?} {file:?} {kept:?}");
    }
}

// REQ-STORE-007
#[test]
fn a_copy_with_a_record_that_is_not_here_is_a_merge_that_was_cut_short() {
    let rows: [(&[&str], &[&str], bool); 6] = [
        (&[], &[], false),
        (&[], &["format"], false),
        (&["format"], &[], false),
        (&["format", "links/a"], &["format", "links/a"], false),
        (&["format", "links/a"], &["format", "links/b"], true),
        (&["links/a"], &["format", "links/a", "links/b"], false),
    ];
    for (copy, own, expected) in rows {
        let is_cut = is_cut_short(copy.iter().copied(), own.iter().copied());
        assert_eq!(is_cut, expected, "{copy:?} {own:?}");
    }
}
