//! A purge where the file system has no locks: it takes the refs, the state and the events, and no object (DECISIONS D89).

mod crossings;
mod held;
mod settling;

use super::left::is_removed;
use super::*;
use crate::drain::{CLAUDE, CLAUDE_ID, claude};
use crate::real;

/// What a command names there, and what it never says: which file or ref would keep an object is not known then.
const NEXT: &str = "repair --nothing-running";
const CAUSES: [&str; 5] = [
    "HEAD",
    "reflog",
    "update-ref",
    "another repository",
    "partial clone",
];

impl Two {
    fn without_locks(&self, of: &Fixture) -> Disturbed {
        let mut machine = self.machine(of);
        machine.without_locks = true;
        machine
    }
}

/// Runs a command that ends with a removal here that is not finished, and gives what it said.
#[track_caller]
fn stays_open(two: &Two, one: &Fixture, command: &[&str]) -> Ran {
    let mut machine = two.without_locks(one);
    let ran = run_on(command, &mut machine);
    let packs = machine.git.iter().filter(|git| git.contains(" gc "));
    assert_eq!(packs.count(), 0, "{command:?}");
    assert_eq!(ran.status, 2, "{command:?} {ran:?}");
    let said = format!("{}{}", ran.out, ran.err);
    assert!(said.contains(NEXT), "{command:?} {said}");
    for cause in CAUSES {
        assert!(!said.contains(cause), "{command:?} {said}");
    }
    assert!(!said.contains(MARKER) && !said.contains("removed from this clone"));
    assert!(one.is_open_here());
    ran
}

// REQ-PRIV-002, REQ-STORE-007: an `import` or a drain can be at work beside the removal and find an object in the store that it
// then does not write. So none goes, the file says that the removal here is not finished, and each command says so and what to
// do.
#[test]
fn without_locks_no_object_goes_and_the_purge_stays_open() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let one = &two.a;
        let objects = || {
            let args = ["cat-file", "--batch-all-objects", "--batch-check"];
            let printed = git(one.store(), &args);
            let lines = printed.lines().map(str::to_string);
            lines.collect::<std::collections::BTreeSet<_>>()
        };
        let before = objects();
        let ran = stays_open(&two, one, &["purge", SESSION, "--json"]);
        assert!(!is_removed(&of(&ran, SESSION)));
        // The remote is done, and here everything but the objects is.
        assert_eq!(results(&ran.json()), ended("origin", "done"));
        assert!(one.led_to().is_empty() && !two.has_marker());
        one.shows_purged();
        for command in [&["sync"][..], &["fetch"], &["purge", SESSION]] {
            stays_open(&two, one, command);
        }
        assert!(objects().is_superset(&before) && one.holds(MARKER));
        assert_eq!(one.status_here(), 1);

        // Whoever has a lock may do it.
        two.purge(one, 0);
        one.is_rid();
    }
}

// REQ-PRIV-002: the same for a clone that the tombstone reaches.
#[test]
fn without_locks_a_tombstone_that_arrives_takes_no_object() {
    for command in ["fetch", "sync"] {
        let two = Two::with_session("all", gits()[0].clone());
        two.purge(&two.a, 0);
        let one = &two.b;
        let ran = stays_open(&two, one, &[command, "--json"]);
        assert_eq!(number(&ran.json(), "purgingHere"), 1);
        assert!(one.led_to().is_empty() && one.holds(MARKER));
        stays_open(&two, one, &[command]);
        two.a.ok(&["fetch"]);
        assert_eq!(two.run(one, &[command]).status, 0);
        one.is_rid();
    }
}

const ALONE: [&str; 2] = ["repair", "--nothing-running"];

/// The command that finishes a removal. Its own announcement and lock must both be gone.
#[track_caller]
fn finish(two: &Two, one: &Fixture) -> Ran {
    let mut machine = two.without_locks(one);
    let ran = run_on(&ALONE, &mut machine);
    assert_eq!(ran.status, 0, "{ran:?}");
    assert!(!one.is_open_here(), "{ran:?}");
    assert!(one.names("state/drains").is_empty());
    assert!(!fs::exists(format!("{}/refs/register/ledger.lock", one.store())).unwrap());
    ran
}

// REQ-PRIV-002. D94. A writer that looked before the purge can still bring an object after it.
// model: Store.APurgeIsFinished
// model: Announce.ARemovalIsFinished
#[test]
fn even_a_purge_of_what_is_not_here_waits_for_repair_without_locks() {
    let two = Two::sharing("all", gits()[0].clone());
    let one = &two.a;
    let ran = stays_open(&two, one, &["purge", SESSION, "--json"]);
    assert!(!is_removed(&of(&ran, SESSION)));
    assert_eq!(one.status_here(), 1);
    finish(&two, one);
    assert_eq!(one.status_here(), 0);
}

// REQ-PRIV-002, REQ-CAPTURE-008: a drain that lost its turn, which only happens without locks, sets an event of the session
// aside while the removal is at work. The queue is emptied first, so whatever the drain moves is found among those that are set
// aside.
#[test]
fn an_event_that_is_set_aside_meanwhile_goes_too() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    let queue = format!("{}/events", fixture.register());
    let at =
        |directory: &str, number: u64| format!("{queue}{directory}/{}", crate::drain::name(number));
    let events = [at("", 1), at("", 2), at("/failed", 3)];
    let moves = [(at("", 1), at("/failed", 1)), (at("", 2), at("/failed", 2))];
    let mut machine = Disturbed::on(real(&fixture.code));
    machine.without_locks = true;
    // They come after the drain with which the purge begins.
    let (code, paths, mut is_first) = (fixture.code.clone(), events.clone(), true);
    let body = {
        let other = Fixture::with_store("sha1");
        other.stop(1, &session, &transcript);
        fs::read(format!("{}/events/{}", other.register(), other.queued()[0])).unwrap()
    };
    machine.before_write = Some(Box::new(move |path| {
        if path.contains("/state/purging/") && std::mem::take(&mut is_first) {
            for path in &paths {
                crate::write(path, &body);
            }
        }
    }));
    let watched = events.clone();
    machine.before_each = Some(Box::new(move || {
        let count = |paths: &[String]| {
            paths
                .iter()
                .filter(|path| fs::exists(path).unwrap())
                .count()
        };
        // As soon as the first of them is gone.
        let is_begun = count(&watched) == 2 && !fs::exists(&moves[0].1).unwrap();
        if is_begun && !fs::exists(&moves[1].1).unwrap() {
            for (from, to) in &moves {
                let _ = fs::rename(from, to);
            }
        }
    }));
    run_on(&["purge", session.as_str()], &mut machine);
    drop(machine);
    assert!(fs::exists(format!("{code}/.git")).unwrap());
    assert_eq!(fixture.queued(), [""; 0]);
    assert_eq!(fixture.names("events/failed"), [""; 0]);
}
