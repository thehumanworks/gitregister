//! What the model of a scan promises (`verification/models/drain/Scan.tla`), for steps in any order: each test has the name of one
//! invariant. The steps are those of `world`, with real Git.

use std::rc::Rc;
use std::time::Duration;

use register_core::event::Phase;

use super::world::{AGENTS, Links, Made, Recorded, Step, World, any_step, by_a_call};
use crate::disturbed::Fault;
use crate::random::{Rng, check};
use crate::{copy, run_on};

/// A few steps of any kind.
fn steps(rng: &mut Rng, size: usize) -> Vec<Step> {
    (0..size).map(|_| any_step(rng)).collect()
}

/// The same, and between them now and then one of these.
fn steps_with(others: &'static [Step]) -> impl Fn(&mut Rng, usize) -> Vec<Step> {
    |rng, size| {
        let step = |rng: &mut Rng| match rng.below(5) {
            0 => match *rng.pick(others) {
                Step::Purges(_) => Step::Purges(rng.below(AGENTS.len())),
                Step::Withdraws(_) => Step::Withdraws(rng.below(100)),
                Step::IsCut(_) => Step::IsCut(rng.below(100)),
                other => other,
            },
            _ => any_step(rng),
        };
        (0..size).map(|_| step(rng)).collect()
    }
}

/// Steps after which a commit of an agent with hooks waits for the rest of its transcript, and one of its sub-agent too.
fn begins_with_waiting() -> Vec<Step> {
    let commits = |by| Step::Commits {
        by,
        shows_id: true,
        is_marked: false,
        is_told: true,
    };
    let says = |phase| Step::Says(0, phase);
    vec![
        says(Phase::Start),
        commits(0),
        commits(1),
        says(Phase::Stop),
        Step::Drains,
    ]
}

/// Does the steps, and looks at the world after each.
fn walk(steps: &[Step], mut looks: impl FnMut(&World, Step)) -> World {
    let mut world = World::new();
    for step in steps {
        world.does(*step);
        looks(&world, *step);
    }
    world
}

/// The commits that are there or that an amend replaced, which is all that were made.
fn linked(links: &Links, commit: &Made, key: &register_core::ids::SessionKey) -> bool {
    links.have(&commit.id, key, |_| true)
}

// REQ-CAPTURE-006, REQ-LINK-005: whatever a scan captured, and wherever it was cut short, no commit waits for what `captured/` says is
// known.
// model: Scan.CapturedMeansTold
#[test]
fn what_a_scan_captures_is_told_to_the_commits_that_wait() {
    const OTHERS: &[Step] = &[Step::IsCut(0), Step::Writes(0), Step::Writes(1)];
    let generate = |rng: &mut Rng, size: usize| {
        let mut steps = begins_with_waiting();
        steps.extend([Step::Writes(rng.below(2)), Step::IsCut(rng.below(100))]);
        steps.extend(steps_with(OTHERS)(rng, size));
        steps
    };
    check(24, 10, generate, |steps| {
        walk(steps, |world, step| {
            assert_eq!(world.untold(true), [], "{step:?}");
        });
        true
    });
}

// REQ-STORE-007, REQ-LINK-005: a new session ref can precede the note about it. Check that both promises detect a lost
// announcement, each for exactly the transcript it covers.
// model: Scan.CapturedMeansTold, Scan.NoNewsIsHidden
#[test]
fn only_the_snapshot_named_by_captured_has_been_announced() {
    let mut world = walk(&begins_with_waiting(), |_, _| ());
    let register = world.fixture.register();
    let stamp = format!("{register}/state/captured/{}", world.key(0).id().as_str());
    let earlier = std::fs::read(&stamp).unwrap();
    let tried = world.fixture.tried();

    // Import stores the same transcript as a scan, without deciding the waiting commits afterwards.
    world.does(Step::Writes(0));
    let register_core::event::Body::Session(session) = world.speech(0, Phase::Stop) else {
        unreachable!();
    };
    world.runs(&["import", session.transcript.as_str()]);
    assert_eq!(world.untold(true), []);
    assert_eq!(world.untold(false), []);

    // Undo the announcement. The new snapshot shows the commit, the previous snapshot did not.
    crate::write(&format!("{register}/state/tried"), tried.as_bytes());
    let missing = [(world.commits[0].id.clone(), 0)];
    assert_eq!(world.untold(true), missing);
    assert_eq!(world.untold(false), missing);
    crate::write(&stamp, &earlier);
    assert_eq!(world.untold(true), []);
    assert_eq!(world.untold(false), missing);
}

