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
use crate::sync::{Two, refs, session_name};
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

/// What the remote has when a run goes on after another one was cut in its merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum After {
    /// What the purge left there.
    Purged,
    /// What it had before the purge: somebody put an older copy of it back.
    AsBefore,
    /// Nobody answers.
    Gone,
}

// REQ-PRIV-002, REQ-LEDGER-002, REQ-SYNC-007, ARCHITECTURE section 5.5: another program of the clone took in the tombstone and was killed in its
// merge, so the copy of the ledger of the remote has it and the ledger of the clone does not. That was before the command started, or
// between its look and the hold in which it would fetch. The command ends that merge from the store alone, whatever the remote has by
// then or says, and tells it as `fetch` does.
// model: OnDemand.NothingPurgedIsKept
#[test]
fn a_merge_that_was_cut_since_the_look_is_ended_in_the_hold() {
    for git_program in gits() {
        let two = shared(git_program);
        let [before, cut, remote_before, remote_after] =
            ["before", "cut", "before.git", "after.git"].map(|name| two.b.dir.at(name));
        crate::copy(&two.b.register(), &before);
        crate::copy(&two.remote, &remote_before);
        let mut machine = two.machine(&two.b);
        assert_eq!(run_on(&FETCH, &mut machine).status, 0);
        let requests = machine.locked;
        drop(machine);
        crate::copy(&before, &two.b.register());
        assert_eq!(two.run(&two.a, &["purge", SESSION]).status, 0);
        crate::copy(&two.remote, &remote_after);
        cuts_a_merge(&two, &two.b);
        crate::copy(&two.b.register(), &cut);
        let commit = refs(&remote_before, &session_name(SESSION)).remove(0).1;

        // At 0 the merge was cut before the command started. The last request is the one behind the look.
        for number in 0..=requests {
            for after in [After::Purged, After::AsBefore, After::Gone] {
                let told = format!("request {number}, {after:?}");
                crate::copy(&before, &two.b.register());
                crate::copy(&remote_before, &two.remote);
                let (code, cut) = (two.b.register(), cut.clone());
                let (remote, purged) = (two.remote.clone(), remote_after.clone());
                let act = move || {
                    crate::copy(&cut, &code);
                    match after {
                        After::Purged => crate::copy(&purged, &remote),
                        After::AsBefore => {}
                        After::Gone => std::fs::remove_dir_all(&remote).unwrap(),
                    }
                };
                if number == 0 {
                    act();
                    assert!(is_cut(&two.b), "{told}");
                }
                let mut machine = match number {
                    0 => two.machine(&two.b),
                    _ => at_request(&two, &two.b, number, act),
                };
                let ran = run_on(&FETCH, &mut machine);
                let commands = std::mem::take(&mut machine.git);
                drop(machine);
                assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{told}");
                for says in [
                    "gitregister: origin: an earlier run was cut short while it merged its ledger",
                    "gitregister: origin: arrived: 1 tombstone",
                    "codex:1 was purged at",
                ] {
                    let count = ran.err.matches(says).count();
                    assert_eq!(count, 1, "{told}: {says}: {}", ran.err);
                }
                assert!(!is_cut(&two.b), "{told}");
                let is_fetch = |one: &&String| one.contains(" fetch ") && one.contains(&commit);
                assert_eq!(commands.iter().filter(is_fetch).count(), 0, "{told}");
                // The tombstone that is found in the hold is the answer, and nobody is asked once more.
                let looks = commands.iter().filter(|one| one.contains("ls-remote"));
                assert!(looks.count() == 1 || number < requests, "{told}");
                assert!(!holds(&two.b, MARKER), "{told}");
                assert!(refs_of(&two.b, SESSION).is_empty(), "{told}");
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

// REQ-PRIV-002, REQ-SYNC-007. D94. The purge overtakes the last question the fetch asked here.
// Its file suffices even when the session has never been fetched in this clone.
// model: Store.FinishedHereIsGone
// model: OnDemand.WhatIsPurgedHereHasNoRef
#[test]
fn a_fetch_that_a_purge_overtakes_is_not_forgotten() {
    for program in gits() {
        let two = shared(program);
        let commit = two.session_on_remote(SESSION).unwrap();
        let saved = two.b.dir.at("before-the-fetch");
        crate::copy(&two.b.register(), &saved);
        let mut fetched = None;
        for killed in [false, true] {
            crate::copy(&saved, &two.b.register());
            let code = two.b.code.clone();
            let target = commit.clone();
            let ran_once = Rc::new(Cell::new(false));
            let first = Rc::clone(&ran_once);
            let mut machine = two.machine(&two.b);
            machine.without_locks = true;
            machine.fault = fetched.map(|at| (at, Fault::EndsAfter));
            machine.before_git = Some(Box::new(move |args| {
                if args.contains(&"fetch")
                    && args.contains(&target.as_str())
                    && !first.replace(true)
                {
                    let mut other = Disturbed::new(&code);
                    other.without_locks = true;
                    other.refuses = Some("ls-remote");
                    let ran = run_on(&["purge", SESSION], &mut other);
                    assert_eq!(ran.status, 2, "{ran:?}");
                }
            }));
            let ran = run_on(&FETCH, &mut machine);
            assert!(ran_once.get(), "{ran:?}");
            assert!(!ran.out.contains(MARKER), "{ran:?}");
            if !killed {
                assert_eq!(ran.status, 2, "{ran:?}");
                assert!(ran.err.contains("repair --nothing-running"), "{ran:?}");
                let at = machine
                    .git
                    .iter()
                    .position(|one| one.contains(" fetch ") && one.contains(&commit))
                    .unwrap();
                fetched = Some(machine.of_git[at]);
            }
            drop(machine);
            assert!(holds(&two.b, MARKER));
            assert!(refs_of(&two.b, SESSION).is_empty());
            let id = key(SESSION);
            let path = format!("{}/state/purging/{}", two.b.register(), id.id().as_str());
            let note = std::fs::read(path).unwrap();
            assert!(
                matches!(Purging::parse(&note),Ok(Parsed::Known(ref note)) if note.is_open_here())
            );
            let mut repair = two.machine(&two.b);
            repair.without_locks = true;
            let ran = run_on(&["repair", "--nothing-running"], &mut repair);
            assert_eq!(ran.status, 0, "{ran:?}");
            assert!(!holds(&two.b, MARKER));
        }
    }
}

// REQ-PRIV-002, REQ-SYNC-007. The second look found no change. While its answer is on the
// way another command takes a ledger with a tombstone into this store and dies before the merge.
// model: OnDemand.NothingPurgedIsKept
#[test]
fn a_merge_cut_during_the_second_look_is_ended_before_keeping_without_locks() {
    for program in gits() {
        let two = shared(program);
        let before = two.b.dir.at("remote-before.git");
        let after = two.b.dir.at("remote-after.git");
        crate::copy(&two.remote, &before);
        assert_eq!(two.run(&two.a, &["purge", SESSION]).status, 0);
        crate::copy(&two.remote, &after);
        crate::copy(&before, &two.remote);
        let mut machine = two.machine(&two.b);
        machine.without_locks = true;
        let store = two.b.store();
        let mut answers = 0;
        machine.after_look = Some(Box::new(move || {
            answers += 1;
            if answers == 2 {
                takes_the_copy(&store, &after);
            }
        }));
        let ran = run_on(&FETCH, &mut machine);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{ran:?}");
        assert!(
            ran.err.contains("was purged at") && ran.err.contains("repair --nothing-running"),
            "{ran:?}"
        );
        assert!(!is_cut(&two.b));
        assert!(refs_of(&two.b, SESSION).is_empty());
    }
}
