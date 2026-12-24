//! The result `history`.

use register_core::verify::{Change, Fault, History, Outcome, Reason};
use register_kernel::names::LEDGER_REF;

use crate::commit;

// REQ-LEDGER-001, REQ-LEDGER-003: every way to lose a record of a parent is a failure that names the commit and the parent.
#[test]
fn only_an_addition_passes() {
    let (own, parent) = (commit('a'), commit('b'));
    let cases = [
        (Change::Added, None),
        (Change::Removed, Some(Fault::Removed(parent.clone()))),
        (Change::Changed, Some(Fault::Changed(parent.clone()))),
        (
            Change::TypeChanged,
            Some(Fault::TypeChanged(parent.clone())),
        ),
    ];
    for (change, fault) in cases {
        let mut report = History::new();
        report.commit();
        report.step(&own, &parent, b"links/\xff", change);
        let problems = report.problems().first();
        assert_eq!(
            problems.first().map(|one| one.fault.clone()),
            fault,
            "{change:?}"
        );
        let expected = match fault {
            None => Outcome::Pass,
            Some(_) => {
                assert_eq!(problems[0].commit.as_ref(), Some(&own));
                assert_eq!(problems[0].name, "links/\u{fffd}");
                Outcome::Fail
            }
        };
        assert_eq!(report.outcome(), expected);
        assert_eq!(report.commits(), 1);
        report.commit();
        assert_eq!(report.commits(), 2);
    }
    assert_eq!(History::new().commits(), 0);
}

// REQ-LEDGER-003
#[test]
fn a_history_without_anything_new_passes_and_none_is_not_checked() {
    assert_eq!(History::new().outcome(), Outcome::Pass);
    for reason in [Reason::NothingRecorded, Reason::NoLedger] {
        let report = History::without_ledger(reason);
        assert_eq!(report.outcome(), Outcome::NotChecked(reason));
    }
    let mut report = History::new();
    report.unreadable(LEDGER_REF, &commit('a'));
    assert_eq!(report.outcome(), Outcome::Fail);
    let problem = &report.problems().first()[0];
    assert_eq!(
        (problem.name.as_str(), &problem.commit, &problem.fault),
        (LEDGER_REF, &Some(commit('a')), &Fault::NoDifferences)
    );
}
