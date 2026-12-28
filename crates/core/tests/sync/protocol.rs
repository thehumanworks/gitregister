//! The protocol of sharing over values (the model `verification/models/sharing/Sharing.tla`): two clones and a remote, programs
//! that take one step of the model at a time, and what can happen between two steps. Every decision is made by the functions that
//! `sync`, `fetch` and `sync --restore` use; the order of the steps is written here once more, and that the shell keeps it is what
//! `crates/cli/tests/cli/sync/meanwhile.rs` tests with real Git.
//!
//! One set of runs carries all the tests, because each run can break each promise.

#[path = "protocol/promises.rs"]
mod promises;
#[path = "protocol/run.rs"]
mod run;
#[path = "protocol/world.rs"]
mod world;

use std::sync::LazyLock;
use std::time::Instant;

use register_core::sync::{Level, State};

use self::promises::{Before, Kept, after_end, after_step, before_step};
use self::run::{At, Command, Did};
use self::world::{Event, World};
use crate::support::Rng;

/// How many runs of each kind the gate makes. `GITREGISTER_PROTOCOL_RUNS` names another number for a run by hand.
const RUNS: u64 = 400;

/// The most steps of programs in the part of a run in which things happen.
const STEPS: usize = 90;

/// One of the worlds that the model is checked in (`Sharing.*.cfg`).
struct Kind {
    /// The clone of each program.
    homes: &'static [usize],
    commands: &'static [Command],
    events: &'static [Event],
    /// How many things may happen.
    left: usize,
    /// Something can happen at one of so many steps.
    pace: usize,
    /// Whether the second clone captured the first session too.
    both: bool,
    /// Whether the session of the second clone is of mixed scope.
    mixed: bool,
    levels: &'static [Level],
}

const ALL: &[Command] = &[Command::Sync, Command::Accept, Command::Restore];
const SYNC: &[Command] = &[Command::Sync];
const SYNC_OR_RESTORE: &[Command] = &[Command::Sync, Command::Restore];
use Event::{
    Allow, Capture, Commit, Cut, Drop, Forget, Fork, Link, Lose, Private, Prune, Push, Share,
    Unlink,
};

const KINDS: [Kind; 9] = [
    // Sharing.cfg
    Kind {
        homes: &[0, 1],
        commands: ALL,
        events: &[
            Capture, Commit, Push, Forget, Drop, Unlink, Link, Private, Allow, Share, Lose, Cut,
        ],
        left: 3,
        pace: 6,
        both: false,
        mixed: false,
        levels: &[Level::All],
    },
    // Sharing.two.cfg: other levels, and a session of mixed scope.
    Kind {
        homes: &[0, 1],
        commands: ALL,
        events: &[
            Capture, Push, Drop, Unlink, Link, Private, Allow, Share, Lose, Cut,
        ],
        left: 3,
        pace: 6,
        both: false,
        mixed: true,
        levels: &[Level::Ledger, Level::All],
    },
    // Sharing.join.cfg
    Kind {
        homes: &[0, 1],
        commands: ALL,
        events: &[Capture, Lose, Cut],
        left: 3,
        pace: 6,
        both: true,
        mixed: false,
        levels: &[Level::Ledger, Level::All, Level::All],
    },
    // Sharing.loss.cfg
    Kind {
        homes: &[0, 1],
        commands: SYNC_OR_RESTORE,
        events: &[Capture, Unlink, Lose, Cut],
        left: 3,
        pace: 6,
        both: false,
        mixed: false,
        levels: &[Level::All],
    },
    // Sharing.both.cfg: both clones write the ref of one session.
    Kind {
        homes: &[0, 1],
        commands: SYNC,
        events: &[Capture, Private, Share, Cut],
        left: 3,
        pace: 6,
        both: true,
        mixed: false,
        levels: &[Level::All],
    },
    // Sharing.again.cfg
    Kind {
        homes: &[0, 1],
        commands: SYNC,
        events: &[Unlink, Link, Drop, Private, Cut],
        left: 3,
        pace: 6,
        both: false,
        mixed: false,
        levels: &[Level::All],
    },
    // Sharing.beside.cfg: two programs of one clone.
    Kind {
        homes: &[0, 0],
        commands: ALL,
        events: &[Capture, Unlink, Private, Lose, Cut],
        left: 3,
        pace: 6,
        both: false,
        mixed: false,
        levels: &[Level::All],
    },
    // Sharing.three.cfg: and another clone.
    Kind {
        homes: &[0, 0, 1],
        commands: ALL,
        events: &[Capture, Unlink, Lose, Cut],
        left: 3,
        pace: 6,
        both: false,
        mixed: false,
        levels: &[Level::All],
    },
    // Sharing.fork.cfg
    Kind {
        homes: &[0],
        commands: SYNC,
        // The work has to be made, pushed to the fork and dropped here, in this order, before a sync that has something to send.
        events: &[
            Capture, Commit, Commit, Push, Fork, Fork, Forget, Forget, Prune, Allow, Cut,
        ],
        left: 4,
        pace: 2,
        both: false,
        mixed: false,
        levels: &[Level::All],
    },
];

