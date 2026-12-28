//! A purge that comes in the middle of a `sync` of the same clone.

use register_host::{Host, Locked};

use super::*;
use crate::real;

// REQ-PRIV-002, REQ-SYNC-005: a purge takes away what the sync has made and not sent yet. The sync has then found that the
// register moved, and begins again: it never calls that a fault of gitregister or of the store, sends what is not purged, and
// brings nothing back.
#[test]
fn a_sync_goes_on_after_a_purge() {
    let two = Two::with_session("all", gits()[0].clone());
    two.a.did("codex:9", "quagga", 1, "HEAD");
    let saved = [
        (two.a.register(), two.a.dir.at("saved")),
        (two.remote.clone(), two.a.dir.at("saved.git")),
    ];
    for (from, to) in &saved {
        crate::copy(from, to);
    }
    let mut machine = Disturbed::new(&two.a.code);
    two.sync_on(&mut machine, &[], 0);
    let calls = machine.calls;
    drop(machine);
    let mut came_between = 0;
    // All of them take minutes, and neighbours differ little.
    for at in (1..=calls).step_by(6) {
        for (from, to) in &saved {
            crate::copy(to, from);
        }
        let (code, lock) = (two.a.code.clone(), two.a.layout().lock());
        let was_free = std::rc::Rc::new(std::cell::Cell::new(false));
        let seen = was_free.clone();
        let mut machine = Disturbed::new(&two.a.code);
        machine.before_call = Some((
            at,
            Box::new(move || {
                let mut other = real(&code);
                let is_free = other.try_lock(&lock) == Ok(Locked::Held);
                let _ = other.unlock(&lock);
                if is_free {
                    seen.set(true);
                    let ran = run_on(&["purge", SESSION], real(&code));
                    assert_eq!(ran.status, 0, "{}", ran.err);
                }
            }),
        ));
        let ran = run_on(&["sync", "origin"], &mut machine);
        drop(machine);
        if !was_free.get() {
            continue;
        }
        came_between += 1;
        assert_eq!(ran.status, 0, "{at}: {}", ran.err);
        assert!(!two.a.holds(MARKER) && !two.has_marker(), "{at}");
        assert!(two.session_on_remote("codex:9").is_some(), "{at}");
        assert!(two.a.holds("quagga"), "{at}");
    }
    assert!(came_between > 10, "{came_between}");
}

// REQ-SYNC-005: the session was purged before, so the ledger does not move when somebody purges it once more. What the sync has
// made for its push goes all the same, and by that alone it finds that the register was changed.
#[test]
fn what_was_made_for_a_push_can_go_without_a_change_of_the_ledger() {
    let two = Two::with_session("all", gits()[0].clone());
    two.purge(&two.a, 0);
    two.a.did("codex:9", "quagga", 1, "HEAD");
    let saved = [
        (two.a.register(), two.a.dir.at("saved")),
        (two.remote.clone(), two.a.dir.at("saved.git")),
    ];
    for (from, to) in &saved {
        crate::copy(from, to);
    }
    let mut machine = Disturbed::new(&two.a.code);
    two.sync_on(&mut machine, &[], 0);
    let calls: Vec<(String, usize)> = machine
        .git
        .iter()
        .cloned()
        .zip(machine.of_git.iter().copied())
        .collect();
    drop(machine);
    let made = calls
        .iter()
        .position(|(git, _)| git.contains("fast-import"))
        .unwrap();
    let pushed = calls
        .iter()
        .position(|(git, _)| git.contains(" push "))
        .unwrap();
    assert!(made < pushed);
    let head = git(two.a.store(), &["rev-parse", "refs/register/ledger"]);
    let mut went = 0;
    for (_, at) in &calls[made + 1..pushed] {
        for (from, to) in &saved {
            crate::copy(to, from);
        }
        let (code, lock) = (two.a.code.clone(), two.a.layout().lock());
        let was_free = std::rc::Rc::new(std::cell::Cell::new(false));
        let seen = was_free.clone();
        let mut machine = Disturbed::new(&two.a.code);
        machine.before_call = Some((
            *at,
            Box::new(move || {
                let mut other = real(&code);
                let is_free = other.try_lock(&lock) == Ok(Locked::Held);
                let _ = other.unlock(&lock);
                if is_free {
                    seen.set(true);
                    assert_eq!(run_on(&["purge", SESSION], real(&code)).status, 0);
                }
            }),
        ));
        let ran = run_on(&["sync", "origin"], &mut machine);
        drop(machine);
        went += usize::from(was_free.get());
        assert_eq!(ran.status, 0, "{at}: {}", ran.err);
        assert!(two.session_on_remote("codex:9").is_some(), "{at}");
        assert_eq!(
            git(two.a.store(), &["rev-parse", "refs/register/ledger"]),
            head
        );
    }
    assert!(went > 0);
}

