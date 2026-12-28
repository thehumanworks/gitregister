//! Two writers at once, each with a host of its own (REQ-STORE-007).

use std::sync::Barrier;
use std::thread;

use register_core::ledger::Ledger;
use register_core::plan::{Snapshot, Transcript};
use register_host::{Applied, Host, HostError, Layout, Limits, Locked, Store, StoreError};

use crate::apply::{check_history, leftovers};
use crate::make::{adding, entry, link, redacted, session, snapshot};
use crate::watched::Watched;
use crate::{FORMATS, Fixture, hold, host, moves};

/// Rounds at least, and at most when one writer keeps winning.
const ROUNDS: u64 = 12;
const MOST_ROUNDS: u64 = 300;

fn expect_all(ledger: &Ledger, rounds: u64) {
    for round in 0..rounds {
        for writer in 0..2 {
            assert!(ledger.get(link(round, writer, 0).path()).is_some());
        }
    }
    assert_eq!(ledger.len() as u64, 2 * rounds);
}

/// How the first attempt of a writer ended.
#[derive(Debug, Clone, Copy, PartialEq)]
enum First {
    Won,
    HadToReadAgain,
    /// The other's Git had a lock for longer than a Git waits: a second, which can pass on a busy machine.
    WasLockedOut,
}

/// One round of one writer without a lock. Both read, and only then write.
fn write_at_once(code: &str, layout: &Layout, round: u64, writer: u64, both: &Barrier) -> First {
    let mut host = host(code);
    let mut store = Store::new(&mut host, layout, Limits::default());
    let record = link(round, writer, 0);
    let mut first = None;
    let mut read_again = 0;
    let mut locked_out = 0;
    loop {
        let plan = adding(store.ledger_head().unwrap(), vec![record.clone()]);
        if first.is_none() {
            both.wait();
        }
        match store.apply(&plan, Locked::Unsupported) {
            Ok(Applied::Done(moves)) => {
                assert!(moves.ledger.is_some());
                return first.unwrap_or(First::Won);
            }
            Ok(Applied::Moved) => {
                read_again += 1;
                assert!(read_again < 5, "nobody else writes any more");
                first.get_or_insert(First::HadToReadAgain);
            }
            Err(
                StoreError::LockedByGit { .. }
                | StoreError::Host(HostError::GitFailed {
                    operation: "update-ref",
                    ..
                }),
            ) => {
                locked_out += 1;
                assert!(locked_out < 20, "no Git holds a lock for that long");
                first.get_or_insert(First::WasLockedOut);
            }
            Err(error) => panic!("{error:?}"),
        }
    }
}

// REQ-STORE-007, REQ-LEDGER-001
#[test]
fn two_writers_without_a_lock_lose_nothing() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let mut wins = [0, 0];
        let mut rounds = 0;
        while rounds < ROUNDS || (wins.contains(&0) && rounds < MOST_ROUNDS) {
            let both = Barrier::new(2);
            let first = thread::scope(|scope| {
                let start = |writer| {
                    let (code, layout, both) = (&fixture.code, &fixture.layout, &both);
                    scope.spawn(move || write_at_once(code, layout, rounds, writer, both))
                };
                [start(0), start(1)].map(|writer| writer.join().unwrap())
            });
            // Both started from the same ledger, so exactly one of them had to read again.
            let won = first.map(|first| first == First::Won);
            assert_ne!(won, [true, true]);
            assert!(won != [false, false] || first.contains(&First::WasLockedOut));
            if let Some(winner) = won.iter().position(|won| *won) {
                wins[winner] += 1;
            }
            rounds += 1;
        }
        assert!(!wins.contains(&0), "one writer won all of {rounds} rounds");

        let head = fixture.head().unwrap();
        let ledger = fixture.store().read_ledger(&head).unwrap();
        expect_all(&ledger, rounds);
        // One commit for each record, in a chain.
        assert_eq!(check_history(&mut fixture, &head) as u64, 2 * rounds);
        let chain = fixture.git(&[
            "rev-list",
            "--min-parents=1",
            "--max-parents=1",
            head.as_str(),
        ]);
        assert_eq!(chain.lines().count() as u64, 2 * rounds - 1);
        assert_eq!(leftovers(&fixture), [""; 0]);
    }
}

