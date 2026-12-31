//! Scrub.tla over actual writes to two Git repositories. Replay each prefix on a fresh copy, then let either a sync,
//! another scrub or a purge finish. The generated faults use the Host boundary, including a fetch or push that landed
//! before its reply was lost.

use super::*;
use crate::disturbed::Fault;
use register_core::sync::purge::Kind;

const SYNC: &[&str] = &["sync", "origin"];

/// Run normally to count the writes, then stop after each of them.
fn prefixes(two: &Two, one: &Fixture, args: &[&str], mut check: impl FnMut(usize)) {
    let saved = [
        (one.register(), one.dir.at("saved")),
        (two.remote.clone(), one.dir.at("saved.git")),
    ];
    for (from, to) in &saved {
        crate::copy(from, to);
    }
    let mut machine = two.machine(one);
    let ran = run_on(args, &mut machine);
    assert_eq!(ran.status, 0, "{ran:?}");
    let writes = machine.writes;
    assert!(writes > 1);
    drop(machine);
    for at in 1..=writes {
        for (from, to) in &saved {
            crate::copy(to, from);
        }
        let mut machine = two.machine(one);
        machine.at_write = Some((at, Fault::EndsAfter));
        let ran = run_on(args, &mut machine);
        assert!(!ran.err.contains(SECRET) && !ran.out.contains(SECRET));
        assert!(machine.writes >= at, "{at} of {writes}: {ran:?}");
        drop(machine);
        check(at);
    }
}

fn has_tombstone(one: &Fixture) -> bool {
    !one.ledger()
        .session(&key(KEY))
        .unwrap()
        .scrubbed()
        .is_empty()
}

fn resume(one: &Fixture, at: usize) {
    let args = if has_tombstone(one) && at.is_multiple_of(2) {
        SYNC
    } else {
        SCRUB
    };
    let ran = one.run(args);
    assert_eq!(ran.status, 0, "after write {at}: {ran:?}");
    assert!(note(one).is_none(), "a file after {at}: {ran:?}");
    assert!(!holds(one, SECRET), "the old transcript after {at}");
}

// REQ-PRIV-003, REQ-STORE-007
// REQ-SYNC-002, REQ-SYNC-007
// model: Scrub.NeverNowhere
#[test]
fn the_redacted_transcript_is_always_somewhere() {
    for consent in ["none", "all"] {
        let two = shared();
        let b = &two.b;
        b.ok(&["share", "origin", consent]);
        prefixes(&two, b, SCRUB, |at| {
            let known = b.refs().contains(&session_name(KEY));
            let there = two.session_on_remote(KEY).is_some();
            assert!(known || there, "lost the transcript after {at}");
            let written = has_tombstone(b);
            if written {
                assert!(
                    holds(b, CLEAN) || remotes::there(&two).iter().any(|s| s.contains(CLEAN)),
                    "lost the new snapshot after {at}"
                );
            }
            // After the note's removal the kill lost only the reply. Check the
            // finished scrub before a separate sync can fetch the session.
            if written && note(b).is_none() {
                assert!(!holds(b, SECRET), "the old transcript after {at}");
            } else {
                resume(b, at);
            }
            assert_eq!(holds(b, CLEAN), consent == "none", "after {at}");
            assert_eq!(b.refs().contains(&session_name(KEY)), consent == "none");
            assert_eq!(two.session_on_remote(KEY).is_some(), consent == "all");
            if consent == "all" {
                let texts = remotes::there(&two);
                assert!(
                    matches!(texts.as_slice(), [text] if text.contains(CLEAN) && !text.contains(SECRET)),
                    "wrong replacement on the remote after {at}"
                );
            }
        });

        // D86.5. A subsequent sync keeps the clean tree fetched to check for
        // old snapshots under the remote's ref, never as a local capture.
        let remote = two.session_on_remote(KEY);
        let ran = b.run(SYNC);
        assert_eq!(ran.status, 0, "{ran:?}");
        let receipt = b
            .kept()
            .into_iter()
            .find(|(name, _)| name == &session_name(KEY))
            .map(|(_, commit)| commit);
        assert_eq!(receipt, remote);
        assert_eq!(two.session_on_remote(KEY), remote);
        assert_eq!(b.refs().contains(&session_name(KEY)), consent == "none");
        assert!(note(b).is_none(), "{ran:?}");
        assert!(holds(b, CLEAN) && !holds(b, SECRET));
    }
}