/// Ends a scan of this world at each of its writes, and gives each of the worlds that are left.
fn at_every_write(world: &World, mut looks: impl FnMut(&World, usize)) {
    let (register, start) = (world.fixture.register(), world.fixture.dir.at("start"));
    copy(&register, &start);
    let mut machine = world.machine();
    run_on(&["scan"], &mut machine);
    for at in machine.changes.clone() {
        for fault in [Fault::EndsAfter, Fault::EndsWithin] {
            if fault == Fault::EndsWithin && !machine.with_input.contains(&at) {
                continue;
            }
            copy(&start, &register);
            let mut cut = world.machine();
            cut.fault = Some((at, fault));
            run_on(&["scan"], &mut cut);
            // The system takes the lock back from a program that ended.
            drop(cut);
            looks(world, at);
        }
    }
    copy(&start, &register);
}

// REQ-STORE-007, REQ-LINK-005: a scan is killed at every write. The next drain has nothing left to do that it does not know of, and
// the next scan does all of it.
// model: Scan.NoNewsIsHidden, Scan.AnEntryHasItsSnapshot
#[test]
fn a_scan_that_ends_anywhere_hides_no_news() {
    check(8, 8, steps, |steps| {
        let mut world = World::new();
        // Something always waits, and its transcript is whole when somebody scans.
        begins_with_waiting()
            .iter()
            .for_each(|step| world.does(*step));
        steps.iter().for_each(|step| world.does(*step));
        world.does(Step::Writes(0));
        world.does(Step::Writes(1));
        at_every_write(&world, |world, at| {
            assert_eq!(world.untold(true), [], "at {at}");
            for agent in 0..AGENTS.len() {
                let is_known = !world.fixture.current(world.key(agent)).is_empty();
                let is_there = !world.fixture.stored(world.key(agent)).is_empty();
                assert!(is_there || !is_known, "at {at}");
            }
            world.fixture.drain_with(&mut world.machine());
            assert_eq!(world.untold(false), [], "at {at}");
            world.scan();
            assert_found(world);
        });
        true
    });
}

// REQ-STORE-007, REQ-PRIV-004: the same when capture is paused before the next drain, which then decides the commits by what the store has.
// When it is on again and the agent says once more that it stopped, the commits get their links.
// model: Scan.NoNewsIsHidden
#[test]
fn a_scan_that_ends_before_a_pause_hides_no_news() {
    let mut world = World::new();
    for step in begins_with_waiting() {
        world.does(step);
    }
    world.does(Step::Writes(0));
    world.does(Step::Writes(1));
    let mut ends = 0;
    at_every_write(&world, |world, at| {
        world.runs(&["pause"]);
        world.fixture.drain_with(&mut world.machine());
        world.runs(&["resume"]);
        world.fixture.queue(900, world.speech(0, Phase::Stop));
        world.fixture.drain_with(&mut world.machine());
        assert_eq!(world.untold(false), [], "at {at}");
        let links = world.links();
        for (commit, by) in world.commits.iter().zip([0, 1]) {
            let is_there = links.have(&commit.id, world.key(by), by_a_call);
            assert!(is_there, "at {at}: {by}");
        }
        ends += 1;
    });
    assert!(ends > 5, "{ends}");
}

/// After a whole scan while nothing is paused, what the transcripts show is in the ledger.
fn assert_found(world: &World) {
    let (links, open) = (world.links(), world.open());
    for commit in &world.commits {
        let is_free = |agent: &usize| {
            let pair = (commit.id.clone(), world.key(*agent).clone());
            !world.is_purged(*agent) && !links.voids.contains(&pair)
        };
        if let Some(maker) = world.maker_by_id(commit).filter(is_free) {
            let is_there = links.have(&commit.id, world.key(maker), by_a_call);
            assert!(is_there, "{maker} made the commit of {}", commit.seconds);
        }
        let is_behind = |agent: &usize| world.is_behind(*agent, commit.seconds);
        let is_early = open.iter().any(is_behind);
        if let Some(maker) = world.maker_by_words(commit).filter(is_free)
            && !is_early
        {
            let is_there = links.have(&commit.id, world.key(maker), by_a_call);
            assert!(is_there, "{maker} ran the words of {}", commit.seconds);
        }
        if let Some(of) = world.file_of(commit).filter(is_free) {
            let is_there = linked(&links, commit, world.key(of));
            assert!(is_there, "{of} wrote the file of {}", commit.seconds);
        }
    }
}

