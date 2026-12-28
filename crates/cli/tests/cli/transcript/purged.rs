//! A purge and a transcript that is asked for (ARCHITECTURE sections 5.5 and 5.6): nothing of a purged session comes in, also when
//! the purge runs while the command is on its way, and what came before goes with the tombstone.

use std::cell::Cell;
use std::rc::Rc;

use register_core::sync::Parsed;
use register_core::sync::purge::Purging;

use super::served::*;
use super::world::*;
use crate::disturbed::{Disturbed, Fault};
use crate::processes::gits;
use crate::recorded::{key, tombstone};
use crate::sync::Two;
use crate::{Fixture, Ran, run_on};

/// Runs a purge in a clone that cannot reach a remote, so that the transcript stays there.
fn purges_here_alone(code: &str) {
    let mut machine = Disturbed::new(code);
    machine.refuses = Some("ls-remote");
    run_on(&["purge", SESSION], &mut machine);
}

// REQ-PRIV-002, REQ-SYNC-007: the ledger says that the session is purged, so no remote is asked.
#[test]
fn a_purged_session_is_not_asked_for() {
    for git_program in gits() {
        let two = shared(git_program);
        two.b.add(vec![tombstone(SESSION, None)]);
        for arguments in [&READ[..], &FETCH] {
            let (ran, commands) = asked(&two, &two.b, arguments);
            assert_eq!((ran.status, ran.out.as_str()), (2, ""));
            assert!(ran.err.contains("was purged at"), "{}", ran.err);
            assert!(!went_out(&two, &commands), "{commands:#?}");
        }
        assert!(!holds(&two.b, MARKER));
    }
}

// REQ-PRIV-003, REQ-NFR-007, REQ-SYNC-007: the same for a session of which every state was scrubbed, for a state that was scrubbed,
// and for one of which only a newer version recorded something.
#[test]
fn what_the_ledger_answers_needs_no_remote() {
    let gone = |two: &crate::sync::Two| {
        let old = two.b.snapshots(SESSION)[0].clone();
        two.b.add(vec![tombstone(SESSION, Some(&old))]);
        old
    };
    let two = plain();
    let id = gone(&two);
    let newer = plain();
    let directory = format!("sessions/{}", key("codex:7").id().as_str());
    let record = "{\"session\":\"codex:7\",\"t\":\"session\",\"v\":2}";
    newer.b.plant(&[(&directory, record)]);
    for (two, arguments, says) in [
        (&two, vec!["transcript", SESSION, "--fetch"], "was scrubbed"),
        (
            &two,
            vec!["transcript", SESSION, "--fetch", "--snapshot", id.as_str()],
            "was scrubbed",
        ),
        (
            &newer,
            vec!["transcript", "codex:7", "--fetch"],
            "a newer gitregister",
        ),
    ] {
        let (ran, commands) = asked(two, &two.b, &arguments);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""));
        assert!(ran.err.contains(says), "{says}: {}", ran.err);
        assert!(!went_out(two, &commands), "{commands:#?}");
    }
}

// REQ-PRIV-002: the clone that captured the session purges it. The tombstone takes away what the other one fetched, before that
// command ends.
#[test]
fn a_fetched_transcript_goes_with_the_tombstone() {
    for git_program in gits() {
        for command in [
            &["sync"][..],
            &["fetch"],
            &["transcript", "codex:3", "--fetch"],
        ] {
            let two = shared(git_program.clone());
            two.a.did("codex:3", "another one", 1, "HEAD");
            two.sync(&two.a, &[], 0);
            assert_eq!(two.run(&two.b, &["fetch"]).status, 0);
            prints(&two, &two.b, &FETCH);
            assert!(holds(&two.b, MARKER));
            assert_eq!(two.run(&two.a, &["purge", SESSION]).status, 0);
            let ran = two.run(&two.b, command);
            assert_eq!(ran.status, 0, "{command:?}: {}", ran.err);
            assert!(!holds(&two.b, MARKER), "{command:?}");
            assert!(refs_of(&two.b, SESSION).is_empty());
            let (ran, commands) = asked(&two, &two.b, &FETCH);
            assert!(ran.err.contains("was purged at") && ran.status == 2);
            assert!(!went_out(&two, &commands));
        }
    }
}