// REQ-STORE-007: with the lock from reading to writing, nobody has to read again.
#[test]
fn writers_with_the_lock_take_turns() {
    let mut fixture = Fixture::new("sha1");
    thread::scope(|scope| {
        for writer in 0..2 {
            let (code, layout) = (&fixture.code, &fixture.layout);
            scope.spawn(move || {
                let mut host = host(code);
                for round in 0..8 {
                    let lock = hold(&mut host, layout);
                    let mut store = Store::new(&mut host, layout, Limits::default());
                    let plan = adding(store.ledger_head().unwrap(), vec![link(round, writer, 0)]);
                    assert!(moves(store.apply(&plan, lock)).ledger.is_some());
                    host.unlock(&layout.lock()).unwrap();
                }
            });
        }
    });
    let head = fixture.head().unwrap();
    expect_all(&fixture.store().read_ledger(&head).unwrap(), 8);
}

/// What one writer without a lock does while another is between reading the refs and moving them.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Meanwhile {
    /// It replaces the session again.
    Replaces,
    /// It brings a session back that the first writer found deleted.
    Restores,
}

// REQ-STORE-007, ARCHITECTURE section 5.1: records of a session go through only together with the session as the plan
// has it, also when the session needed no change.
#[test]
fn a_session_that_moves_during_the_write_stops_the_ledger() {
    for format in FORMATS {
        for meanwhile in [Meanwhile::Replaces, Meanwhile::Restores] {
            let mut fixture = Fixture::new(format);
            let of = session(1);
            let texts = [1, 2, 3].map(|number| redacted(&format!("text {number}\n")));
            let one = |number: usize| snapshot(&of, number as u64, &texts[number]);
            let mut plan = adding(None, vec![link(1, 1, 0)]);
            plan.replace_session(&of, None, vec![one(0)]).unwrap();
            let first = moves(fixture.apply(&plan));
            let old = first.sessions[of.id()].clone().unwrap();

            // The session is there already as the plan of the first writer wants it. Only the ledger is left to move.
            let mut plan = adding(first.ledger.clone(), vec![entry(&one(1).manifest)]);
            let mut done = adding(first.ledger.clone(), vec![]);
            for plan in [&mut plan, &mut done] {
                match meanwhile {
                    Meanwhile::Replaces => plan
                        .replace_session(&of, Some(old.clone()), vec![one(1)])
                        .unwrap(),
                    Meanwhile::Restores => plan.delete_session(&of, old.clone()).unwrap(),
                }
            }
            let there = moves(fixture.apply(&done)).sessions[of.id()].clone();

            let (code, layout) = (fixture.code.clone(), fixture.layout.clone());
            let (newer, base) = (one(2), first.ledger.clone());
            let text = texts[2].clone();
            let mut watched = Watched::new(host(&fixture.code));
            let (id, manifest) = (of.clone(), newer.manifest.clone());
            let second = move || {
                let mut host = host(&code);
                let mut plan = adding(base, vec![]);
                let transcript = Transcript::Hashed(&text);
                let one = Snapshot {
                    manifest,
                    transcript,
                };
                plan.replace_session(&id, there, vec![one]).unwrap();
                let mut store = Store::new(&mut host, &layout, Limits::default());
                let moved = moves(store.apply(&plan, Locked::Unsupported));
                assert_eq!(moved.sessions.len(), 1);
            };
            watched.before = Some(("update-ref", Box::new(second)));
            let applied = watched.apply(&fixture.layout, &plan, Locked::Unsupported);
            assert!(watched.before.is_none());
            assert_eq!(applied, Ok(Applied::Moved), "{meanwhile:?}");
            assert_eq!(fixture.head(), first.ledger, "{meanwhile:?}");
            assert_eq!(leftovers(&fixture), [""; 0]);
        }
    }
}