// REQ-CAPTURE-007, REQ-LINK-008: after a whole scan each commit has the link that the transcripts show, whatever waits and whatever was
// cut short before.
// model: Scan.WhatIsThereIsFound
#[test]
fn a_whole_scan_finds_what_the_transcripts_show() {
    const OTHERS: &[Step] = &[Step::IsCut(0), Step::Withdraws(0), Step::Purges(0)];
    check(24, 14, steps_with(OTHERS), |steps| {
        let world = walk(steps, |world, step| {
            if step == Step::Scans {
                assert_found(world);
            }
        });
        world.scan();
        assert_found(&world);
        true
    });
}

// REQ-LINEAGE-001: after a whole scan a commit that took the place of another has the sessions of that one, whether the hook told of it
// or not, and also while capture is paused.
// model: Scan.AmendedKeepsItsSession
#[test]
fn an_amended_commit_keeps_its_session_after_a_scan() {
    const OTHERS: &[Step] = &[
        Step::Amends { is_told: false },
        Step::Withdraws(0),
        Step::Pauses,
        Step::Resumes,
    ];
    check(24, 14, steps_with(OTHERS), |steps| {
        let mut world = World::new();
        for step in steps.iter().chain([&Step::Amends { is_told: false }]) {
            world.does(*step);
        }
        world.scan();
        let links = world.links();
        for old in &world.commits {
            let Some(new) = old.replaced_by.map(|number| &world.commits[number]) else {
                continue;
            };
            for agent in 0..AGENTS.len() {
                let key = world.key(agent);
                let is_void = |of: &Made| links.voids.contains(&(of.id.clone(), key.clone()));
                if linked(&links, old, key) && !is_void(old) && !is_void(new) {
                    assert!(linked(&links, new, key), "{agent} {}", new.seconds);
                }
            }
        }
        true
    });
}

// REQ-CAPTURE-005: a scan right after a whole one changes no file at all.
// model: Scan.ASecondScanWritesNothing
#[test]
fn a_second_scan_writes_nothing() {
    const OTHERS: &[Step] = &[
        Step::IsCut(0),
        Step::Withdraws(0),
        Step::Purges(0),
        Step::Pauses,
        Step::Resumes,
    ];
    check(24, 14, steps_with(OTHERS), |steps| {
        let world = walk(steps, |_, _| ());
        world.scan();
        let before = world.fixture.everything();
        world.scan();
        let after = world.fixture.everything();
        let changed = crate::differences(&before, &after);
        assert!(changed.is_empty(), "{changed}");
        true
    });
}

/// Whether one record says all that another does.
fn says_all(one: &Recorded, of: &Recorded, without: &str) -> bool {
    let mut evidence = of.evidence.iter().filter(|tag| *tag != without);
    (&one.commit, &one.session, one.kind, &one.from) == (&of.commit, &of.session, of.kind, &of.from)
        && evidence.all(|tag| one.evidence.contains(tag))
}

// REQ-LINK-008: in whichever order a drain and a scan come to a commit, no record says only what another says, and a scan writes none that
// says less.
// model: Scan.NothingIsWrittenTwice
#[test]
fn a_scan_and_a_drain_in_any_order_write_nothing_twice() {
    check(
        24,
        14,
        steps_with(&[Step::IsCut(0), Step::Drains]),
        |steps| {
            let mut before = Links::default();
            walk(steps, |world, step| {
                let after = world.links();
                for new in after.records.difference(&before.records) {
                    let is_of_scan = new.evidence.contains("scan");
                    let mut earlier = before.records.iter();
                    assert!(
                        !earlier.any(|one| says_all(one, new, "")),
                        "{step:?} {new:?}"
                    );
                    let mut others = after.records.iter().filter(|one| *one != new);
                    let is_less = |one: &Recorded| {
                        says_all(one, new, "scan")
                            || (new.kind == "assisted"
                                && one.kind == "agent"
                                && (&one.commit, &one.session) == (&new.commit, &new.session))
                    };
                    assert!(!is_of_scan || !others.any(is_less), "{step:?} {new:?}");
                }
                before = after;
            });
            true
        },
    );
}