// REQ-PRIV-002: a purge in the same clone at each request of the command for the lock, the last of which is between its look and its
// fetch. The remote has the transcript all the time. The command asks for the tombstone in the hold in which it would write, and
// before that: with it, nothing is fetched at all, so no kill can leave anything.
// model: Purge.PurgedStaysAway
#[test]
fn a_purge_between_the_look_and_the_fetch_holds() {
    for git_program in gits() {
        let two = shared(git_program);
        let saved = two.b.dir.at("saved");
        crate::copy(&two.b.register(), &saved);
        let mut machine = two.machine(&two.b);
        assert_eq!(run_on(&FETCH, &mut machine).status, 0);
        let requests = machine.locked;
        drop(machine);
        assert!(requests >= 1);
        for number in 1..=requests {
            crate::copy(&saved, &two.b.register());
            let code = two.b.code.clone();
            let mut machine = at_request(&two, &two.b, number, move || purges_here_alone(&code));
            let ran = run_on(&FETCH, &mut machine);
            assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{number}");
            assert!(ran.err.contains("was purged at"), "{number}: {}", ran.err);
            // A fetch of the session names the commit.
            let commit = two.session_on_remote(SESSION).unwrap();
            let is_fetch = |one: &&String| one.contains(" fetch ") && one.contains(&commit);
            assert_eq!(machine.git.iter().filter(is_fetch).count(), 0, "{number}");
            drop(machine);
            assert!(!holds(&two.b, MARKER), "{number}");
            assert!(refs_of(&two.b, SESSION).is_empty(), "{number}");
        }
    }
}

// REQ-PRIV-002, REQ-STORE-007: the command is killed at any of its writes, and the session is purged then. The purge, which has no file
// of an earlier one, takes everything away.
// model: Purge.PurgedStaysAway
#[test]
fn a_purge_after_a_fetch_that_was_killed_leaves_nothing() {
    let two = plain();
    let saved = two.b.dir.at("saved");
    crate::copy(&two.b.register(), &saved);
    let mut was_left = 0;
    let mut is_through = false;
    for write in 1..60 {
        crate::copy(&saved, &two.b.register());
        let mut machine = two.machine(&two.b);
        machine.at_write = Some((write, Fault::EndsAfter));
        let ran = run_on(&FETCH, &mut machine);
        drop(machine);
        if ran.status == 0 {
            assert!(write > 2, "{write}");
            is_through = true;
            break;
        }
        was_left += usize::from(holds(&two.b, MARKER));
        purges_here_alone(&two.b.code);
        assert!(!holds(&two.b, MARKER), "{write}");
        assert!(refs_of(&two.b, SESSION).is_empty(), "{write}");
    }
    assert!(is_through && was_left > 0);
}

// REQ-SYNC-007, REQ-STORE-007: a fetch that was killed is made again by the next one.
#[test]
fn a_fetch_that_was_killed_is_made_again() {
    let two = plain();
    let expected = two.a.ok(&READ);
    let saved = two.b.dir.at("saved");
    crate::copy(&two.b.register(), &saved);
    let mut machine = two.machine(&two.b);
    assert_eq!(run_on(&FETCH, &mut machine).status, 0);
    let calls = machine.calls;
    drop(machine);
    assert!(calls > 20, "{calls}");
    for at in (1..=calls).step_by(3) {
        crate::copy(&saved, &two.b.register());
        let mut machine = two.machine(&two.b);
        machine.fault = Some((at, Fault::EndsAfter));
        run_on(&FETCH, &mut machine);
        drop(machine);
        assert_eq!(prints(&two, &two.b, &FETCH), expected, "{at}");
        assert_eq!(refs_of(&two.b, SESSION), [kept_as("origin", SESSION)]);
    }
}

/// The second clone knows of the current state and has nothing of it, and the remote has it. One try has a look, a fetch and a
/// second look then.
fn asked_of(git_program: std::path::PathBuf, protocol: usize) -> (Served, String) {
    let served = Served::new(git_program);
    served.remote.has(Some(NEW), &[Add::Entry]);
    served.fetches();
    served.speaks(protocol);
    let saved = served.saves("saved");
    (served, saved)
}

/// Nothing of the session came in.
#[track_caller]
fn has_nothing(served: &Served, told: &str) {
    let all = served.objects(&[OLD, NEW, FOREIGN, CHILD]);
    assert!(all.is_disjoint(&served.stored()), "{told}");
    assert!(refs_of(&served.two.b, SESSION).is_empty(), "{told}");
    assert_eq!(served.left(), [].into(), "{told}");
}

