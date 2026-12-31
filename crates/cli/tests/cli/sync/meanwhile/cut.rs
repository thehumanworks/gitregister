//! A program of this clone that is killed inside its merge, and another one that is at work meanwhile: what came in stays, and
//! no answer is older than what was accepted last (the model `verification/models/sharing`).

use std::collections::BTreeSet;
use std::rc::Rc;

use super::super::history::mirror;
use super::super::*;
use crate::disturbed::Fault;

/// The ref with which a store keeps the ledger of `origin`.
const KEPT: &str = "refs/register/remotes/origin/ledger";

/// What a run says that ended the merge of another one.
const WAS_CUT: &str = "an earlier run was cut short while it merged its ledger";

/// The paths of the records below a ref, none when there is no such ref.
fn records(repository: &str, name: &str) -> BTreeSet<String> {
    if refs(repository, name).is_empty() {
        return BTreeSet::new();
    }
    let paths = git(repository, &["ls-tree", "-r", "--name-only", name]);
    let paths = paths.lines().filter(|path| *path != "format");
    paths.map(str::to_string).collect()
}

fn own(one: &Fixture) -> BTreeSet<String> {
    records(&one.store(), LEDGER_REF)
}

/// Whether a merge was cut: the copy of the ledger of the remote moved, and the ledger of the clone lacks a record of it.
pub(super) fn is_cut(one: &Fixture) -> bool {
    !records(&one.store(), KEPT).is_subset(&own(one))
}

/// The value of a ref, if there is one.
fn value(repository: &str, name: &str) -> Option<String> {
    refs(repository, name).pop().map(|(_, id)| id)
}

/// The commit in the state file `trusted`.
fn noted(one: &Fixture) -> Option<String> {
    let trusted = String::from_utf8(one.trusted()?).unwrap();
    let start = trusted.split_once("\"commit\":\"").unwrap().1;
    Some(start.split_once('"').unwrap().0.to_string())
}

/// Kills a command after the first of its writes that leaves this behind. The remote stands as before in each try.
#[track_caller]
pub(super) fn killed_when(two: &Two, one: &Fixture, arguments: &[&str], is_so: impl Fn() -> bool) {
    let saved = [
        (one.register(), one.dir.at("before-the-kill")),
        (two.remote.clone(), one.dir.at("before-the-kill.git")),
    ];
    for (from, to) in &saved {
        crate::copy(from, to);
    }
    for at in 1.. {
        let mut machine = two.machine(one);
        machine.at_write = Some((at, Fault::EndsAfter));
        run_on(arguments, &mut machine);
        assert!(at <= machine.writes, "{arguments:?} does not do that");
        drop(machine);
        if is_so() {
            return;
        }
        for (from, to) in &saved {
            crate::copy(to, from);
        }
    }
}

/// Does something once, before the first request for the lock at which this is so.
pub(super) fn before_the_lock_when(
    machine: &mut Disturbed,
    is_so: impl Fn() -> bool + 'static,
    does: impl FnOnce() + 'static,
) {
    let mut does = Some(does);
    machine.before_lock = Some(Box::new(move || {
        if does.is_some()
            && is_so()
            && let Some(does) = does.take()
        {
            does();
        }
    }));
}

// REQ-LEDGER-002, REQ-LEDGER-005, REQ-SYNC-005: whatever is run next, and also when the remote has nothing new or lost its register
// meanwhile, what came in is in the ledger of the clone beside its own newer records, and the run says that it ended the merge.
// model: Sharing.WhatCameInStays, Sharing.AFinishedSyncLeavesNothing
#[test]
fn a_merge_that_was_cut_is_ended_before_anything_else() {
    let cases: [(bool, &[&str], u8, usize); 7] = [
        (false, &["fetch", "origin"], 0, 4),
        (false, &["sync", "origin"], 0, 6),
        (false, &["sync", "origin", "--accept"], 0, 6),
        (true, &["fetch", "origin"], 2, 0),
        (true, &["sync", "origin"], 2, 0),
        (true, &["sync", "origin", "--accept"], 0, 6),
        (true, &["sync", "origin", "--restore"], 0, 6),
    ];
    for git_program in gits() {
        for (is_lost, arguments, status, there) in cases {
            let two = Two::sharing("ledger", git_program.clone());
            two.a.did("codex:1", "one", 1, "HEAD");
            two.sync(&two.a, &[], 0);
            two.b.did("codex:2", "two", 1, "HEAD");
            two.sync(&two.b, &[], 0);
            let before = own(&two.a);
            killed_when(&two, &two.a, &["fetch", "origin"], || is_cut(&two.a));
            assert_eq!(own(&two.a), before);
            // The clone goes on with its own work.
            two.a.did("codex:3", "three", 1, "HEAD");
            let before = own(&two.a);
            if is_lost {
                mirror(&two);
            }
            // A dry run changes nothing, and reads both.
            let stands = (two.refs(), two.a.kept(), own(&two.a));
            let dry = [arguments, &["--dry-run"]].concat();
            let dry = (arguments[0] == "sync").then(|| two.run(&two.a, &dry));
            assert!(dry.is_none_or(|dry| dry.status == status));
            assert_eq!((two.refs(), two.a.kept(), own(&two.a)), stands);

            let ran = two.run(&two.a, arguments);
            let case = format!("{arguments:?} {is_lost}: {}{}", ran.out, ran.err);
            assert_eq!(ran.status, status, "{case}");
            assert_eq!(
                (ran.out.clone() + &ran.err).matches(WAS_CUT).count(),
                1,
                "{case}"
            );
            // It changed something here, whatever else came of it.
            assert!(!ran.err.contains("nothing was"), "{case}");
            assert_eq!(
                own(&two.a),
                own(&two.b).union(&before).cloned().collect(),
                "{case}"
            );
            assert_eq!(two.records_on_remote().len(), there, "{case}");
            if status == 0 {
                // Nothing is left for the next one.
                assert_eq!(
                    (noted(&two.a), two.a.error()),
                    (value(&two.remote, LEDGER_REF), None)
                );
                let ran = two.run(&two.a, arguments);
                assert!(!(ran.out + &ran.err).contains(WAS_CUT), "{case}");
            }
        }
    }
}

