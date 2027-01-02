//! What a tombstone from somebody else takes away here.

mod drafts;

use super::traces::{has_session, sync_crossed_by_purge};
use super::*;
use crate::disturbed::Fault;

// REQ-PRIV-002, REQ-LEDGER-001: a `fetch` alone removes the content from the store, and not only the ref that leads to it. It
// does not finish anything on the remote.
#[test]
fn a_fetch_removes_the_content_too() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        two.purge(&two.a, 0);
        assert!(two.b.holds(MARKER));
        let there = two.refs();
        let ran = two.run(&two.b, &["fetch", "origin"]);
        assert_eq!(ran.status, 0, "{}", ran.err);
        assert!(!two.b.holds(MARKER) && two.b.holds("codex:7"));
        two.b.shows_purged();
        assert_eq!(two.refs(), there);
    }
}

// REQ-PRIV-002, REQ-STORE-007: a fetch that was killed after the refs were gone is finished by the next one.
#[test]
fn a_fetch_that_ends_before_the_objects_go_is_completed() {
    let two = Two::with_session("all", gits()[0].clone());
    two.purge(&two.a, 0);
    let register = two.b.register();
    let saved = two.b.dir.at("saved");
    crate::copy(&register, &saved);
    let mut machine = Disturbed::new(&two.b.code);
    assert_eq!(run_on(&["fetch", "origin"], &mut machine).status, 0);
    let (calls, changes) = (machine.calls, machine.changes.clone());
    drop(machine);
    assert!(!changes.is_empty());
    let mut was_left = 0;
    let first = changes[0];
    let mut all: Vec<usize> = changes.into_iter().chain([calls]).collect();
    // The calls about a state file come between.
    all.extend((first..calls).step_by(3));
    for at in all {
        crate::copy(&saved, &register);
        let mut machine = Disturbed::new(&two.b.code);
        machine.fault = Some((at, crate::disturbed::Fault::EndsAfter));
        let first = run_on(&["fetch", "origin"], &mut machine);
        drop(machine);
        // Nobody is told that it is done when it is not.
        assert!(first.status != 0 || !two.b.holds(MARKER), "{at}");
        let has_no_ref = !two.b.refs().contains(&crate::sync::session_name(SESSION));
        was_left += usize::from(has_no_ref && two.b.holds(MARKER));
        let ran = two.b.run(&["fetch", "origin"]);
        assert_eq!(ran.status, 0, "{at}: {}", ran.err);
        assert!(!two.b.holds(MARKER), "{at}");
        let id = key(SESSION).id().as_str().to_string();
        for state in ["captured", "facts", "sessions", "purging"] {
            let names = two.b.names(&format!("state/{state}"));
            assert!(!names.contains(&id), "{at}: {state}");
        }
    }
    assert!(was_left > 0);
}

/// Runs a `fetch` and says how often it wrote a file of a deletion.
fn files_written(two: &Two, one: &Fixture) -> usize {
    files_written_by(two, one, "origin")
}

fn files_written_by(two: &Two, one: &Fixture, remote: &str) -> usize {
    let mut machine = two.machine(one);
    let count = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = count.clone();
    machine.before_write = Some(Box::new(move |path| {
        seen.set(seen.get() + usize::from(path.contains("/state/purging/")));
    }));
    assert_eq!(run_on(&["fetch", remote], &mut machine).status, 0);
    drop(machine);
    count.get()
}

// REQ-PRIV-002, REQ-NFR-004: a clone that has nothing of a purged session writes no file for it: not for every purge there ever was. One
// thing of the session is enough, and also when only the remote still has a transcript.
// model: Purge.OwedIsRemembered
#[test]
fn a_clone_with_nothing_of_the_session_writes_no_file() {
    let start = || {
        let two = Two::sharing("all", gits()[0].clone());
        two.a.did(SESSION, MARKER, 1, "HEAD");
        two.sync(&two.a, &[], 0);
        two
    };
    let two = start();
    two.purge(&two.a, 0);
    assert_eq!(files_written(&two, &two.b), 0);
    two.b.shows_purged();
    assert_eq!(files_written(&two, &two.b), 0);

    // What was worked out of its transcript is something.
    let two = start();
    two.purge(&two.a, 0);
    super::failed::noted_facts(&two.b);
    assert!(files_written(&two, &two.b) > 0);
    assert_eq!(two.b.names("state/facts"), [""; 0]);
    assert_eq!(two.b.names("state/purging"), [""; 0]);

    // The remote still has the transcript: its deletion was refused.
    let two = start();
    two.hook(
        "update",
        "case \"$1\" in refs/register/sessions/*) exit 1;; esac",
    );
    two.purge(&two.a, 2);
    assert!(files_written(&two, &two.b) > 0);
    assert_eq!(two.b.waits(SESSION), [("origin".to_string(), None)]);
    fs::remove_file(format!("{}/hooks/update", two.remote)).unwrap();
    assert_eq!(two.run(&two.b, &["sync"]).status, 0);
    assert!(!two.has_marker());
    assert_eq!(two.b.names("state/purging"), [""; 0]);
}