// REQ-PRIV-002, REQ-SYNC-007, DECISIONS D93: the ref of the session is deleted on the remote after the look, before the fetch or
// behind it: with a tombstone, or without one, as after a purge that could not sign. With protocol 2 the remote sends the commit
// all the same.
// model: OnDemand.WhatIsKeptWasStillThere
#[test]
fn a_ref_that_goes_away_after_the_look_brings_nothing() {
    for git_program in gits() {
        for protocol in [0, 2] {
            let (served, saved) = asked_of(git_program.clone(), protocol);
            for (at, adds) in [
                (1, vec![]),
                (2, vec![]),
                (1, vec![Add::Purge]),
                (2, vec![Add::Purge]),
            ] {
                let told = format!("protocol {protocol}, at {at}, {adds:?}");
                served.restores(&saved);
                served.remote.has(Some(NEW), &[Add::Entry]);
                let mut steps = vec![Step::default(); 3];
                steps[at] = Step {
                    to: Some(None),
                    adds: adds.clone(),
                    ..Step::default()
                };
                let run = served.runs(vec![Add::Entry], steps, None);
                assert_eq!((run.ran.status, run.ran.out.as_str()), (2, ""), "{told}");
                let says = match adds.is_empty() {
                    true => "origin: no such ref",
                    false => "was purged at",
                };
                assert!(run.ran.err.contains(says), "{told}: {}", run.ran.err);
                has_nothing(&served, &told);
                // The commit came where the remote gives it.
                let has_come = at == 2 || protocol == 2;
                let packs = usize::from(has_come) + usize::from(!adds.is_empty());
                assert_eq!(run.packs, packs, "{told}");
            }
        }
    }
}

// REQ-PRIV-002, REQ-SYNC-007, DECISIONS D93: another clone purges the session while the command is on its way: its tombstone is there
// and the ref not deleted yet; both are done; both are done and an older clone has put the ref back. It counts when it was there at
// the command's last look. One that comes later is taken by the next `fetch`.
// model: OnDemand.NothingPurgedIsKept
#[test]
fn a_purge_between_any_two_connections_is_seen() {
    for git_program in gits() {
        for protocol in [0, 2] {
            let (served, saved) = asked_of(git_program.clone(), protocol);
            let text = served.two.a.ok(&READ);
            for (to, then) in [
                (None, None),
                (Some(None), None),
                (Some(None), Some(Some(NEW))),
            ] {
                for at in 0..=3 {
                    let told = format!("protocol {protocol}, at {at}, {to:?}, {then:?}");
                    served.restores(&saved);
                    served.remote.has(Some(NEW), &[Add::Entry]);
                    let mut steps = vec![Step::default(); 5];
                    steps[at] = Step {
                        to,
                        adds: vec![Add::Purge],
                        ..Step::default()
                    };
                    steps[at + 1].to = then;
                    let run = served.runs(vec![Add::Entry], steps, None);
                    if at < 3 {
                        assert_eq!((run.ran.status, run.ran.out.as_str()), (2, ""), "{told}");
                        // With protocol 0 the remote refuses what no ref has. After a fetch that failed the ref is asked for and
                        // not the ledger, and it is back.
                        let says = match (protocol, at, then) {
                            (0, 1, Some(_)) => "origin: incomplete: Git could not fetch",
                            _ => "was purged at",
                        };
                        assert!(run.ran.err.contains(says), "{told}: {}", run.ran.err);
                        if (to, at) == (None, 2) {
                            // The look, the fetch, the look and its ledger. That is the answer, and nobody is asked once more.
                            assert_eq!(run.connections, 4, "{told}");
                        }
                        has_nothing(&served, &told);
                        continue;
                    }
                    // Nobody was asked any more.
                    assert_eq!((run.ran.status, &run.ran.out), (0, &text), "{told}");
                    assert_eq!((run.connections, served.kept()), (3, Some(NEW)), "{told}");
                    served
                        .remote
                        .has(to.unwrap_or(Some(NEW)), &[Add::Entry, Add::Purge]);
                    served.fetches();
                    has_nothing(&served, &told);
                }
            }
        }
    }
}

/// A session that the second clone has never heard of.
const UNKNOWN: &str = "codex:9";