// REQ-LEDGER-002, REQ-LEDGER-005: the answer to a push comes when another program of the clone has accepted a new start and was
// killed on the way. What that one left stands, and the next run ends it.
// model: Sharing.WhatCameInStays, Sharing.TrustedNeverGoesBack
#[test]
fn a_push_is_not_noted_over_what_was_accepted_meanwhile() {
    for git_program in gits() {
        let two = Rc::new(Two::sharing("ledger", git_program));
        two.a.did("codex:1", "one", 1, "HEAD");
        two.b.did("codex:2", "two", 1, "HEAD");
        let others = Rc::clone(&two);
        let mut machine = two.machine(&two.a);
        let is_pushed = Rc::clone(&two);
        before_the_lock_when(
            &mut machine,
            move || !is_pushed.refs().is_empty(),
            move || {
                others.sync(&others.a, &[], 0);
                mirror(&others);
                others.sync(&others.b, &["--accept"], 0);
                killed_when(&others, &others.a, &["sync", "origin", "--accept"], || {
                    is_cut(&others.a)
                });
            },
        );
        two.sync_on(&mut machine, &[], 0);
        drop(machine);
        let new_start = value(&two.remote, LEDGER_REF);
        assert!(new_start.is_some() && value(&two.a.store(), KEPT) == new_start);
        assert!(is_cut(&two.a) && noted(&two.a) != new_start);
        // The person said yes to that history, and was not heard to the end.
        let one = two.sync(&two.a, &[], 2);
        assert_eq!(ends(&one), as_ends("replaced", "not tried"));
        // The records of that history are here by now.
        let said = text(&one, "error");
        assert!(!said.contains("nothing was"), "{said}");
        assert!(own(&two.b).is_subset(&own(&two.a)));
        two.sync(&two.a, &["--accept"], 0);
        two.sync(&two.b, &[], 0);
        assert_eq!((own(&two.a).len(), own(&two.a)), (4, own(&two.b)));
    }
}

// REQ-LEDGER-005: the user accepted that the remote has nothing, and that run was killed when it had given up one of the two notes.
// The answer to an older push writes neither.
// model: Sharing.TrustedNeverGoesBack
#[test]
fn a_push_is_not_noted_when_what_was_accepted_is_half_given_up() {
    for git_program in gits() {
        let two = Rc::new(Two::sharing("ledger", git_program));
        two.a.did("codex:1", "one", 1, "HEAD");
        let (is_pushed, others) = (Rc::clone(&two), Rc::clone(&two));
        let mut machine = two.machine(&two.a);
        let left = Rc::new(std::cell::RefCell::new(None));
        let was_left = Rc::clone(&left);
        before_the_lock_when(
            &mut machine,
            move || !is_pushed.refs().is_empty(),
            move || {
                let a = &others.a;
                others.sync(a, &[], 0);
                mirror(&others);
                a.ok(&["share", "origin", "none"]);
                killed_when(&others, a, &["sync", "origin", "--accept"], || {
                    value(&a.store(), KEPT).is_none() && noted(a).is_some()
                });
                *was_left.borrow_mut() = Some(a.trusted());
            },
        );
        two.sync_on(&mut machine, &[], 0);
        drop(machine);
        assert_eq!(value(&two.a.store(), KEPT), None);
        assert_eq!(left.take(), Some(two.a.trusted()));
    }
}