/// One run: the programs of a kind and what happens, chosen by a seed.
struct Played {
    world: World,
    kept: Kept,
}

impl Played {
    /// Something happens beside the programs, if it can, with everything that is promised about it.
    fn happens(&mut self, event: Event, rng: &mut Rng) -> bool {
        let before = Before::of(&self.world, None);
        let did = self.world.happens(event, rng);
        if did {
            after_step(&mut self.kept, &before, &self.world, Did::Step);
        }
        did
    }

    /// One step of a program, with everything that is promised about it.
    fn step(&mut self, number: usize) -> Did {
        let (world, kept) = (&mut self.world, &mut self.kept);
        let was_finishing = world.is_finishing(number);
        before_step(kept, world, number);
        let before = Before::of(world, Some(number));
        let run = world.runs[number].clone();
        let did = world.step(number);
        if did != Did::Nothing {
            after_step(kept, &before, world, did);
        }
        if did == Did::Done {
            after_end(kept, world, &run, was_finishing);
        }
        did
    }

    /// A command from its begin to its end, with nothing beside it. Says whether it came to its end.
    fn whole(&mut self, number: usize, command: Command) {
        self.world.begin(number, command);
        self.ends(number);
    }

    fn ends(&mut self, number: usize) {
        for _ in 0..200 {
            if self.world.runs[number].at == At::Idle {
                return;
            }
            if self.step(number) == Did::Nothing {
                // Another program has the lock, and gives it back with its next step.
                for other in 0..self.world.runs.len() {
                    if self.world.runs[other].has_lock() {
                        self.step(other);
                    }
                }
            }
        }
        panic!("a command does not end:\n{}", self.world.trace.join("\n"));
    }

    /// The first program of each clone that has one.
    fn first_of_each(&self) -> Vec<usize> {
        let mut homes = std::collections::BTreeSet::new();
        let runs = self.world.runs.iter().enumerate();
        let first = runs.filter(|(_, run)| homes.insert(run.home));
        first.map(|(number, _)| number).collect()
    }

    /// Whether every clone with a program has nothing to do.
    fn is_settled(&self) -> bool {
        let mut runs = self.world.runs.iter();
        runs.all(|run| self.world.is_at_rest(run.home))
    }
}