// REQ-LINK-005 (ARCHITECTURE section 5.2): while the session that made a commit is open and its transcript stops before it, nobody else
// gets it for the words of a command.
// model: Scan.NoWordsBeforeTheMaker
#[test]
fn words_alone_do_not_count_while_an_open_session_is_behind() {
    // One agent commits and another runs the words of a commit in the same second.
    let mut tried = 0;
    for (maker, other) in [(0, 2), (2, 0), (0, 3), (2, 3), (2, 1)] {
        for is_scan_first in [false, true] {
            let mut world = World::new();
            world.does(Step::Says(maker, Phase::Start));
            world.does(Step::Writes(maker));
            world.does(Step::CommitsBeside {
                by: maker,
                beside: other,
            });
            world.does(Step::Says(maker, Phase::Stop));
            world.does(Step::Writes(other));
            let order = match is_scan_first {
                true => [Step::Scans, Step::Drains, Step::Scans],
                false => [Step::Drains, Step::Scans, Step::Drains],
            };
            for step in order {
                world.does(step);
                let commit = &world.commits[0];
                assert_eq!(world.open(), [maker]);
                let has = |agent| world.links().have(&commit.id, world.key(agent), by_a_call);
                assert!(!has(other), "{maker} {other} {step:?}");
                tried += 1;
            }
            world.does(Step::Writes(maker));
            world.does(Step::Scans);
            let commit = &world.commits[0];
            let has = |agent| world.links().have(&commit.id, world.key(agent), by_a_call);
            assert!(has(maker) && !has(other), "{maker} {other}");
        }
    }
    assert_eq!(tried, 30);
}

// REQ-LINK-009: no program writes a link for a commit and a session of which somebody withdrew one, nor copies it from there.
// model: Scan.AWithdrawalStands
#[test]
fn a_scan_leaves_a_withdrawn_link_withdrawn() {
    const OTHERS: &[Step] = &[Step::Withdraws(0), Step::Withdraws(0), Step::IsCut(0)];
    check(24, 16, steps_with(OTHERS), |steps| {
        let mut before = Links::default();
        walk(steps, |world, step| {
            let after = world.links();
            for new in after.records.difference(&before.records) {
                let is_void = |commit: &_| {
                    let pair = (Clone::clone(commit), new.session.clone());
                    before.voids.contains(&pair)
                };
                assert!(!is_void(&new.commit), "{step:?} {new:?}");
                assert!(!new.from.as_ref().is_some_and(is_void), "{step:?} {new:?}");
            }
            before = after;
        });
        true
    });
}

// REQ-CAPTURE-008: a link names a session that the ledger has, or had until it was purged.
// model: Scan.NoLinkWithoutItsSession
#[test]
fn a_scan_links_only_sessions_of_the_ledger() {
    const OTHERS: &[Step] = &[Step::IsCut(0), Step::Purges(0)];
    check(24, 14, steps_with(OTHERS), |steps| {
        walk(steps, |world, step| {
            let ledger = world.fixture.ledger();
            for link in Links::of(&ledger).records {
                let state = ledger.session(&link.session);
                assert!(state.is_some(), "{step:?} {link:?}");
            }
        });
        true
    });
}

/// Lets somebody do something each time that a scan has not the lock, once for each such time, and looks at what is left.
fn at_every_gap(
    world: &Rc<World>,
    does: impl Fn(&World) + Clone + 'static,
    looks: impl Fn(&World),
) {
    let (register, start) = (world.fixture.register(), world.fixture.dir.at("start"));
    copy(&register, &start);
    let mut machine = world.machine();
    run_on(&["scan"], &mut machine);
    let gaps = machine.locked;
    assert!(gaps >= 2, "{gaps}");
    for gap in 1..=gaps {
        copy(&start, &register);
        let (of, does, mut count) = (Rc::clone(world), does.clone(), 0);
        let mut machine = world.machine();
        machine.before_lock = Some(Box::new(move || {
            count += 1;
            if count == gap {
                does(&of);
            }
        }));
        run_on(&["scan"], &mut machine);
        drop(machine);
        looks(world);
    }
}

