//! Whether the ledger of a remote is merged.

use register_core::ids::CommitId;
use register_core::sync::receive::{Decision, Facts, Last, decide};
use register_core::sync::{FileError, Parsed, Trusted};

use crate::support::{Rng, check};
use crate::world::{commit, time};

// REQ-LEDGER-005: the note counts; when it is lost the ref in the store does; one that cannot be read allows nothing.
#[test]
fn the_accepted_commit_is_the_one_of_the_note_or_of_the_ref() {
    let trusted = Trusted {
        at: time(5),
        commit: commit('a'),
    };
    let known = || Some(Ok(Parsed::Known(trusted.clone())));
    let (a, c) = (commit('a'), commit('c'));
    let rows = [
        (None, None, Last::Nothing),
        (None, Some(&c), Last::Commit(c.clone())),
        (known(), None, Last::Commit(a.clone())),
        (known(), Some(&c), Last::Commit(a.clone())),
        (Some(Ok(Parsed::Newer)), Some(&c), Last::Unreadable),
        (Some(Err(FileError::NotExact)), Some(&c), Last::Unreadable),
        (Some(Err(FileError::NotExact)), None, Last::Unreadable),
    ];
    for (file, kept, expected) in rows {
        assert_eq!(Last::find(file, kept), expected);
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