fn play(kind: &Kind, seed: u64) -> Played {
    let mut rng = Rng::new(seed);
    let rng = &mut rng;
    let levels = [*rng.pick(kind.levels), *rng.pick(kind.levels)];
    let world = World::new(kind.homes, kind.both, kind.mixed, levels, kind.left);
    let mut played = Played {
        world,
        kept: Kept::default(),
    };
    // Nothing is shared yet, or some clones have synced.
    for _ in 0..rng.below(3) {
        for number in played.first_of_each() {
            played.whole(number, Command::Sync);
        }
    }
    let mut at = 0;
    for _ in 0..rng.below(STEPS) {
        // A program often goes on for some steps before another one does, or before anything happens.
        if rng.below(4) == 0 {
            at = rng.below(kind.homes.len());
        }
        if played.world.left > 0 && rng.below(kind.pace) == 0 {
            played.happens(*rng.pick(kind.events), rng);
        } else if played.world.runs[at].at == At::Idle {
            let command = *rng.pick(kind.commands);
            played.world.begin(at, command);
        } else {
            played.step(at);
        }
    }
    for number in 0..kind.homes.len() {
        played.ends(number);
    }
    settles(&mut played, rng);
    played
}

/// Nothing new happens any more. Two syncs of each clone bring all of them to rest, and after a loss a `--restore` of each before.
fn settles(played: &mut Played, rng: &mut Rng) {
    let mut order = played.first_of_each();
    if rng.below(2) == 0 {
        order.reverse();
    }
    let is_lost = played.world.hub.lost > 0;
    // Where a person keeps something back that the lost ledger has, or shares nothing, `--restore` sends nothing and says so. Then
    // somebody has to accept a new start.
    let mut clones = played.world.clones.iter();
    let is_kept_back = clones.any(|clone| {
        clone.level == Level::None || clone.states.values().any(|state| *state == State::Never)
    });
    if is_lost && (is_kept_back || played.world.has_mixed) {
        return;
    }
    if is_lost {
        for number in &order {
            played.whole(*number, Command::Restore);
        }
    }
    for _ in 0..2 {
        for number in &order {
            played.whole(*number, Command::Sync);
        }
    }
    let name = match is_lost {
        true => "ClonesSettle after a loss",
        false => "ClonesSettle",
    };
    let holds = played.is_settled();
    played.kept.promise(name, holds, &played.world);
}

/// An order of steps that chance finds too seldom, made step by step. The promises are asked as in every other run.
struct Story {
    played: Played,
    rng: Rng,
}

impl Story {
    fn new(homes: &[usize]) -> Story {
        let world = World::new(homes, false, false, [Level::All; 2], 100);
        let kept = Kept::default();
        Story {
            played: Played { world, kept },
            rng: Rng::new(1),
        }
    }

    /// Begins a command and stops it after the step that leads there.
    fn until(&mut self, number: usize, command: Command, at: At) {
        self.played.world.begin(number, command);
        while self.played.world.runs[number].at != at {
            let did = self.played.step(number);
            assert!(!matches!(did, Did::Nothing | Did::Refused | Did::Done));
        }
    }

    fn loses(&mut self) {
        assert!(self.played.happens(Lose, &mut self.rng));
    }

    /// The first clone captures more.
    fn captures(&mut self) {
        let own = self.played.world.clones[0].own.clone();
        while self.played.world.clones[0].own == own {
            self.played.happens(Capture, &mut self.rng);
        }
    }

    #[track_caller]
    fn keeps_all(&self) {
        let broken = self.played.kept.broken.iter().next();
        if let Some((name, trace)) = broken {
            panic!("{name} does not hold.\n{trace}");
        }
    }
}

/// What came of all runs.
struct Report {
    kept: Kept,
    broken: usize,
}