// REQ-PRIV-002, REQ-STORE-007: a writer was killed in this clone, and what it left of the session is all that is here: a
// temporary ref, or the ref of the session without an entry in the ledger. The tombstone takes the objects too, and the file
// comes before.
// model: Purge.FinishedHereIsGoneHere, Purge.OwedIsRemembered
#[test]
fn what_a_killed_writer_left_alone_is_something() {
    let id = key(SESSION).id().as_str().to_string();
    let own = crate::sync::session_name(SESSION);
    let draft = format!("refs/register/tmp/1766430000000000000-2-3/{id}");
    for name in [&draft, &own] {
        let two = Two::sharing("all", gits()[0].clone());
        let (one, other) = (&two.a, &two.b);
        // A clone with a ledger, so that the tombstone arrives like any record.
        other.did("codex:7", "stays", 1, "HEAD");
        let before = git(other.store(), &["rev-parse", "refs/register/ledger"]);
        other.did(SESSION, MARKER, 1, "HEAD");
        let commit = git(other.store(), &["rev-parse", &own]);
        git(other.store(), &["update-ref", "-d", &own]);
        git(
            other.store(),
            &["update-ref", "refs/register/ledger", before.trim()],
        );
        git(other.store(), &["update-ref", name, commit.trim()]);
        for state in ["captured", "facts", "sessions"] {
            let _ = fs::remove_file(format!("{}/state/{state}/{id}", other.register()));
        }
        one.did(SESSION, &format!("{MARKER} of a"), 1, "HEAD");
        two.sync(one, &[], 0);
        two.purge(one, 0);
        assert!(other.holds(MARKER));
        assert!(files_written(&two, other) > 0, "{name}");
        assert!(!other.holds(MARKER), "{name}");
        assert_eq!(other.names("state/purging"), [""; 0]);
        other.shows_purged();
    }
}

/// Two clones that both know a second remote. The first one purged the session, which that remote never had, and then the other
/// one, which has not learned of it, shared the session there.
fn shared_after_the_purge(has_consent: bool) -> (Two, String) {
    shared_after_a_purge(has_consent, true)
}

/// The same after a purge that `origin` refused, so that the first clone still has its file.
fn shared_after_a_purge(has_consent: bool, is_finished: bool) -> (Two, String) {
    let two = Two::sharing("all", gits()[0].clone());
    let (one, other) = (&two.a, &two.b);
    let second = one.dir.at("second.git");
    git("/", &["init", "-q", "--bare", &second]);
    for clone in [one, other] {
        git(&clone.code, &["remote", "add", "alpha", &second]);
    }
    git(&one.code, &["push", "-q", "alpha", "main"]);
    let level = if has_consent { "all" } else { "none" };
    one.ok(&["share", "alpha", level]);
    one.did(SESSION, MARKER, 1, "HEAD");
    two.sync(one, &[], 0);
    if is_finished {
        two.purge(one, 0);
        assert_eq!(one.names("state/purging"), [""; 0]);
    } else {
        let hook = "case \"$1\" in refs/register/sessions/*) exit 1;; esac";
        two.hook("update", hook);
        two.purge(one, 2);
        assert_eq!(one.waits(SESSION).len(), 1);
    }

    git(&other.code, &["fetch", "-q", "alpha"]);
    other.did(SESSION, MARKER, 2, "HEAD");
    other.ok(&["share", "alpha", "all"]);
    assert_eq!(two.run(other, &["sync", "alpha"]).status, 0);
    assert!(has_session(&second));
    (two, second)
}