// REQ-PRIV-003, REQ-STORE-007
// model: Scrub.FinishedHereIsGoneHere
#[test]
fn an_old_snapshot_is_gone_where_a_scrub_is_finished() {
    for args in [SCRUB, SYNC] {
        let two = shared();
        let old = two.session_on_remote(KEY).unwrap();
        if args == SYNC {
            scrub(&two.a, 0);
            // An earlier sender landed after the last look.
            git(&two.remote, &["update-ref", &session_name(KEY), &old]);
        }
        let mut saw_fetch = false;
        prefixes(&two, &two.a, args, |at| {
            if has_tombstone(&two.a) && holds(&two.a, SECRET) {
                assert!(
                    note(&two.a).is_some_and(|n| n.is_open_here()),
                    "no here after {at}"
                );
                saw_fetch |= args == SYNC
                    || two
                        .records_on_remote()
                        .iter()
                        .any(|path| path.starts_with("tombstones/"));
            }
            if args == SYNC {
                two.a.ok(SYNC);
                assert!(!holds(&two.a, SECRET));
            } else {
                resume(&two.a, at);
            }
            assert!(holds(&two.a, CLEAN));
            assert!(note(&two.a).is_none());
        });
        assert!(
            saw_fetch,
            "the test must reach the fetch of an old snapshot"
        );
    }
}

// REQ-PRIV-003, REQ-STORE-007
// model: Scrub.WhatStaysThereIsSaid
#[test]
fn an_old_snapshot_that_stays_on_a_remote_is_said() {
    let two = shared();
    let old = two.session_on_remote(KEY);
    let mut pending = false;
    let mut early = false;
    prefixes(&two, &two.a, SCRUB, |at| {
        let file = note(&two.a);
        if has_tombstone(&two.a) && two.session_on_remote(KEY) == old {
            let entry = file.unwrap();
            assert_eq!(entry.remotes()[0].remote.as_str(), "origin", "after {at}");
            pending = true;
        } else if !has_tombstone(&two.a) && file.is_some() {
            let ran = two.a.run(SYNC);
            assert_eq!(ran.status, 2, "after {at}: {ran:?}");
            assert!(ran.err.contains("scrub"), "{ran:?}");
            assert_eq!(note(&two.a), file);
            early = true;
        }
        resume(&two.a, at);
        assert_ne!(two.session_on_remote(KEY), old);
    });
    assert!(early && pending);
}

// REQ-PRIV-003, REQ-PRIV-002, REQ-STORE-007
// model: Scrub.APurgeStaysAPurge
#[test]
fn a_scrub_does_not_take_a_purge_over() {
    let two = shared();
    let a = &two.a;
    prefixes(&two, a, SCRUB, |at| {
        let mut purger = two.machine(a);
        purger.ends_after_writing = Some("/purging/");
        run_on(&["purge", KEY], &mut purger);
        drop(purger);
        let file = note(a);
        assert!(
            file.as_ref().is_some_and(|n| n.kind() == Kind::Purge),
            "after {at}"
        );
        let ran = a.run(SCRUB);
        assert_eq!(ran.status, 2, "after {at}: {ran:?}");
        assert_eq!(note(a), file);
        a.ok(SYNC);
        assert!(a.ledger().session(&key(KEY)).unwrap().purged());
        assert!(two.session_on_remote(KEY).is_none());
    });
}