static REPORT: LazyLock<Report> = LazyLock::new(|| {
    let runs = std::env::var("GITREGISTER_PROTOCOL_RUNS").ok();
    let runs = runs.map_or(RUNS, |runs| runs.parse().unwrap());
    let start = Instant::now();
    let mut report = Report {
        kept: Kept::default(),
        broken: 0,
    };
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get().min(4));
    let part = |first: usize| {
        let mut kept = Kept::default();
        let mut broken = 0;
        for seed in (first as u64..runs).step_by(cores) {
            for (number, kind) in KINDS.iter().enumerate() {
                let played = play(kind, seed * KINDS.len() as u64 + number as u64);
                broken += usize::from(!played.kept.broken.is_empty());
                for (name, asked) in played.kept.asked {
                    *kept.asked.entry(name).or_default() += asked;
                }
                for (name, trace) in played.kept.broken {
                    let trace = format!("kind {number}, seed {seed}:\n{trace}");
                    let shortest = kept.broken.entry(name).or_insert_with(|| trace.clone());
                    if trace.lines().count() < shortest.lines().count() {
                        *shortest = trace;
                    }
                }
            }
        }
        (kept, broken)
    };
    std::thread::scope(|scope| {
        let parts: Vec<_> = (0..cores)
            .map(|first| scope.spawn(move || part(first)))
            .collect();
        for one in parts {
            let (kept, broken) = one.join().unwrap();
            report.broken += broken;
            for (name, asked) in kept.asked {
                *report.kept.asked.entry(name).or_default() += asked;
            }
            for (name, trace) in kept.broken {
                report.kept.broken.entry(name).or_insert(trace);
            }
        }
    });
    println!(
        "{} runs in {:?}; how often each promise was asked: {:?}",
        runs * KINDS.len() as u64,
        start.elapsed(),
        report.kept.asked
    );
    report
});

/// The promises with these names were asked in many states, and always kept.
#[track_caller]
fn hold(names: &[&str]) {
    let Report { kept, broken } = &*REPORT;
    for name in names {
        if let Some(trace) = kept.broken.get(name) {
            panic!("{name} does not hold ({broken} runs break something). {trace}");
        }
        let asked = kept.asked.get(name).copied().unwrap_or_default();
        assert!(
            asked > 20,
            "{name} was asked {asked} times: {:?}",
            kept.asked
        );
    }
}

// REQ-STORE-007, REQ-LEDGER-001
// model: Sharing.WhatCameInStays, Sharing.NoRecordIsLost
#[test]
fn what_came_in_stays_whatever_is_cut() {
    hold(&["WhatCameInStays", "NoRecordIsLost"]);
}

// REQ-STORE-007, REQ-SYNC-005
// model: Sharing.AFinishedSyncLeavesNothing
#[test]
fn a_sync_that_ends_leaves_nothing_whatever_was_cut_before() {
    hold(&["AFinishedSyncLeavesNothing"]);
}

// REQ-LEDGER-005
// model: Sharing.TrustedNeverGoesBack, Sharing.ADoneSyncIsNoted, Sharing.NoFalseAlarm
#[test]
fn what_was_accepted_last_never_goes_back() {
    hold(&["TrustedNeverGoesBack", "ADoneSyncIsNoted", "NoFalseAlarm"]);
}

// REQ-LEDGER-005: another program of the clone took in more than this one pushed. Then the remote lost its register, the user accepted
// that, and that program was killed when it had given up one of the two notes. The answer to the push comes after all that.
// model: Sharing.TrustedNeverGoesBack
#[test]
fn a_late_answer_is_not_noted_over_a_note_that_is_half_given_up() {
    let mut story = Story::new(&[0, 0]);
    story.until(0, Command::Sync, At::Pushed);
    story.played.whole(1, Command::Sync);
    story.captures();
    story.played.whole(1, Command::Sync);
    story.loses();
    story.until(1, Command::Accept, At::Merged);
    assert!(story.played.world.cut(1));
    let clone = &story.played.world.clones[0];
    assert!(clone.kept.is_none() && clone.file.is_some());
    story.played.ends(0);
    story.keeps_all();
}