// REQ-SYNC-005, REQ-LEDGER-005: another program of the clone took in what this one pushed, and was killed before it noted that. This one
// has nothing to write, and the commit counts as accepted all the same.
// model: Sharing.ADoneSyncIsNoted
#[test]
fn what_a_done_sync_pushed_is_the_accepted_ledger() {
    for git_program in gits() {
        let two = Rc::new(Two::sharing("ledger", git_program));
        two.a.did("codex:1", "one", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        let first = value(&two.remote, LEDGER_REF);
        two.a.did("codex:2", "two", 1, "HEAD");
        let (is_pushed, others, old) = (Rc::clone(&two), Rc::clone(&two), first.clone());
        let mut machine = two.machine(&two.a);
        before_the_lock_when(
            &mut machine,
            move || value(&is_pushed.remote, LEDGER_REF) != old,
            move || {
                let a = &others.a;
                killed_when(&others, a, &["fetch", "origin"], || {
                    value(&a.store(), KEPT) == value(&others.remote, LEDGER_REF)
                });
            },
        );
        let one = two.sync_on(&mut machine, &[], 0);
        drop(machine);
        assert_eq!(text(&one, "published"), "done");
        let pushed = value(&two.remote, LEDGER_REF);
        assert_eq!(
            (value(&two.a.store(), KEPT), noted(&two.a)),
            (pushed.clone(), first)
        );
        mirror(&two);
        two.sync(&two.a, &["--restore"], 0);
        assert_eq!(value(&two.remote, LEDGER_REF), pushed);
        assert_eq!((noted(&two.a), two.a.error()), (pushed, None));
    }
}

// REQ-LEDGER-005, REQ-SYNC-004: a look that is older than what another program of the clone accepted, or was accepting when it was
// killed, is no history that went back.
// model: Sharing.NoFalseAlarm
#[test]
fn an_old_look_is_not_a_replaced_history() {
    for git_program in gits() {
        for is_killed in [false, true] {
            for arguments in [&["sync", "origin"][..], &["fetch", "origin"]] {
                let two = Rc::new(Two::sharing("ledger", git_program.clone()));
                two.b.did("codex:1", "one", 1, "HEAD");
                two.sync(&two.b, &[], 0);
                two.sync(&two.a, &[], 0);
                two.b.did("codex:2", "two", 1, "HEAD");
                two.sync(&two.b, &[], 0);
                let others = Rc::clone(&two);
                let mut machine = two.machine(&two.a);
                let mut is_first = true;
                machine.after_look = Some(Box::new(move || {
                    if !std::mem::take(&mut is_first) {
                        return;
                    }
                    let (a, b) = (&others.a, &others.b);
                    b.did("codex:3", "three", 1, "HEAD");
                    others.sync(b, &[], 0);
                    if is_killed {
                        killed_when(&others, a, &["fetch", "origin"], || is_cut(a));
                    } else {
                        assert_eq!(others.run(a, &["fetch", "origin"]).status, 0);
                    }
                }));
                let ran = run_on(arguments, &mut machine);
                assert_eq!(
                    (ran.status, two.a.error()),
                    (0, None),
                    "{}{}",
                    ran.out,
                    ran.err
                );
                let looks = machine.git.iter().filter(|line| line.contains("ls-remote"));
                assert_eq!(looks.count(), 2, "{arguments:?} {is_killed}");
                assert_eq!(own(&two.a), own(&two.b));
                assert_eq!(noted(&two.a), value(&two.remote, LEDGER_REF));
            }
        }
    }
}

// REQ-INST-006, REQ-STORE-007. A drain can move the local ledger after the first half of a merge.
// model: Store.TheLedgerCatchesUp, Store.RepairSaysInOrderOnlyWhenItIs
#[test]
fn a_repair_ends_a_merge_after_its_own_drain() {
    use crate::drain::{CLAUDE, CLAUDE_ID, claude};
    let two = Two::sharing("ledger", gits()[0].clone());
    let a = &two.a;
    a.did("codex:1", "one", 1, "HEAD");
    two.sync(a, &[], 0);
    two.b.did("codex:2", "two", 1, "HEAD");
    two.sync(&two.b, &[], 0);
    killed_when(&two, a, &["fetch", "origin"], || is_cut(a));
    let before = noted(a);
    let local = own(a);
    let kept = records(&a.store(), KEPT);
    let transcript = a.place("p/s.jsonl", CLAUDE);
    a.stop(1, &claude(CLAUDE_ID), &transcript);
    // Neither diagnostic nor repair needs to go there.
    std::fs::rename(&two.remote, a.dir.at("gone.git")).unwrap();
    let doctor = a.run(&["doctor"]);
    assert!(
        doctor.out.contains("origin") && doctor.out.contains("repair"),
        "{}",
        doctor.out
    );
    let ran = a.run(&["repair"]);
    assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
    assert!(ran.out.contains("origin"), "{}", ran.out);
    assert_eq!(noted(a), before);
    let current = own(a);
    assert!(local.is_subset(&current) && kept.is_subset(&current));
    assert!(!is_cut(a));
    assert_eq!(a.stored(&claude(CLAUDE_ID)), [CLAUDE]);
    assert!(a.queued().is_empty());
    assert!(!a.run(&["doctor"]).out.contains("merge was cut short"));
}