// REQ-PRIV-002, REQ-SYNC-006: a remote had nothing of the session when it was purged here, so no tombstone went there. Then a clone
// that has not learned of the purge shares the session with it. The records of it come back with the next merge, and the clone
// remembers that remote, and no other one. Nobody ordered that deletion, so it needs a consent or a person.
// model: Purge.KnownThereIsSaid, Purge.WhatStaysThereIsSaid
#[test]
fn records_that_come_back_name_their_remote() {
    for has_consent in [true, false] {
        let (two, second) = shared_after_the_purge(has_consent);
        let (one, other) = (&two.a, &two.b);
        assert!(files_written_by(&two, one, "alpha") > 0);
        let names = |one: &Fixture| one.waits(SESSION).into_iter().map(|(name, _)| name);
        assert_eq!(names(one).collect::<Vec<_>>(), ["alpha"]);
        assert!(!one.holds(MARKER) && !one.is_open_here());
        assert!(one.ok(&["status"]).contains("deletion"));
        // Nothing new comes with the next one.
        assert_eq!(files_written_by(&two, one, "alpha"), 0);

        let ran = two.run(one, &["sync", "alpha"]);
        if has_consent {
            assert_eq!(ran.status, 0, "{}", ran.err);
        } else {
            assert_eq!(ran.status, 2);
            assert!(ran.err.contains("'gitregister purge codex:1'"), "{ran:?}");
            assert!(has_session(&second));
            two.purge(one, 0);
        }
        assert!(!has_session(&second));
        assert_eq!(one.names("state/purging"), [""; 0]);
        // The other clone learns of it from there.
        assert_eq!(two.run(other, &["fetch", "alpha"]).status, 0);
        assert!(!other.holds(MARKER));
    }
}

// REQ-PRIV-002: a person ordered the deletion in this clone and it is not finished. The remote that comes to the file then is
// ordered as well, so the next `sync` deletes the session there without a consent.
// model: Purge.WhatStaysThereIsSaid, Purge.NothingUnasked
#[test]
fn a_remote_that_comes_to_an_ordered_file_is_ordered() {
    let (two, second) = shared_after_a_purge(false, false);
    let one = &two.a;
    assert_eq!(two.run(one, &["fetch", "alpha"]).status, 0);
    let Ok(Parsed::Known(purging)) = Purging::parse(&fs::read(one.note(SESSION)).unwrap()) else {
        panic!("it cannot be read");
    };
    let ordered = purging.remotes().iter();
    let ordered: Vec<_> = ordered
        .map(|one| (one.remote.as_str(), one.is_ordered))
        .collect();
    assert_eq!(ordered, [("alpha", true), ("origin", true)]);
    let ran = two.run(one, &["sync", "alpha"]);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert!(!has_session(&second));
    let waits = one.waits(SESSION).into_iter().map(|(name, _)| name);
    assert_eq!(waits.collect::<Vec<_>>(), ["origin"]);
}

/// Makes a second remote that both clones know and that one of them shares with.
fn second_remote(two: &Two, sharing: &Fixture, others: &[&Fixture]) -> String {
    let second = two.a.dir.at("second.git");
    git("/", &["init", "-q", "--bare", &second]);
    for clone in others.iter().copied().chain([sharing]) {
        git(&clone.code, &["remote", "add", "alpha", &second]);
    }
    git(&sharing.code, &["push", "-q", "alpha", "main"]);
    git(&sharing.code, &["fetch", "-q", "alpha"]);
    sharing.ok(&["share", "alpha", "all"]);
    second
}