// REQ-LEDGER-005, REQ-SYNC-007: a clone accepted the ledger of somebody who knew less, and still keeps its own transcript of the remote.
// After another loss it puts that ledger back, which has no entry for the transcript.
// model: Sharing.ARestoredTranscriptHasItsEntry
#[test]
fn a_transcript_does_not_go_back_with_a_ledger_that_lacks_its_entry() {
    let mut story = Story::new(&[0, 1]);
    for number in [0, 1] {
        story.played.whole(number, Command::Sync);
    }
    story.loses();
    story.played.whole(0, Command::Restore);
    story.until(1, Command::Accept, At::Trusted);
    assert!(story.played.world.cut(1));
    story.loses();
    story.played.whole(1, Command::Restore);
    story.keeps_all();
    // It went after its entry.
    assert_eq!(story.played.world.hub.refs.len(), 1);
}

// REQ-SYNC-004, REQ-LINK-009
// model: Sharing.AWithdrawalReachesTheOthers, Sharing.ALinkMadeAgainReachesTheOthers
#[test]
fn a_correction_arrives_where_the_link_did() {
    hold(&[
        "AWithdrawalReachesTheOthers",
        "ALinkMadeAgainReachesTheOthers",
    ]);
}

// REQ-LINK-009
// model: Sharing.AWithdrawalStands
#[test]
fn a_withdrawal_stands_until_somebody_who_knew_it_links_again() {
    hold(&["AWithdrawalStands"]);
}

// REQ-SYNC-002, REQ-SYNC-005
// model: Sharing.ARestoreBringsTheNewest, Sharing.ARestoreLeavesNothingBehind, Sharing.ARestoredTranscriptHasItsEntry
#[test]
fn a_restore_brings_the_newest_and_leaves_nothing_behind() {
    hold(&[
        "ARestoreBringsTheNewest",
        "ARestoreLeavesNothingBehind",
        "ARestoredTranscriptHasItsEntry",
    ]);
}

// REQ-SYNC-005, REQ-SYNC-006
// model: Sharing.ClonesSettle, Sharing.ASettledRemoteIsClean
#[test]
fn after_two_syncs_each_every_clone_is_at_rest() {
    hold(&["ClonesSettle", "ASettledRemoteIsClean"]);
}

// REQ-SYNC-005, REQ-LEDGER-005
// model: Sharing.ClonesSettle
#[test]
fn after_a_loss_the_clones_come_together_whoever_restores_first() {
    hold(&["ClonesSettle after a loss"]);
}

// REQ-SYNC-003
// model: Sharing.NothingStaysWithoutAReason
#[test]
fn where_nothing_is_left_to_do_what_is_away_has_a_reason() {
    hold(&["NothingStaysWithoutAReason"]);
}

// REQ-PRIV-004, REQ-SYNC-001, REQ-SYNC-002, REQ-SYNC-004
// model: Sharing.NothingPrivateIsSent, Sharing.NothingAboveTheLevelIsSent, Sharing.OnlyPublishedCommitsAreSent
// model: Sharing.PendingWorkIsHeldBack, Sharing.WorkElsewhereIsHeldBack, Sharing.NothingIsSentTwice
#[test]
fn no_step_sends_what_may_not_go() {
    hold(&[
        "NothingPrivateIsSent",
        "NothingAboveTheLevelIsSent",
        "OnlyPublishedCommitsAreSent",
        "PendingWorkIsHeldBack",
        "WorkElsewhereIsHeldBack",
        "NothingIsSentTwice",
    ]);
}

// REQ-SYNC-002, REQ-SYNC-007
// model: Sharing.ATranscriptHasItsEntry, Sharing.NoTranscriptIsLost, Sharing.OnlyOwnTranscriptsAreSent
// model: Sharing.ATranscriptIsAskedFor
#[test]
fn a_transcript_follows_its_entry_and_nobody_takes_it_away() {
    hold(&[
        "ATranscriptHasItsEntry",
        "NoTranscriptIsLost",
        "OnlyOwnTranscriptsAreSent",
        "ATranscriptIsAskedFor",
    ]);
}
