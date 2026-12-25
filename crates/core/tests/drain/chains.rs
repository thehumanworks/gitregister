//! Rewrites that stay in the queue on purpose (ARCHITECTURE section 5.1, DECISIONS D56): which of them a round leaves alone,
//! and that this changes nothing but the work.

use std::collections::BTreeSet;

use register_core::drain::{Around, Carried, Queued, Standing, resting};
use register_core::event::{self, Body, EventName, Pairs, Phase, Rewrite};
use register_core::ids::CommitId;
use register_core::ledger::Ledger;
use register_core::record::Rewrite as How;

use crate::events::{
    DAY, HERE, ONE, TWO, commit, commit_id, key, name, path, session, time, transcript_of,
};
use crate::format::{edit, header, moment};
use crate::support::{Rng, check};
use crate::world::World;

fn id(letter: char) -> CommitId {
    commit_id('c', letter as usize)
}

/// A rewrite with the pairs that `ab cd` states, at a time.
fn rewrite(at: u64, pairs: &str) -> Rewrite {
    let pairs = pairs.split(' ').map(|pair| {
        let mut letters = pair.chars().map(id);
        (letters.next().unwrap(), letters.next().unwrap())
    });
    Rewrite {
        at: time(at),
        worktree: path(HERE),
        how: How::Rebase,
        pairs: Pairs::new(pairs.collect()).unwrap(),
    }
}

// REQ-CAPTURE-009, REQ-NFR-004: the time is 1,000. Each case has the rewrites as `time pairs`, numbered from 1, which of them
// were handled, which are in a busy worktree, the commits whose event stays, those that are decided, and which rewrites rest.
#[test]
fn a_rewrite_rests_until_there_is_news() {
    type Case = (
        &'static [(u64, &'static str)],
        &'static [u64],
        &'static [u64],
        &'static str,
        &'static str,
        &'static [u64],
    );
    let cases: [Case; 24] = [
        // It waits for the event of its old commit, also for years.
        (&[(1, "ab")], &[1], &[], "a", "", &[1]),
        (&[(1, "ab cd")], &[1], &[], "c", "", &[1]),
        // The event is not there any more, is of another commit, or is decided now.
        (&[(1, "ab")], &[1], &[], "", "", &[]),
        (&[(1, "ab")], &[1], &[], "b", "", &[]),
        (&[(1, "ab cd")], &[1], &[], "a", "c", &[]),
        // Nobody has handled it.
        (&[(1, "ab")], &[], &[], "a", "", &[]),
        // Its minute, on both sides of the clock.
        (&[(940, "ab")], &[1], &[], "", "", &[1]),
        (&[(939, "ab")], &[1], &[], "", "", &[]),
        (&[(1060, "ab")], &[1], &[], "", "", &[1]),
        (&[(1061, "ab")], &[1], &[], "", "", &[]),
        // A chain waits with its first commit, and for the minute of its last rewrite.
        (
            &[(1, "ab"), (2, "bc"), (3, "cd")],
            &[1, 2, 3],
            &[],
            "a",
            "",
            &[1, 2, 3],
        ),
        (
            &[(1, "ab"), (2, "bc"), (999, "cd")],
            &[1, 2, 3],
            &[],
            "",
            "",
            &[1, 2, 3],
        ),
        // The first one is done with, and what follows from it does not wait for it.
        (&[(999, "ab"), (2, "bc")], &[1, 2], &[], "", "", &[]),
        // What leads to one that waits stays with it.
        (&[(1, "ab"), (2, "bc")], &[1, 2], &[], "b", "", &[1, 2]),
        // A new rewrite is news for all that hang together with it, and for no other.
        (
            &[(1, "ab"), (2, "bc"), (3, "xy")],
            &[1, 3],
            &[],
            "ax",
            "",
            &[3],
        ),
        (
            &[(1, "bc"), (2, "ab"), (3, "ad")],
            &[1, 3],
            &[],
            "ab",
            "",
            &[3],
        ),
        // So it is for one that leads to the same commit, because the links of one can stand for those of the other.
        (&[(1, "ab"), (2, "cb")], &[1], &[], "ac", "", &[]),
        (&[(1, "ab"), (2, "cb")], &[1, 2], &[], "ac", "", &[1, 2]),
        // It waits with one that leads to the same commit: only together they say what a squash is.
        (&[(1, "ab"), (2, "cb")], &[1, 2], &[], "a", "", &[1, 2]),
        // In a busy worktree it is none, and what leads to it or follows from it waits for it.
        (
            &[(1, "ab"), (2, "bc"), (3, "cd")],
            &[1, 3],
            &[2],
            "",
            "",
            &[1, 3],
        ),
        (&[(1, "ab"), (2, "xy")], &[1], &[2], "", "", &[]),
        // A pair of a commit with itself leads nowhere.
        (&[(1, "aa"), (2, "ab")], &[1, 2], &[], "a", "", &[2]),
        (
            &[(1, "aa ab"), (2, "xx xa")],
            &[1, 2],
            &[],
            "x",
            "",
            &[1, 2],
        ),
        // Around in a circle.
        (&[(1, "ab"), (2, "ba")], &[1, 2], &[], "a", "", &[1, 2]),
    ];
    for case in cases {
        let (rewrites, handled, busy, kept, due, expected) = case;
        let rewrites = (1..).zip(rewrites).map(|(n, (at, pairs))| Queued {
            name: name(n),
            event: rewrite(*at, pairs),
        });
        let rewrites: Vec<Queued<Rewrite>> = rewrites.collect();
        let names =
            |numbers: &[u64]| -> BTreeSet<EventName> { numbers.iter().map(|n| name(*n)).collect() };
        let (kept, due): (Vec<_>, Vec<_>) = (
            kept.chars().map(id).collect(),
            due.chars().map(id).collect(),
        );
        let around = Around {
            handled: names(handled),
            busy: names(busy),
            kept: kept.iter().collect(),
            due: due.iter().collect(),
            noted: BTreeSet::new(),
        };
        let found = resting(&rewrites, &around, time(1000));
        assert_eq!(found, names(expected), "{case:?}");
    }
}