// REQ-PRIV-002, DECISIONS D75 and D77: what the store has as the ledger of the remote cannot be read, so nobody knows which
// records are new. Each of the session counts as one, and the remote comes to the file.
// model: Purge.WhatStaysThereIsSaid
#[test]
fn records_beside_a_copy_that_cannot_be_read_count_as_new() {
    let two = Two::sharing("all", gits()[0].clone());
    let (one, other) = (&two.a, &two.b);
    let second = second_remote(&two, other, &[one]);
    other.did("codex:7", "stays", 1, "HEAD");
    assert_eq!(two.run(other, &["sync", "alpha"]).status, 0);
    assert_eq!(two.run(one, &["fetch", "alpha"]).status, 0);
    one.did(SESSION, MARKER, 1, "HEAD");
    two.sync(one, &[], 0);
    two.purge(one, 0);
    // The other clone has not learned of the purge.
    other.did(SESSION, MARKER, 2, "HEAD");
    assert_eq!(two.run(other, &["sync", "alpha"]).status, 0);
    let files = [crate::plant::file("no", "ledger")];
    let damaged = crate::plant::commit(&one.store(), &files);
    let copy = "refs/register/remotes/alpha/ledger";
    git(one.store(), &["update-ref", copy, damaged.as_str()]);
    let ran = two.run(one, &["fetch", "alpha"]);
    assert_eq!(ran.status, 0, "{}", ran.err);
    let waits = one.waits(SESSION).into_iter().map(|(name, _)| name);
    assert_eq!(waits.collect::<Vec<_>>(), ["alpha"]);
    two.purge(one, 0);
    assert!(!has_session(&second));
}

// REQ-PRIV-002, REQ-NFR-007: the same over a file that cannot be read. A damaged one is written anew with every remote that may hold
// something, because nobody knows what it said; at one of a newer version nothing is merged.
#[test]
fn records_that_come_back_over_a_file_that_cannot_be_read() {
    let (two, second) = shared_after_the_purge(false);
    let one = &two.a;
    let refs = one.refs();
    let newer = br#"{"t":"purging","v":9}"#;
    crate::write(&one.note(SESSION), newer);
    let ran = two.run(one, &["fetch", "alpha"]);
    assert_eq!(ran.status, 2);
    assert!(ran.err.contains("newer gitregister"), "{}", ran.err);
    assert_eq!(fs::read(one.note(SESSION)).unwrap(), newer);
    assert_eq!(one.refs(), refs);

    crate::write(&one.note(SESSION), b"{");
    let ran = two.run(one, &["fetch", "alpha"]);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert!(ran.err.contains("written anew"), "{ran:?}");
    let waits = one.waits(SESSION).into_iter().map(|(name, _)| name);
    assert_eq!(waits.collect::<Vec<_>>(), ["alpha", "origin"]);
    two.purge(one, 0);
    assert!(!has_session(&second));
    assert_eq!(one.names("state/purging"), [""; 0]);
}

// REQ-PRIV-002: the same when the clone itself brought the records there. The purge found no remote to go to, because the ledger
// was still on its way to one that had none. What the push put there is merged like everything else, with the file first.
// model: Purge.KnownThereIsSaid
#[test]
fn records_that_the_own_sync_brought_name_their_remote() {
    for is_withdrawn in [false, true] {
        let two = Two::sharing("ledger", gits()[0].clone());
        let one = &two.a;
        one.did(SESSION, MARKER, 1, "HEAD");
        let mut machine = two.machine(one);
        let ran = sync_crossed_by_purge(&two, one, &mut machine, is_withdrawn);
        drop(machine);
        if is_withdrawn {
            assert_eq!(two.tombstones(), [""; 0]);
            assert_eq!(
                one.waits(SESSION),
                [("origin".to_string(), None)],
                "{ran:?}"
            );
            two.purge(one, 0);
        } else {
            assert_eq!(ran.status, 0, "{}", ran.err);
        }
        assert_eq!(two.tombstones().len(), 1);
        assert!(!one.holds(MARKER));
        assert_eq!(one.names("state/purging"), [""; 0]);
    }
}

// REQ-PRIV-002: a remote that was given up has the records for ever. It is named again only when it has new ones: when the
// session was shared there once more, and not at every merge that brings something else.
#[test]
fn what_was_given_up_comes_back_only_with_new_records() {
    let (two, second) = shared_after_the_purge(false);
    let (one, other) = (&two.a, &two.b);
    one.ok(&["fetch", "alpha"]);
    two.run(one, &["purge", SESSION, "--give-up", "alpha"]);
    assert_eq!(one.names("state/purging"), [""; 0]);
    assert!(has_session(&second));

    other.did("codex:9", "quagga", 1, "HEAD");
    assert_eq!(two.run(other, &["sync", "alpha"]).status, 0);
    let ledger = "refs/register/remotes/alpha/ledger";
    let before = git(one.store(), &["rev-parse", ledger]);
    one.ok(&["fetch", "alpha"]);
    assert_ne!(git(one.store(), &["rev-parse", ledger]), before);
    assert_eq!(one.names("state/purging"), [""; 0]);

    other.did(SESSION, MARKER, 3, "HEAD");
    assert_eq!(two.run(other, &["sync", "alpha"]).status, 0);
    one.ok(&["fetch", "alpha"]);
    let waits = one.waits(SESSION).into_iter().map(|(name, _)| name);
    assert_eq!(waits.collect::<Vec<_>>(), ["alpha"]);
}

