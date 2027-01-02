//! Which markers a `sync` takes away, and the further round for a push that ended while it was at work.

use std::cell::RefCell;
use std::rc::Rc;

use super::world::{NOW, follow_on, machine, mark};
use super::*;
use crate::disturbed::Fault;

/// The time of a push that began this long ago.
fn age(seconds: u64) -> u64 {
    NOW - seconds
}

// REQ-SYNC-008, DECISIONS D78, model: AutoSync.ShownAsDoneIsDone, Sharing.AWaitingPushIsShownEverywhere: a finished sync takes away
// the markers of the pushes that were over when it began, and no others: not one of a push that still runs, nor one of another
// remote. Whoever typed it.
#[test]
fn a_marker_goes_only_with_a_sync_that_saw_its_push() {
    for git_program in gits() {
        for is_typed in [true, false] {
            let two = without_key("ledger", git_program.clone());
            let over = Push::is_made(&two, "origin", 1);
            let runs = Push::begins(&two, "origin", 2);
            mark(&two, "other", 3, Some(over.id()), NOW);
            match is_typed {
                true => drop(person(&two, "origin", 0)),
                false => follow(&two, "origin", &over),
            }
            assert!(links_to(&two.remote, &over.commit));
            assert!(!links_to(&two.remote, &runs.commit));
            assert_eq!((over.is_marked(&two), runs.is_marked(&two)), (false, true));
            assert_eq!(markers_of(&two, "other"), 1);
        }
    }
}

// REQ-SYNC-008, model: AutoSync.ShownAsDoneIsDone, AutoSync.EveryPushIsFollowed: a push that ends between the drain of a sync and its
// look at the remote has its commit still in the queue. The sync finds nothing of it, so the marker stays for the further round, and
// where no push is followed for the next `sync`.
#[test]
fn a_push_that_ends_after_the_drain_is_not_done_with_it() {
    for git_program in gits() {
        for is_auto in [true, false] {
            let two = without_key("ledger", git_program.clone());
            if !is_auto {
                sets_auto(&two, "origin", "false");
            }
            two.a.did("codex:1", "one", 1, "HEAD");
            let two = Rc::new(two);
            let made = Rc::new(RefCell::new(None));
            let mut machine = machine(&two);
            let said = machine.said.clone();
            let (of_two, of_push) = (Rc::clone(&two), Rc::clone(&made));
            // Before the first look, which comes after the drain.
            machine.before_look = Some(Box::new(move || {
                let mut made = of_push.borrow_mut();
                if made.is_none() {
                    let mut push = Push::begins_with_an_event(&of_two, "origin", 1);
                    push.sends(&of_two, "origin");
                    push.ends();
                    *made = Some(push);
                }
            }));
            let ran = run_on(&["sync", "origin", "--json"], &mut machine);
            assert_eq!((ran.status, &*ran.err), (0, ""));
            // The round that nobody typed says nothing: neither the document nor standard error has it.
            assert_eq!(list(&ran.json(), "remotes").len(), 1);
            assert_eq!(said.text(), "");
            let push = made.take().unwrap();
            assert_eq!(links_to(&two.remote, &push.commit), is_auto);
            assert_eq!(push.is_marked(&two), !is_auto);
            let rounds: &[&str] = if is_auto { &["done"] } else { &[] };
            assert_eq!(log_of(&two), rounds);
            person(&two, "origin", 0);
            assert!(links_to(&two.remote, &push.commit) && !push.is_marked(&two));
        }
    }
}

// REQ-SYNC-008, model: AutoSync.ShownAsDoneIsDone: a sync that is killed anywhere, also between two remotes, leaves the marker of
// each push that the remote does not have yet.
#[test]
fn a_marker_outlives_a_sync_that_is_killed() {
    let mut ends = [0; 2];
    for at in 1.. {
        let two = without_key("ledger", gits()[0].clone());
        let other = two.a.dir.at("other.git");
        git("/", &["init", "-q", "--bare", &other]);
        git(&two.a.code, &["remote", "add", "other", &other]);
        two.a.ok(&["share", "other", "ledger"]);
        let pushes = [
            ("origin", Push::is_made(&two, "origin", 1)),
            ("other", Push::is_made(&two, "other", 2)),
        ];
        let mut machine = machine(&two);
        machine.at_write = Some((at, Fault::EndsAfter));
        run_on(&["sync"], &mut machine);
        if machine.fault.is_none() {
            assert!(at > 6, "{at}");
            assert_eq!(two.a.queued(), [""; 0]);
            break;
        }
        for (place, (remote, push)) in [&two.remote, &other].into_iter().zip(&pushes) {
            let is_there = links_to(place, &push.commit);
            assert!(is_there || push.is_marked(&two), "{remote} {at}");
            ends[usize::from(is_there)] += 1;
        }
    }
    assert!(ends.iter().all(|number| *number > 0), "{ends:?}");
}