// REQ-LINEAGE-001, REQ-NFR-004 (ARCHITECTURE section 5.1): the time is 1,000. An old rewrite rests while its new commit has a note,
// with what leads to it. One of other commits does not, and one that leads on from there is news, whether it is new or done with.
#[test]
fn a_rewrite_rests_while_its_new_commit_is_noted() {
    type Case = (&'static [&'static str], &'static [u64], &'static [u64]);
    let cases: [Case; 6] = [
        (&["ab"], &[1], &[1]),
        (&["ab", "xy"], &[1, 2], &[1]),
        (&["ab", "bc"], &[1, 2], &[]),
        (&["za", "ab"], &[1, 2], &[1, 2]),
        (&["ab"], &[], &[]),
        (&["ab", "bc"], &[1], &[]),
    ];
    for (pairs, handled, expected) in cases {
        let rewrites = (1..).zip(pairs).map(|(n, pairs)| Queued {
            name: name(n),
            event: rewrite(1, pairs),
        });
        let rewrites: Vec<Queued<Rewrite>> = rewrites.collect();
        let names = |numbers: &[u64]| numbers.iter().map(|n| name(*n)).collect::<BTreeSet<_>>();
        let noted = id('b');
        let around = Around {
            handled: names(handled),
            noted: BTreeSet::from([&noted]),
            ..Around::default()
        };
        let found = resting(&rewrites, &around, time(1000));
        assert_eq!(found, names(expected), "{pairs:?} {handled:?}");
    }
}

// REQ-CAPTURE-009 (FORMATS section 6): without a rewrite the file is what it was before rewrites were named in it, and with one
// it has one name more.
#[test]
fn the_file_names_a_rewrite_like_a_commit() {
    let mut world = World::new(102);
    world.add(1, Body::Session(session(50, ONE, Phase::Start)));
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    for (n, made) in [(2, 'a'), (3, 'b')] {
        world.made(&id(made), 101, &["src/a.rs"]);
        world.add(n, Body::Commit(commit(101, &id(made), &[])));
    }
    world.drain();
    let expected = |numbers: &[u64]| {
        let names = numbers.iter().map(|n| format!("\"{}\"", name(*n)));
        let names = names.collect::<Vec<_>>().join(",");
        format!("{{\"decided\":[{names}],\"events\":{{}},\"t\":\"tried\",\"v\":1}}")
    };
    let text = |world: &World| String::from_utf8(world.tried.clone()).unwrap();
    assert_eq!(text(&world), expected(&[2, 3]));
    world.made(&id('A'), 102, &[]);
    world.add(4, Body::Rewrite(rewrite(102, "aA")));
    world.drain();
    assert_eq!(text(&world), expected(&[2, 3, 4]));
    // What is named costs no question.
    (world.now, world.git) = (900, 0);
    world.drain();
    assert_eq!((world.git, text(&world)), (0, expected(&[2, 3, 4])));
}

// REQ-CAPTURE-009, REQ-NFR-004: a drain can have more rounds, because events arrive. Those do not ask again for a rewrite that
// waits, also when no file can say that it was handled, and one that is done is done once.
#[test]
fn a_rewrite_is_handled_once_in_a_drain() {
    let mut world = World::new(200);
    world.tried = br#"{"decided":[],"events":{},"t":"tried","v":2}"#.to_vec();
    world.made(&id('b'), 100, &[]);
    world.add(1, Body::Commit(commit(100, &id('b'), &[ONE])));
    world.made(&id('B'), 199, &[]);
    world.add(2, Body::Rewrite(rewrite(100, "bB")));
    // The new commit is not there, and its minute is over.
    world.ledger = linked('a');
    world.add(3, Body::Rewrite(rewrite(100, "ax")));
    let first = world.round(Carried::default());
    assert_eq!((first.settled, world.git), (vec![name(3)], 3));
    assert!(world.has_event(1) && world.has_event(2));
    let second = world.round(first.carried);
    assert_eq!((second.settled, world.git), (vec![], 3));
    assert!(world.has_event(1) && world.has_event(2));
}