// REQ-PRIV-002: a `sync` makes the tree for the remote in the store and pushes it later. A purge that ended before the tree is made
// has asked the store already, so nobody would ever find what is written then.
// model: Purge.PurgedStaysAway, Purge.FinishedHereIsGoneHere
#[test]
fn nothing_of_a_purged_session_is_made_for_a_push() {
    let two = Two::with_session("all", gits()[0].clone());
    two.a
        .did(SESSION, &format!("{MARKER} once more"), 3, "HEAD");
    let saved = [
        (two.a.register(), two.a.dir.at("saved")),
        (two.remote.clone(), two.a.dir.at("saved.git")),
    ];
    for (from, to) in &saved {
        crate::copy(from, to);
    }
    let mut machine = Disturbed::new(&two.a.code);
    two.sync_on(&mut machine, &[], 0);
    let locked = machine.locked;
    drop(machine);
    assert!(locked > 4, "{locked}");
    for number in 1..=locked {
        for (from, to) in &saved {
            crate::copy(to, from);
        }
        let mut machine = Disturbed::new(&two.a.code);
        let (code, mut requests) = (two.a.code.clone(), 0);
        machine.before_lock = Some(Box::new(move || {
            requests += 1;
            if requests == number {
                assert_eq!(run_on(&["purge", SESSION], real(&code)).status, 0);
            }
        }));
        let ran = run_on(&["sync", "origin"], &mut machine);
        drop(machine);
        assert_eq!(ran.status, 0, "{number}: {}", ran.err);
        assert!(!two.a.holds(MARKER) && !two.has_marker(), "{number}");
        assert_eq!(two.a.names("state/purging"), [""; 0], "{number}");
    }
}

// REQ-PRIV-002, REQ-STORE-007: a purge is killed between its file and its tombstone while a `sync` of the same clone is on its way to
// a remote that has nothing of the session yet. The `sync` sends the session there, because nobody says that it is purged. Whoever
// goes on looks up again which remotes may hold something.
// model: Purge.WhatStaysThereIsSaid
#[test]
fn a_purge_that_goes_on_looks_the_remotes_up_again() {
    for last in [&["fetch", "origin"][..], &["sync"], &["purge", SESSION]] {
        let two = Two::with_session("all", gits()[0].clone());
        let one = &two.a;
        let second = one.dir.at("second.git");
        git("/", &["init", "-q", "--bare", &second]);
        git(&one.code, &["remote", "add", "alpha", &second]);
        git(&one.code, &["push", "-q", "alpha", "main"]);
        one.ok(&["share", "alpha", "all"]);
        let code = one.code.clone();
        let mut machine = two.machine(one);
        let mut is_first = true;
        machine.before_lock = Some(Box::new(move || {
            if std::mem::take(&mut is_first) {
                let mut other = Disturbed::new(&code);
                // The file is the first write of all.
                other.at_write = Some((1, crate::disturbed::Fault::EndsAfter));
                run_on(&["purge", SESSION], &mut other);
            }
        }));
        assert_eq!(run_on(&["sync", "alpha"], &mut machine).status, 2);
        drop(machine);
        assert!(super::traces::has_session(&second), "nothing was sent");
        assert_eq!(one.waits(SESSION), [("origin".to_string(), None)]);
        assert!(one.is_open_here());

        // The person ordered the deletion before anybody knew of this remote, so it needs no consent there either.
        one.ok(&["share", "alpha", "none"]);
        assert_eq!(two.run(one, last).status, 0, "{last:?}");
        one.shows_purged();
        if last[0] == "fetch" {
            let all = ["alpha", "origin"].map(|remote| (remote.to_string(), None));
            assert_eq!(one.waits(SESSION), all);
            assert_eq!(two.run(one, &["sync"]).status, 0);
        }
        assert!(!super::traces::has_session(&second) && !two.has_marker());
        one.is_rid();
    }
}
