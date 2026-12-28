//! The result about signatures, from what Git says of each published commit.

use std::collections::BTreeSet;

use register_core::check::{History, RemoteLedger, Signature};
use register_core::ids::CommitId;
use register_core::verify::{MAX_PROBLEMS, Outcome, Reason, Signatures, Unproven};

use crate::commit;

fn ledger(remote: &str, commits: &[(char, Signature)]) -> RemoteLedger {
    let commits = commits.iter().map(|(digit, said)| (commit(*digit), *said));
    RemoteLedger {
        remote: remote.to_string(),
        history: History::Whole(commits.collect()),
    }
}

fn not_read(remote: &str) -> RemoteLedger {
    RemoteLedger {
        remote: remote.to_string(),
        history: History::NotRead,
    }
}

fn judge(ledgers: &[RemoteLedger], earlier: &[char]) -> Signatures {
    let earlier: BTreeSet<CommitId> = earlier.iter().map(|digit| commit(*digit)).collect();
    Signatures::of(ledgers, &earlier)
}

/// Checked, accepted, unsigned, refused, not verified, accepted earlier.
fn counts(of: &Signatures) -> [u64; 6] {
    [
        of.checked(),
        of.accepted(),
        of.unsigned(),
        of.refused(),
        of.unverified(),
        of.accepted_earlier(),
    ]
}

use Signature::{Accepted, CannotVerify, NotAccepted, NotSigned};

// REQ-LEDGER-003: a pass only when every published commit was accepted.
#[test]
fn only_a_whole_history_of_accepted_commits_passes() {
    let good = ledger("origin", &[('1', Accepted), ('2', Accepted)]);
    let one = |said| ledger("other", &[('1', Accepted), ('3', said)]);
    let cannot = Outcome::NotChecked(Reason::NoSignatureProgram);
    let cases: Vec<(Vec<RemoteLedger>, Outcome, [u64; 6])> = vec![
        (vec![good.clone()], Outcome::Pass, [2, 2, 0, 0, 0, 0]),
        // The commits that two remotes have are counted once.
        (
            vec![good.clone(), one(Accepted)],
            Outcome::Pass,
            [3, 3, 0, 0, 0, 0],
        ),
        (
            vec![good.clone(), one(NotSigned)],
            Outcome::Fail,
            [3, 2, 1, 0, 0, 0],
        ),
        (vec![one(NotAccepted)], Outcome::Fail, [2, 1, 0, 1, 0, 0]),
        (vec![one(CannotVerify)], cannot, [2, 1, 0, 0, 1, 0]),
        // What is certain counts before what is not.
        (
            vec![one(CannotVerify), ledger("x", &[('4', NotSigned)])],
            Outcome::Fail,
            [3, 1, 1, 0, 1, 0],
        ),
        (
            vec![good.clone(), not_read("other")],
            Outcome::Fail,
            [2, 2, 0, 0, 0, 0],
        ),
        // The copy of a ledger has a commit at least.
        (
            vec![ledger("other", &[])],
            Outcome::Fail,
            [0, 0, 0, 0, 0, 0],
        ),
        (
            vec![],
            Outcome::NotChecked(Reason::NothingPublished),
            [0; 6],
        ),
    ];
    for (ledgers, outcome, expected) in cases {
        let report = judge(&ledgers, &[]);
        assert_eq!(report.outcome(), outcome, "{ledgers:?}");
        assert_eq!(counts(&report), expected, "{ledgers:?}");
        let not_read: Vec<&str> = ledgers
            .iter()
            .filter(|one| match &one.history {
                History::NotRead => true,
                History::Whole(commits) => commits.is_empty(),
            })
            .map(|one| one.remote.as_str())
            .collect();
        assert_eq!(report.not_read(), not_read);
    }
}

// REQ-LEDGER-003: what an earlier check accepted is counted apart, and only that.
#[test]
fn what_an_earlier_check_accepted_is_counted_apart() {
    let ledgers = [
        ledger("a", &[('3', Accepted), ('2', Accepted), ('1', Accepted)]),
        ledger("b", &[('4', NotSigned), ('1', Accepted)]),
    ];
    let report = judge(&ledgers, &['1', '2', '9']);
    assert_eq!(counts(&report), [2, 1, 1, 0, 0, 2]);
    assert_eq!(report.outcome(), Outcome::Fail);
    let report = judge(&ledgers[..1], &['1', '2', '3']);
    assert_eq!(counts(&report), [0, 0, 0, 0, 0, 3]);
    assert_eq!(report.outcome(), Outcome::Pass);
}

// REQ-LEDGER-003: each commit that was not accepted, with every remote that has it, in the order of the histories.
#[test]
fn each_commit_that_was_not_accepted_is_named_with_its_remotes() {
    let ledgers = [
        ledger("a", &[('3', NotAccepted), ('1', NotSigned)]),
        ledger(
            "b",
            &[('4', CannotVerify), ('2', Accepted), ('1', NotSigned)],
        ),
    ];
    let report = judge(&ledgers, &[]);
    let found: Vec<(&CommitId, Unproven, Vec<&str>)> = report
        .failing()
        .iter()
        .map(|one| {
            let remotes = one.remotes.iter().map(String::as_str).collect();
            (&one.commit, one.why, remotes)
        })
        .collect();
    let expected = [
        (commit('3'), Unproven::NotAccepted, vec!["a"]),
        (commit('1'), Unproven::NotSigned, vec!["a", "b"]),
        (commit('4'), Unproven::CannotVerify, vec!["b"]),
    ];
    let expected = expected
        .each_ref()
        .map(|(id, why, on)| (id, *why, on.clone()));
    assert_eq!(found, expected);
    let words = expected.map(|(_, why, _)| why.to_string());
    assert_eq!(words, ["not accepted", "not signed", "cannot verify"]);
}

// REQ-NFR-005: a history of any length makes no answer without end.
#[test]
fn the_named_commits_have_a_limit_and_the_count_has_none() {
    let count = MAX_PROBLEMS + 3;
    let ids = (0..count).map(|number| CommitId::new(&format!("{number:040x}")).unwrap());
    let ledgers = [RemoteLedger {
        remote: "a".to_string(),
        history: History::Whole(ids.map(|id| (id, NotSigned)).collect()),
    }];
    let report = judge(&ledgers, &[]);
    assert_eq!(report.failing().len(), MAX_PROBLEMS);
    assert_eq!(report.unsigned(), count as u64);
}

// REQ-LEDGER-003: nothing looked at the signatures, and why.
#[test]
fn without_a_look_there_is_a_reason() {
    for reason in [Reason::NotRequired, Reason::NoBoolean("register.sign")] {
        let report = Signatures::without(reason);
        assert_eq!(report.outcome(), Outcome::NotChecked(reason));
        assert_eq!(report.not_looked(), Some(reason));
        assert_eq!(counts(&report), [0; 6]);
    }
}
