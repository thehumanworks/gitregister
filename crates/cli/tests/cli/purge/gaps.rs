//! A purge that ends anywhere, and the next one (REQ-STORE-007, REQ-NFR-006).

use super::*;
use crate::disturbed::Fault;
use crate::support::Footprint;

/// What has to be the same in the end: the refs of the sessions and what the ledgers hold, here and there, and the state.
fn left(two: &Two) -> Vec<String> {
    let tree = "refs/register/ledger^{tree}";
    let mut left = Vec::new();
    for place in [&two.a.store(), &two.remote] {
        left.push(git(place, &["ls-tree", "-r", "--name-only", tree]));
        left.push(git(place, &["for-each-ref", "refs/register/sessions"]));
    }
    for state in ["captured", "facts", "sessions", "purging"] {
        left.push(two.a.names(&format!("state/{state}")).join(" "));
    }
    let kept = "refs/register/remotes/origin/sessions";
    left.push(git(two.a.store(), &["for-each-ref", kept]));
    // The time of the tombstone is in its path, and stands still in the tests.
    left
}

/// Which of the five gaps a run ended in, by what it left.
fn gap(two: &Two) -> Option<usize> {
    let is_purged = two
        .a
        .ledger()
        .session(&key(SESSION))
        .is_some_and(|state| state.purged());
    let has_note = fs::exists(two.a.note(SESSION)).unwrap();
    let has_ref = two.a.refs().contains(&crate::sync::session_name(SESSION));
    match (is_purged, has_note, has_ref) {
        (false, false, _) => None,
        (false, true, _) => Some(1),
        (true, false, true) => panic!("a tombstone without its file"),
        (true, true, true) => Some(2),
        (true, true, false) if two.a.holds(MARKER) => Some(3),
        (true, true, false) if two.has_marker() => Some(4),
        // The remote is done, and the note is still there or was just removed.
        (true, _, false) => Some(5),
    }
}

/// Whichever call is the last one, or fails, the session is noted from the first write on, and the next run ends as one that
/// was not disturbed does.
fn interrupt(fault: Fault) {
    let two = Two::with_session("all", gits()[0].clone());
    let saved = [
        (two.a.register(), two.a.dir.at("saved")),
        (two.remote.clone(), two.a.dir.at("saved.git")),
    ];
    for (from, to) in &saved {
        crate::copy(from, to);
    }
    let code = Footprint::of(&two.a.code);
    let mut machine = Disturbed::new(&two.a.code);
    purge_on(&mut machine, SESSION, 0);
    let expected = left(&two);
    assert!(!two.a.holds(MARKER) && !two.has_marker());
    let pushes = machine.git.iter().zip(&machine.of_git);
    let pushes = pushes.filter(|(line, _)| line.contains(" push "));
    let mut faults: Vec<usize> = pushes.map(|(_, at)| *at).collect();
    assert_eq!(faults.len(), 2);
    faults.extend(&machine.changes);
    if fault == Fault::EndsAfter {
        // The calls that write or remove a state file are not among them, and come soon after.
        let first = *machine.changes.iter().min().unwrap();
        let next: Vec<usize> = faults.iter().flat_map(|at| [at + 1, at + 2]).collect();
        faults.extend(next);
        faults.extend((first..=machine.calls).step_by(25));
    }
    faults.sort_unstable();
    faults.dedup();
    drop(machine);
    let mut gaps = std::collections::BTreeSet::new();
    let mut by_sync = 0;
    println!("{} faults", faults.len());
    for (number, at) in faults.into_iter().enumerate() {
        for (from, to) in &saved {
            crate::copy(to, from);
        }
        let mut machine = Disturbed::new(&two.a.code);
        machine.fault = Some((at, fault));
        let ran = run_on(&["purge", SESSION], &mut machine);
        assert!(!ran.out.contains(MARKER) && !ran.err.contains(MARKER));
        drop(machine);
        // Nobody is told that it is done when it is not.
        if ran.status == 0 {
            assert_eq!(left(&two), expected, "{fault:?} at {at}");
            assert!(!two.a.holds(MARKER) && !two.has_marker(), "{at}");
        }
        let ended_in = gap(&two);
        gaps.extend(ended_in);
        // From the file on a sync does the rest too, here and there. It has a turn at every other of them.
        if number % 2 == 0 && ended_in.is_some() {
            by_sync += 1;
            two.a.ok(&["sync", "origin"]);
        } else {
            purge_on(&mut Disturbed::new(&two.a.code), SESSION, 0);
        }
        assert_eq!(left(&two), expected, "{fault:?} at {at}, gap {ended_in:?}");
        assert!(!two.a.holds(MARKER) && !two.has_marker(), "{at}");
        assert_eq!(Footprint::of(&two.a.code), code);
    }
    println!("{fault:?}: {gaps:?}");
    if fault == Fault::EndsAfter {
        assert_eq!(gaps.into_iter().collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
        assert!(by_sync > 5);
    }
}

// REQ-PRIV-002, REQ-STORE-007
#[test]
fn a_purge_that_ends_anywhere_is_completed_by_the_next_one() {
    interrupt(Fault::EndsAfter);
}

// REQ-PRIV-002, REQ-STORE-007
#[test]
fn a_purge_in_which_one_call_fails_is_completed_by_the_next_one() {
    interrupt(Fault::Fails);
}