/// A clone purged a session and is done at the remote. Then the remote lost its register, and another clone, which has not learned
/// of the purge, began it again with what it has.
fn begun_again_after_the_purge(has_consent: bool) -> Two {
    let two = Two::sharing("all", gits()[0].clone());
    let (one, other) = (&two.a, &two.b);
    one.did(SESSION, MARKER, 1, "HEAD");
    two.sync(one, &[], 0);
    other.did(SESSION, MARKER, 2, "HEAD");
    two.sync(other, &[], 0);
    two.purge(one, 0);
    assert_eq!(two.tombstones().len(), 1);
    assert_eq!(one.names("state/purging"), [""; 0]);

    crate::sync::history::mirror(&two);
    two.sync(other, &["--accept"], 0);
    assert!(has_session(&two.remote) && two.tombstones().is_empty());
    if !has_consent {
        one.ok(&["share", "origin", "none"]);
    }
    two
}

// REQ-PRIV-002, REQ-LEDGER-005: a history that is taken as a new start has only new records, whatever the store knew of the remote
// before the loss: the session is back there.
// model: Purge.KnownThereIsSaid
#[test]
fn records_of_an_accepted_history_name_their_remote() {
    for has_consent in [false, true] {
        let two = begun_again_after_the_purge(has_consent);
        let one = &two.a;
        let ran = two.run(one, &["sync", "origin", "--accept"]);
        if !has_consent {
            assert!(has_session(&two.remote));
            let waits = one.waits(SESSION).into_iter().map(|(name, _)| name);
            assert_eq!(waits.collect::<Vec<_>>(), ["origin"], "{ran:?}");
            assert_eq!(ran.status, 2);
            assert!(ran.err.contains("'gitregister purge codex:1'"), "{ran:?}");
            two.purge(one, 0);
        } else {
            assert_eq!(ran.status, 0, "{ran:?}");
        }
        assert!(!has_session(&two.remote) && !one.holds(MARKER));
        assert_eq!(two.tombstones().len(), 1);
        assert_eq!(one.names("state/purging"), [""; 0]);
    }
}

// REQ-PRIV-002, REQ-STORE-007: the same with a kill at each write. As soon as the store has the new history, the file names the
// remote, or the session is gone there.
// model: Purge.KnownThereIsSaid
#[test]
fn an_accepted_history_that_is_cut_short_names_its_remote() {
    let two = begun_again_after_the_purge(true);
    let one = &two.a;
    let places = [&one.code, &two.remote].map(|place| place.clone());
    let saved = [one.dir.at("saved"), one.dir.at("saved.git")];
    for (place, saved) in places.iter().zip(&saved) {
        crate::copy(place, saved);
    }
    let mut taken = 0;
    for write in 1.. {
        let mut machine = two.machine(one);
        machine.at_write = Some((write, Fault::EndsAfter));
        run_on(&["sync", "origin", "--accept"], &mut machine);
        let is_over = machine.writes < write;
        drop(machine);
        let kept = "refs/register/remotes/origin/ledger";
        let kept = git(one.store(), &["rev-parse", "--verify", "-q", kept]);
        let there = git(&two.remote, &["rev-parse", "refs/register/ledger"]);
        if kept == there && has_session(&two.remote) {
            taken += 1;
            let waits = one.waits(SESSION).into_iter().map(|(name, _)| name);
            assert_eq!(waits.collect::<Vec<_>>(), ["origin"], "{write}");
        }
        if is_over {
            break;
        }
        for (place, saved) in places.iter().zip(&saved) {
            crate::copy(saved, place);
        }
    }
    assert!(taken > 2, "{taken}");
}
