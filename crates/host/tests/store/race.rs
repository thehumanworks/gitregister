//! Two writers at once, each with a host of its own (REQ-STORE-007).

use std::sync::Barrier;
use std::thread;

use register_core::ledger::Ledger;
use register_host::{Applied, Host, Layout, Limits, Locked, Store};

use crate::apply::{check_history, leftovers};
use crate::make::{adding, link};
use crate::{FORMATS, Fixture, host, moves};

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

/// One round of one writer without a lock. Both read, and only then write. True when its first attempt went through.
fn write_at_once(code: &str, layout: &Layout, round: u64, writer: u64, both: &Barrier) -> bool {
    let mut host = host(code);
    let mut store = Store::new(&mut host, layout, Limits::default());
    let record = link(round, writer, 0);
    let mut attempts = 0;
    loop {
        let plan = adding(store.ledger_head().unwrap(), vec![record.clone()]);
        if attempts == 0 {
            both.wait();
        }
        attempts += 1;
        match store.apply(&plan, Locked::Unsupported).unwrap() {
            Applied::Done(moves) => {
                assert!(moves.ledger.is_some());
                return attempts == 1;
            }
            Applied::Moved => assert!(attempts < 5, "nobody else writes any more"),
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
            assert_ne!(first[0], first[1]);
            wins[usize::from(first[1])] += 1;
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
    let lock = format!("{}/lock", fixture.layout.register());
    thread::scope(|scope| {
        for writer in 0..2 {
            let (code, layout, lock) = (&fixture.code, &fixture.layout, &lock);
            scope.spawn(move || {
                let mut host = host(code);
                for round in 0..8 {
                    while host.try_lock(lock).unwrap() != Locked::Held {
                        thread::yield_now();
                    }
                    let mut store = Store::new(&mut host, layout, Limits::default());
                    let plan = adding(store.ledger_head().unwrap(), vec![link(round, writer, 0)]);
                    assert!(moves(store.apply(&plan, Locked::Held)).ledger.is_some());
                    host.unlock(lock).unwrap();
                }
            });
        }
    });
    let head = fixture.head().unwrap();
    expect_all(&fixture.store().read_ledger(&head).unwrap(), 8);
}