/// The first clone shares it and purges it, while the second one is away. The remote can refuse to delete the transcript.
fn unknown_and_purged(git_program: std::path::PathBuf, is_refused: bool) -> Two {
    let two = shared(git_program);
    two.a.did(UNKNOWN, "quagga", 1, "HEAD");
    two.sync(&two.a, &[], 0);
    if is_refused {
        two.hook(
            "update",
            "case \"$1\" in refs/register/sessions/*) exit 1;; esac",
        );
    }
    let ran = two.run(&two.a, &["purge", UNKNOWN]);
    assert_eq!(ran.status, if is_refused { 2 } else { 0 }, "{}", ran.err);
    assert_eq!(two.session_on_remote(UNKNOWN).is_some(), is_refused);
    two
}

/// Runs a command in the second clone, and says how often it wrote the file of a deletion.
fn files_written(two: &Two, arguments: &[&str]) -> (Ran, usize) {
    let mut machine = two.machine(&two.b);
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    machine.before_write = Some(Box::new(move |path| {
        seen.set(seen.get() + usize::from(path.contains("/state/purging/")));
    }));
    let ran = run_on(arguments, &mut machine);
    drop(machine);
    (ran, count.get())
}

/// The remotes at which a deletion of the session waits, when it is finished in this clone.
fn waits_at(of: &Fixture, session: &str) -> Vec<String> {
    let id = key(session).id().as_str().to_string();
    let path = format!("{}/state/purging/{id}", of.register());
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let Ok(Parsed::Known(purging)) = Purging::parse(&bytes) else {
        panic!("it cannot be read");
    };
    assert!(!purging.is_open_here());
    let remotes = purging.remotes().iter();
    remotes.map(|one| one.remote.as_str().to_string()).collect()
}

// REQ-PRIV-002, REQ-SYNC-007, ARCHITECTURE section 5.6: the ledger that comes with a transcript has the tombstone of a session that this
// clone knows nothing of and that nobody asked the remote about. Its transcript can still be there, so the clone remembers that. A
// `fetch` looks, and a `sync` with a consent deletes what is there.
// model: Purge.OwedIsRemembered
#[test]
fn a_tombstone_of_a_session_that_nobody_asked_about_is_remembered() {
    for git_program in gits() {
        let two = unknown_and_purged(git_program, true);
        prints(&two, &two.b, &FETCH);
        assert_eq!(waits_at(&two.b, UNKNOWN), ["origin"]);
        assert!(refs_of(&two.b, UNKNOWN).is_empty());

        // It is there, and a `fetch` deletes nothing.
        let ran = two.run(&two.b, &["fetch"]);
        assert_eq!(ran.status, 0, "{}", ran.err);
        assert_eq!(waits_at(&two.b, UNKNOWN), ["origin"]);
        assert!(two.b.ok(&["status"]).contains("deletion"));

        std::fs::remove_file(format!("{}/hooks/update", two.remote)).unwrap();
        two.b.ok(&["share", "origin", "all"]);
        let ran = two.run(&two.b, &["sync"]);
        assert_eq!(ran.status, 0, "{}", ran.err);
        assert_eq!(two.session_on_remote(UNKNOWN), None);
        assert!(two.session_on_remote(SESSION).is_some());
        assert_eq!(waits_at(&two.b, UNKNOWN), [""; 0]);
    }
}

// REQ-PRIV-002, REQ-NFR-004, ARCHITECTURE section 5.6: the same when nothing is left on the remote. `transcript --fetch` cannot know that, and
// the next `fetch` or `sync` finds it out. The look of a `fetch` asks for every session, so a `fetch` writes no file at all.
// model: Purge.OwedIsRemembered
#[test]
fn only_a_look_that_asked_for_a_session_says_that_it_is_gone() {
    for git_program in gits() {
        let two = unknown_and_purged(git_program, false);
        let saved = two.b.dir.at("saved");
        crate::copy(&two.b.register(), &saved);
        let (ran, count) = files_written(&two, &["fetch"]);
        assert_eq!((ran.status, count), (0, 0), "{}", ran.err);
        assert_eq!(waits_at(&two.b, UNKNOWN), [""; 0]);

        for command in ["fetch", "sync"] {
            crate::copy(&saved, &two.b.register());
            let (ran, count) = files_written(&two, &FETCH);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""));
            assert!(count > 0);
            assert_eq!(waits_at(&two.b, UNKNOWN), ["origin"]);
            let ran = two.run(&two.b, &[command]);
            assert_eq!(ran.status, 0, "{command}: {}", ran.err);
            assert_eq!(waits_at(&two.b, UNKNOWN), [""; 0], "{command}");
        }
    }
}
