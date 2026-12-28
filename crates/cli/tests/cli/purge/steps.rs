//! The promises of the purge model (`verification/models/purge`, DECISIONS D70) over generated steps: two clones and two remotes, of
//! which one is known to the second clone alone. A command is killed at any of its writes, a write of it fails, another command
//! runs when it asks for the lock, somebody holds a commit, consents come and go. After each step every promise is looked at,
//! and at the end the clones finish what is left.
//!
//! What a test would need to know of a program at work is not looked at: each promise is asked when nobody runs.

mod promises;
mod world;

use std::path::PathBuf;

use super::*;
use crate::disturbed::Fault;
use world::{REMOTES, Trouble, When, World};

/// How many runs a test makes, and how many steps each has.
const RUNS: u64 = 2;
const STEPS: usize = 5;

/// A seeded xorshift generator.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 16) % bound as u64) as usize
    }

    fn pick<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[self.below(choices.len())]
    }
}

/// What a test wants to see more of than the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum More {
    Kills,
    Failures,
    /// Commands that cross each other in one clone or in two.
    Crossings,
    Holders,
    Consents,
}

impl World {
    /// A step of any kind.
    #[track_caller]
    fn step(&mut self, rng: &mut Rng, more: More) {
        let at = rng.below(2);
        match (rng.below(12), more) {
            (0, _) => return self.capture(at),
            (1, _) | (2 | 3, More::Holders) => return self.turns_holder(at),
            (4, _) | (5, More::Consents) => return self.turns_consent(at),
            (6, More::Consents) if self.clones()[at].remotes.len() > 1 => {
                let name = rng.pick(REMOTES[at]);
                self.given_up.insert(name.to_string());
                self.runs(
                    at,
                    &["purge", SESSION, "--give-up", name],
                    Trouble::default(),
                );
                return;
            }
            _ => {}
        }
        let commands: [&[&str]; 8] = [
            &["purge", SESSION, "--json"],
            &["purge", SESSION, "--json"],
            &["sync"],
            &["sync"],
            &["sync"],
            &["sync", "origin"],
            &["fetch"],
            &["fetch"],
        ];
        let arguments = rng.pick(&commands);
        let mut trouble = Trouble::default();
        let often =
            |wanted: More, rng: &mut Rng| rng.below(if more == wanted { 2 } else { 5 }) == 0;
        if often(More::Kills, rng) {
            trouble.at_write = Some((1 + rng.below(9), Fault::EndsAfter));
        } else if often(More::Failures, rng) {
            trouble.at_write = Some((1 + rng.below(9), Fault::Fails));
        }
        if often(More::Crossings, rng) {
            let other = rng.pick(&["purge codex:1", "purge codex:1", "sync", "fetch"]);
            let when = match rng.below(4) {
                0 => When::Push(1 + rng.below(2)),
                _ => When::Request(1 + rng.below(6)),
            };
            trouble.crossing = Some((rng.below(2), other, when));
        }
        trouble.is_unpacked = rng.below(8) == 0;
        self.runs(at, arguments, trouble);
    }
}

/// One of the Gits, so that a series of tests has them in turn.
fn git_by(number: usize) -> PathBuf {
    let gits = gits();
    gits[number % gits.len()].clone()
}

/// Makes some runs. Each promise is looked at in all of them.
#[track_caller]
fn explore(first: u64, more: More) {
    let mut world = World::new(git_by(first as usize));
    for seed in first..first + RUNS {
        let mut rng = Rng::new(seed);
        world.begins();
        world.told.push(format!("seed {seed}"));
        for _ in 0..STEPS {
            world.step(&mut rng, more);
        }
        world.finishes();
    }
}

// REQ-PRIV-002
// model: Purge.FinishedHereIsGoneHere
#[test]
fn a_clone_that_says_finished_has_nothing() {
    explore(100, More::Failures);
}

// REQ-PRIV-002
// model: Purge.FinishedEverywhereIsNowhere
#[test]
fn when_every_clone_says_finished_nobody_has_anything() {
    explore(200, More::Crossings);
}

// REQ-PRIV-002
// model: Purge.DoneThereIsGoneThere
#[test]
fn a_remote_that_is_done_has_nothing() {
    explore(300, More::Kills);
}

// REQ-PRIV-002, REQ-STORE-007
// model: Purge.OwedIsRemembered
#[test]
fn a_remote_that_is_to_be_visited_is_not_forgotten() {
    explore(401, More::Kills);
}

// REQ-PRIV-002
// model: Purge.WhatStaysThereIsSaid
#[test]
fn what_a_remote_still_has_is_said() {
    explore(501, More::Crossings);
}

// REQ-PRIV-002
// model: Purge.WhatIsHeldIsSaid
#[test]
fn what_somebody_holds_is_said() {
    explore(601, More::Holders);
}