// REQ-PRIV-004: `pause` came back to whoever typed it, and from then on nothing of a session is stored, also by a scan that was running.
// model: Scan.NothingIsCapturedWhilePaused
#[test]
fn a_pause_that_comes_during_a_scan_holds() {
    let mut world = World::new();
    for agent in 0..AGENTS.len() {
        world.does(Step::Commits {
            by: agent,
            shows_id: true,
            is_marked: false,
            is_told: false,
        });
        world.does(Step::Writes(agent));
    }
    let seen = Rc::new(std::cell::RefCell::new(None));
    let kept = Rc::clone(&seen);
    let pauses = move |world: &World| {
        world.runs(&["pause"]);
        *kept.borrow_mut() = Some(world.snapshots());
    };
    at_every_gap(&Rc::new(world), pauses, |world| {
        let then = seen.borrow_mut().take().unwrap();
        assert_eq!(world.snapshots(), then);
    });
}

// REQ-PRIV-002: a session that is purged while a scan runs is not stored again, `captured/` does not name it, and no link does that was
// not there.
// model: Scan.PurgedStaysAway
#[test]
fn a_session_that_is_purged_during_a_scan_stays_away() {
    let mut world = World::new();
    for agent in [0, 3] {
        world.does(Step::Commits {
            by: agent,
            shows_id: true,
            is_marked: false,
            is_told: false,
        });
        world.does(Step::Writes(agent));
    }
    let seen = Rc::new(std::cell::RefCell::new(None));
    let kept = Rc::clone(&seen);
    let purges = move |world: &World| {
        world.fixture.purge(world.key(3));
        let states = world.fixture.states();
        *kept.borrow_mut() = Some((world.snapshots(), world.links(), states));
    };
    at_every_gap(&Rc::new(world), purges, |world| {
        let (snapshots, links, states) = seen.borrow_mut().take().unwrap();
        let (key, id) = (world.key(3), world.key(3).id().as_str().to_string());
        let of_it = |all: std::collections::BTreeMap<String, String>| {
            all.into_iter().find(|(name, _)| name.ends_with(&id))
        };
        assert_eq!(of_it(world.snapshots()), of_it(snapshots));
        assert_eq!(world.fixture.current(key).len(), 0);
        let is_new = |state: &String| state.ends_with(&id) && !states.contains(state);
        assert!(!world.fixture.states().iter().any(is_new));
        let after = world.links();
        let mut new = after.records.difference(&links.records);
        assert!(!new.any(|link| link.session == *key));
        // The other one is there, whatever happened to this one.
        assert!(!world.fixture.stored(world.key(0)).is_empty());
    });
}

// REQ-NFR-004 (point 11): whoever waits for the lock asks every 50 milliseconds, so a scan lets go of it for longer than that before each
// time that it takes it again, and a drain does its work then.
// model: Scan.ADrainWaitsForOneRound
#[test]
fn a_drain_gets_its_turn_between_two_rounds_of_a_scan() {
    let mut world = World::new();
    world.does(Step::Commits {
        by: 3,
        shows_id: true,
        is_marked: false,
        is_told: false,
    });
    world.does(Step::Writes(3));
    let world = Rc::new(world);
    let lock = world.fixture.layout().lock();
    let (of, turns) = (Rc::clone(&world), Rc::new(std::cell::Cell::new(0)));
    let count = Rc::clone(&turns);
    let mut machine = world.machine();
    machine.instead_of_pause = Some(Box::new(move || {
        count.set(count.get() + 1);
        // It fails when the scan has kept the lock.
        if std::fs::exists(&lock).unwrap() {
            of.fixture.wait_for_lock();
        }
        let number = 1000 + count.get();
        of.fixture
            .queue_commit(number, of.commits[0].seconds, &of.commits[0].id);
        of.fixture.drain_with(&mut of.machine());
        assert!(of.fixture.queued().is_empty());
    }));
    let ran = run_on(&["scan"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    // A round of captures, the drain after it, and a round of commits, each after a pause.
    assert_eq!((turns.get(), machine.pauses), (3, 3));
    assert!(register_cli::scan::hold::BETWEEN >= Duration::from_millis(100));
}