// REQ-SYNC-008, model: AutoSync.ShownAsDoneIsDone: when the drain of a sync did not come to its end, an event of the push can wait
// still. The sync sends what the ledger has and clears nothing.
#[test]
fn a_sync_whose_drain_did_not_end_clears_no_marker() {
    let two = without_key("ledger", gits()[0].clone());
    let mut push = Push::begins_with_an_event(&two, "origin", 1);
    push.sends(&two, "origin");
    push.ends();
    let mut machine = machine(&two);
    // Somebody has the lock for as long as the drain asks.
    machine.busy = 200;
    follow_on(&mut machine, "origin", Some(push.id()));
    assert_eq!(machine.busy, 0);
    assert!(!links_to(&two.remote, &push.commit));
    assert!(push.is_marked(&two));
    // The remote gets no link, because this clone does not know it yet.
    assert_eq!(log_of(&two).last().unwrap(), "nothing-to-send");
    follow(&two, "origin", &push);
    assert!(links_to(&two.remote, &push.commit) && !push.is_marked(&two));
}

// REQ-SYNC-008, model: AutoSync.ShownAsDoneIsDone: what is known of a push by its marker and its age.
#[test]
fn a_marker_without_a_process_stays_for_an_hour() {
    let two = without_key("ledger", gits()[0].clone());
    let runs = Push::begins(&two, "origin", 1);
    let over = Push::is_made(&two, "origin", 2);
    let (hour, day) = (3_600, 86_400);
    for (pusher, at, stays) in [
        (None, age(0), true),
        (None, age(10), true),
        (None, age(hour), true),
        (None, age(hour + 1), false),
        (Some(over.id()), age(0), false),
        // The process of this one can be another one since.
        (Some(runs.id()), age(0), true),
        (Some(runs.id()), age(day), true),
        (Some(runs.id()), age(day + 1), false),
        // The clock of this machine was put back.
        (None, NOW + 100, true),
        (Some(over.id()), NOW + 100, false),
    ] {
        fs::remove_dir_all(format!("{}/events", two.a.register())).unwrap();
        mark(&two, "origin", 5, pusher, at);
        person(&two, "origin", 0);
        let left = usize::from(stays);
        assert_eq!(markers_of(&two, "origin"), left, "{pusher:?} {at}");
        // None of them is a reason for a further round.
        assert_eq!(log_of(&two), [""; 0]);
    }
}

// REQ-SYNC-008, model: AutoSync.EveryRunEnds: a sync does not wait for a push that is under way, nor go round for a marker that it
// knows and may not take away.
#[test]
fn a_sync_ends_while_another_push_is_under_way() {
    for pusher in ["runs", "none"] {
        let two = without_key("ledger", gits()[0].clone());
        let push = Push::begins(&two, "origin", 1);
        let id = (pusher == "runs").then(|| push.id());
        mark(&two, "origin", 1, id, NOW - 10);
        let mut machine = machine(&two);
        let one = two.sync_on(&mut machine, &[], 0);
        assert_eq!((number(&one, "tries"), machine.pauses), (1, 0));
        assert_eq!((markers_of(&two, "origin"), log_of(&two)), (1, vec![]));
    }
}

// REQ-SYNC-008, model: AutoSync, rule 11: only a sync that finished at the remote takes markers away. Not a dry run, a `fetch`, a
// sync that was refused, one of another remote or one that did not reach it.
#[test]
fn a_marker_outlives_every_other_end() {
    let two = without_key("ledger", gits()[0].clone());
    let other = two.a.dir.at("other.git");
    git("/", &["init", "-q", "--bare", &other]);
    git(&two.a.code, &["remote", "add", "other", &other]);
    two.a.ok(&["share", "other", "ledger"]);
    let push = Push::is_made(&two, "origin", 1);
    let away = two.a.dir.at("away.git");
    for (arguments, status) in [
        (&["sync", "origin", "--dry-run"][..], 0),
        (&["fetch", "origin"], 0),
        (&["sync", "other"], 0),
        (&["sync", "origin", "--dry-run", "--json"], 0),
        (&["status"], 0),
    ] {
        let ran = run_on(arguments, &mut machine(&two));
        assert_eq!(ran.status, status, "{arguments:?} {}", ran.err);
        assert!(push.is_marked(&two), "{arguments:?}");
    }
    two.hook("pre-receive", "exit 1");
    person(&two, "origin", 2);
    assert!(push.is_marked(&two));
    fs::remove_file(format!("{}/hooks/pre-receive", two.remote)).unwrap();
    fs::rename(&two.remote, &away).unwrap();
    person(&two, "origin", 2);
    assert!(push.is_marked(&two));
    fs::rename(&away, &two.remote).unwrap();
    // With nothing shared there is nothing to wait for, so this is an end that takes it away.
    two.a.ok(&["share", "origin", "none"]);
    person(&two, "origin", 0);
    assert!(!push.is_marked(&two));
    assert_eq!(two.refs(), []);
}

// REQ-SYNC-008: two pushes one after the other, of which each starts its sync, and one right after the commit that a drain has not
// read yet: the remote has everything in the end, and nothing waits.
#[test]
fn pushes_in_a_row_are_all_followed() {
    for git_program in gits() {
        let two = without_key("ledger", git_program);
        let first = Push::is_made(&two, "origin", 1);
        let mut second = Push::begins_with_an_event(&two, "origin", 2);
        second.sends(&two, "origin");
        second.ends();
        follow(&two, "origin", &second);
        assert!(links_to(&two.remote, &first.commit) && links_to(&two.remote, &second.commit));
        assert_eq!(markers_of(&two, "origin"), 0);
        // The sync of the first one finds that all is done.
        follow(&two, "origin", &first);
        assert_eq!(log_of(&two), ["done", "nothing-to-send"]);
    }
}