// REQ-PRIV-002
// model: Purge.OtherSessionStays
#[test]
fn nothing_of_another_session_goes() {
    explore(700, More::Failures);
}

// REQ-PRIV-002, REQ-CAPTURE-005
// model: Purge.PurgedStaysAway
#[test]
fn nothing_comes_back() {
    explore(801, More::Crossings);
}

// REQ-PRIV-002, REQ-SYNC-004
// model: Purge.NothingUnasked
#[test]
fn nothing_is_written_where_nobody_agreed_or_asked() {
    explore(900, More::Consents);
}

/// Whether every place of a command is tried, as in the full gate (`scripts/qa/test.sh full`). Otherwise some are left out.
fn is_whole() -> bool {
    std::env::var("GITREGISTER_TESTS").is_ok_and(|which| which == "whole")
}

// REQ-PRIV-002, REQ-STORE-007: a kill at each write of the purge in the clone that knows both remotes, and of the `fetch` that
// brings a tombstone to it. The next command is another one each time.
// model: Purge.OwedIsRemembered, Purge.FinishedHereIsGoneHere
#[test]
fn a_kill_at_every_write_leaves_what_the_next_command_needs() {
    let mut world = World::new(gits()[0].clone());
    let last: [&[&str]; 3] = [&["sync"], &["fetch"], &["purge", SESSION, "--json"]];
    let step = if is_whole() { 1 } else { 3 };
    for is_received in [false, true] {
        for (number, write) in (1..).step_by(step).enumerate() {
            world.begins();
            if is_received {
                world.runs(0, &["purge", SESSION, "--json"], Trouble::default());
            }
            let trouble = Trouble {
                at_write: Some((write, Fault::EndsAfter)),
                ..Trouble::default()
            };
            let command: &[&str] = if is_received { &["fetch"] } else { last[2] };
            let ran = world.runs(1, command, trouble);
            let is_over = ran.status == 0;
            // Every promise is looked at after it, and that what is said to be done is.
            world.runs(1, last[number % 3], Trouble::default());
            if is_over {
                assert!(write > 6, "{write}");
                break;
            }
        }
    }
}

/// No remote has a transcript yet, and the second clone has it to send, with a new record when it `has_more`. Before each push
/// of the command, and at each of its requests for the lock, another one runs to its end. In the fast gate it is the first
/// request and every fifth after it, so 1, 6 and 11 of the 12 of a `sync`: with all of them it is a matter of many minutes.
fn cross_everywhere(
    (at, command): (usize, &[&str]),
    (other, crossing): (usize, &'static str),
    has_more: bool,
) {
    let mut world = World::new(git_by(other));
    let requests: (usize, usize) = if is_whole() { (1, 1) } else { (1, 5) };
    for (is_push, (first, step)) in [(true, (1, 1)), (false, requests)] {
        let kind = if is_push { When::Push } else { When::Request };
        for number in (first..).step_by(step) {
            world.begins_unsent();
            if has_more {
                world.capture(1);
            }
            let trouble = Trouble {
                crossing: Some((other, crossing, kind(number))),
                ..Trouble::default()
            };
            let ran = world.runs(at, command, trouble);
            if is_push && number == 1 && command[0] == "purge" {
                // The other one ended before the tombstone was there, so the last look has to see what it sent.
                let is_done = results(&ran.json()) == ended("origin", "done");
                let is_gone = world.theres()[0].session.is_empty();
                world.holds("Purge.DoneThereIsGoneThere", is_done && is_gone, &ran.out);
            }
            if !world.told.iter().any(|told| told.contains("crossed")) {
                assert!(number > first, "{number}");
                break;
            }
            if is_push {
                world.finishes();
            }
        }
    }
}

// REQ-PRIV-002, REQ-SYNC-004: a purge while the same clone sends.
// model: Purge.WhatStaysThereIsSaid, Purge.FinishedHereIsGoneHere
#[test]
fn a_sync_that_its_own_purge_crosses_anywhere_loses_nothing() {
    cross_everywhere((1, &["sync"]), (1, "purge codex:1"), true);
}

// REQ-PRIV-002, REQ-SYNC-004: a purge in the other clone while this one sends.
// model: Purge.OwedIsRemembered, Purge.KnownThereIsSaid
#[test]
fn a_sync_that_the_purge_of_another_crosses_anywhere_loses_nothing() {
    cross_everywhere((1, &["sync"]), (0, "purge codex:1"), true);
}

// REQ-PRIV-002: another clone sends while this one purges.
// model: Purge.DoneThereIsGoneThere
#[test]
fn a_purge_that_the_sync_of_another_crosses_anywhere_loses_nothing() {
    // Without a new record the ledger of the remote does not move, so only the last look can see what came.
    cross_everywhere((0, &["purge", SESSION, "--json"]), (1, "sync"), false);
}