/// A ledger in which a person linked the commit.
fn linked(letter: char) -> Ledger {
    let mut ledger = Ledger::new();
    for record in ledger.plan_link(&id(letter), &key(TWO), time(1)).unwrap() {
        ledger.insert(record);
    }
    ledger
}

/// The state file of the failures without the names of the rewrites, so that every drain looks at these again.
fn forget_rewrites(world: &mut World) {
    let mut text = String::from_utf8(world.tried.clone()).unwrap();
    for (name, bytes) in &world.queue {
        if let Ok(event::Parsed::Known(event)) = event::parse(bytes)
            && matches!(event.body(), Body::Rewrite(_))
        {
            let quoted = format!("\"{name}\"");
            for (from, to) in [
                (format!(",{quoted}"), ""),
                (format!("{quoted},"), ""),
                (quoted, ""),
            ] {
                text = text.replace(&from, to);
            }
        }
    }
    world.tried = text.into_bytes();
}

/// One thing that happens to commits `a` to `f`, of which `e` and `f` are not there.
fn step(rng: &mut Rng, world: &mut World, n: u64) {
    let one = *rng.pick(&[ONE, TWO]);
    let made = *rng.pick(&['a', 'b', 'c', 'd']);
    let now = world.now;
    match rng.below(8) {
        0 => {
            let text = world.transcripts.entry(transcript_of(one));
            let line = match rng.below(2) {
                0 => moment(now),
                _ => edit(now, rng.pick(&["x.rs", "y.rs"])),
            };
            *text.or_insert_with(|| header(one, None)) += &line;
        }
        1 => {
            let phase = *rng.pick(&[Phase::Start, Phase::Stop, Phase::End]);
            world.add(n, Body::Session(session(now, one, phase)));
        }
        2 | 3 => {
            let markers: &[&[&str]] = &[&[], &[ONE], &[TWO]];
            let event = commit(now, &id(made), rng.pick(markers));
            world.add(n, Body::Commit(event));
        }
        4 | 5 => {
            let is_amend = rng.below(2) == 0;
            let mut one = || *rng.pick(&['a', 'b', 'c', 'd', 'e', 'f']);
            let pairs = match is_amend {
                true => format!("{}{}", one(), one()),
                false => format!("{}{} {}{}", one(), one(), one(), one()),
            };
            let mut event = rewrite(now, &pairs);
            if is_amend {
                event.how = How::Amend;
            }
            world.add(n, Body::Rewrite(event));
            let message = *rng.pick(&["rebase (fixup): one", "commit: one"]);
            world.moves(HERE, &id(made), message);
        }
        6 => {
            let all = [
                Standing::Here,
                Standing::Here,
                Standing::Unreached,
                Standing::Busy,
            ];
            let standing = &mut world.commits.get_mut(&id(made)).unwrap().standing;
            // A commit that somebody puts on a branch again is seen when the minute of its rewrite is over.
            if *standing != Standing::Unreached {
                *standing = *rng.pick(&all);
            }
        }
        _ => world.now += *rng.pick(&[1, 30, 61, DAY]),
    }
}

/// Drains, and asserts that a drain that looks at every rewrite again finds the same links.
fn drain(world: &mut World) {
    let mut other = world.clone();
    forget_rewrites(&mut other);
    other.drain();
    world.drain();
    assert_eq!(world.links(), other.links());
}

// REQ-CAPTURE-009, REQ-LINEAGE-001: a drain that looks at every rewrite again, named or not, ends with the same links, and
// nothing waits for ever.
#[test]
fn what_rests_would_have_changed_nothing() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(1500, 30, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = World::new(200);
        world.room = *rng.pick(&[None, None, Some(1)]);
        for (made, file) in [('a', "x.rs"), ('b', "y.rs"), ('c', "x.rs"), ('d', "z.rs")] {
            world.made(&id(made), 200, &[file]);
        }
        for n in 0..*size as u64 {
            step(&mut rng, &mut world, n + 1);
            if rng.below(3) == 0 {
                drain(&mut world);
            }
        }
        for made in world.commits.values_mut() {
            if made.standing == Standing::Busy {
                made.standing = Standing::Here;
            }
        }
        for one in [ONE, TWO] {
            let text = world.transcripts.entry(transcript_of(one));
            text.or_insert_with(|| header(one, None));
        }
        drain(&mut world);
        world.now += 2 * DAY;
        drain(&mut world);
        // A commit that waited until now and that nothing reaches stays for a minute more.
        world.now += 60;
        drain(&mut world);
        world.queue.is_empty()
    });
}