// REQ-PRIV-003, REQ-PRIV-002
// model: Scrub.PurgedStaysAway
#[test]
fn a_scrub_brings_nothing_of_a_purged_session_back() {
    let two = shared();
    let a = &two.a;
    // Pause either push, and let another command take the lock and finish a purge in the gap.
    let saved = [
        (a.register(), a.dir.at("saved")),
        (two.remote.clone(), a.dir.at("saved.git")),
    ];
    for (from, to) in &saved {
        crate::copy(from, to);
    }
    for gap in 1..=2 {
        for (from, to) in &saved {
            crate::copy(to, from);
        }
        let mut machine = two.machine(a);
        let code = a.code.clone();
        let mut pushes = 0;
        machine.before_push = Some(Box::new(move || {
            pushes += 1;
            if pushes == gap {
                let result = run_on(&["purge", KEY], &mut Disturbed::new(&code));
                assert_eq!(result.status, 0, "{result:?}");
            }
        }));
        run_on(SCRUB, &mut machine);
        drop(machine);
        assert!(a.ledger().session(&key(KEY)).unwrap().purged());
        assert!(!holds(a, SECRET) && !holds(a, CLEAN));
        assert_eq!(a.run(SCRUB).status, 2);
        a.ok(SYNC);
        assert!(two.session_on_remote(KEY).is_none());
    }
}

// REQ-PRIV-003, REQ-SYNC-007
// model: Scrub.UsesOnlyCheckedContent
#[test]
fn a_missing_snapshot_is_checked_after_the_fetch() {
    for change in ["ref", "ledger"] {
        let two = shared();
        let b = &two.b;
        let old = two.session_on_remote(KEY).unwrap();
        let remote = two.remote.clone();
        let mut machine = two.machine(b);
        let mut seen = false;
        let code = two.a.code.clone();
        machine.before_git = Some(Box::new(move |args| {
            if args.contains(&"fetch") && args.contains(&old.as_str()) {
                seen = true;
            }
            if seen && args.contains(&"ls-remote") {
                seen = false;
                if change == "ref" {
                    git(&remote, &["update-ref", "-d", &session_name(KEY)]);
                } else {
                    let result = run_on(&["purge", KEY], &mut Disturbed::new(&code));
                    assert_eq!(result.status, 0, "{result:?}");
                    git(&remote, &["update-ref", &session_name(KEY), &old]);
                }
            }
        }));
        let ran = run_on(SCRUB, &mut machine);
        assert!(!ran.out.contains("changed"), "{ran:?}");
        assert!(!holds(b, CLEAN) && !holds(b, SECRET), "{change}");
        assert!(
            machine
                .git
                .iter()
                .filter(|cmd| cmd.contains(" ls-remote "))
                .count()
                >= 2
        );
        if change == "ledger" {
            assert_eq!(ran.status, 2, "{ran:?}");
        } else {
            assert!(two.session_on_remote(KEY).is_none());
        }
    }
}

// REQ-PRIV-003, REQ-STORE-007, REQ-SYNC-007
#[test]
fn a_killed_fetch_of_a_scrubbed_session_leaves_here_for_sync_and_repair() {
    for again in [SYNC, &["repair"][..]] {
        let two = shared();
        let old = two.session_on_remote(KEY).unwrap();
        scrub(&two.a, 0);
        let b = &two.b;
        b.ok(&["fetch", "origin"]);
        git(&two.remote, &["update-ref", &session_name(KEY), &old]);
        let mut machine = two.machine(b);
        let ran = run_on(&["transcript", KEY, "--fetch"], &mut machine);
        assert_eq!(ran.status, 2, "{ran:?}");
        let at = machine
            .git
            .iter()
            .position(|cmd| cmd.contains(" fetch ") && cmd.contains(&old))
            .unwrap();
        let mut killed = two.machine(b);
        killed.fault = Some((machine.of_git[at], Fault::EndsAfter));
        run_on(&["transcript", KEY, "--fetch"], &mut killed);
        drop(killed);
        assert!(holds(b, SECRET));
        assert!(note(b).is_some_and(|n| n.is_open_here()));
        b.ok(again);
        assert!(!holds(b, SECRET));
        assert!(note(b).is_none_or(|n| !n.is_open_here()));
    }
}
