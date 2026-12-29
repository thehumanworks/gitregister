//! What calling a commit temporary can change (ARCHITECTURE section 5.4): which commits are named as origins, and never which
//! sessions a commit has.
//!
//! The generator makes a queue that is whole before the first drain: amends, rebases of at most 3 pairs, commits with and without
//! markers, sessions, and links and voids in the ledger. The rewrites can be more than a minute apart. Between the drains transcripts grow, sessions go on or end, time passes,
//! and Git fails or is busy for the new commits `M` and `N`. A round can have room for one transcript only.
//!
//! It does not make what the bound does not hold for: a rewrite that comes after the temporary commit was decided, and a temporary
//! commit that something reaches again after that. It can make a third such case, which is rare and which none of the cases below
//! has: Git fails in three drains for a new commit, so that the rewrites to it are set aside, a later drain decides the temporary
//! commit, and then the rewrites are put back.
//!
//! Nor does it make commits or rewrites that come between the drains, failures for other commits than `M` and `N`, a second
//! worktree, sessions of another provider, or sub-sessions.

use std::collections::BTreeSet;

use register_core::drain::{Fault, Standing};
use register_core::event::{Body, Pairs, Phase, Rewrite};
use register_core::ids::CommitId;
use register_core::record::Rewrite as How;
use register_core::record::{self, Record, Void};

use crate::events::{
    DAY, HERE, ONE, TWO, commit, commit_id, key, path, session, time, transcript_of,
};
use crate::format::{edit, header, moment};
use crate::support::{Rng, check};
use crate::world::World;

const FILES: [&str; 3] = ["x.rs", "y.rs", "z.rs"];

/// Old commits, those that Git can have made on the way, and new ones.
const OLDS: &str = "abc";
const MIDDLES: &str = "TUV";
const NEWS: &str = "MN";

fn id(letter: char) -> CommitId {
    commit_id('c', letter as usize)
}

fn letters(of: &[&str]) -> Vec<char> {
    of.iter().flat_map(|text| text.chars()).collect()
}

/// Adds a rewrite that is as old as the queue, or older by so many seconds.
fn add_rewrite(world: &mut World, n: u64, how: How, age: u64, pairs: &[(char, char)]) {
    let pairs = pairs.iter().map(|(old, new)| (id(*old), id(*new)));
    let rewrite = Rewrite {
        at: time(world.now - age),
        worktree: path(HERE),
        how,
        pairs: Pairs::new(pairs.collect()).unwrap(),
    };
    world.add(n, Body::Rewrite(rewrite));
}

/// A queue as a squash leaves it, with whatever else can be in it. Every commit in the middle can be taken for a temporary one
/// as far as the reflog goes.
fn some(rng: &mut Rng, size: usize) -> World {
    let mut world = World::new(200);
    for one in letters(&[OLDS, MIDDLES, NEWS]) {
        let files: Vec<&str> = FILES.into_iter().filter(|_| rng.below(3) == 0).collect();
        world.made(&id(one), 100 + rng.below(90) as u64, &files);
        let is_new = NEWS.contains(one);
        if !is_new || rng.below(6) == 0 {
            let standing = &mut world.commits.get_mut(&id(one)).unwrap().standing;
            *standing = match rng.below(12) {
                0 => Standing::Here,
                1 => Standing::Gone,
                _ => Standing::Unreached,
            };
        }
        world.moves(HERE, &id(one), "rebase (fixup): one");
    }
    for one in [ONE, TWO] {
        if rng.below(3) > 0 {
            let phase = *rng.pick(&[Phase::Start, Phase::Start, Phase::End]);
            world.add(if one == ONE { 1 } else { 2 }, {
                Body::Session(session(90, one, phase))
            });
            world.write(one, &(header(one, None) + &moment(80)));
        }
    }
    for n in 0..size as u64 {
        step(rng, &mut world, 10 + n);
    }
    world
}

/// An event or a record more.
fn step(rng: &mut Rng, world: &mut World, n: u64) {
    let all = letters(&[OLDS, MIDDLES, NEWS]);
    let middle = letters(&[MIDDLES]);
    let new = letters(&[MIDDLES, NEWS, NEWS]);
    let age = *rng.pick(&[0, 0, 0, 59, 61, 150]);
    match rng.below(9) {
        0..=2 => {
            let one = id(*rng.pick(&all));
            let at = world.commits[&one].time.seconds();
            let markers: &[&[&str]] = &[&[], &[], &[ONE], &[TWO]];
            world.add(n, Body::Commit(commit(at, &one, rng.pick(markers))));
        }
        3..=5 => {
            let old = *rng.pick(&middle);
            add_rewrite(world, n, How::Amend, age, &[(old, *rng.pick(&new))]);
        }
        6 => {
            let old = *rng.pick(&all);
            add_rewrite(world, n, How::Amend, age, &[(old, *rng.pick(&new))]);
        }
        7 => {
            let pairs: Vec<(char, char)> = (0..=rng.below(3))
                .map(|_| (*rng.pick(&letters(&[OLDS])), *rng.pick(&new)))
                .collect();
            add_rewrite(world, n, How::Rebase, age, &pairs);
        }
        _ => {
            let (one, session) = (id(*rng.pick(&all)), key(rng.pick(&[ONE, TWO])));
            match rng.below(2) {
                0 => {
                    let void = Void::new(one, session, time(2));
                    let record = Record::new(record::Body::Void(void)).unwrap();
                    world.ledger.insert(record);
                }
                _ => {
                    for record in world.ledger.plan_link(&one, &session, time(3)).unwrap() {
                        world.ledger.insert(record);
                    }
                }
            }
        }
    }
}

/// What happens until the next drain: an agent goes on, or time does, or Git cannot be asked for a while.
fn goes_on(rng: &mut Rng, world: &mut World, n: u64) {
    let one = *rng.pick(&[ONE, TWO]);
    match rng.below(5) {
        0..=2 => {
            let at = 80 + rng.below(140) as u64;
            let line = match rng.below(2) {
                0 => moment(at),
                _ => edit(at, rng.pick(&FILES)),
            };
            let text = world.transcripts.entry(transcript_of(one));
            *text.or_insert_with(|| header(one, None)) += &line;
            let phase = *rng.pick(&[Phase::Start, Phase::Stop, Phase::Stop, Phase::End]);
            world.add(n, Body::Session(session(world.now, one, phase)));
        }
        3 => world.now += *rng.pick(&[1, 30, 61, DAY]),
        _ => {
            let new = id(*rng.pick(&letters(&[NEWS])));
            let standing = &mut world.commits.get_mut(&new).unwrap().standing;
            *standing = match *standing {
                Standing::Here => *rng.pick(&[Standing::Busy, Standing::Failed(Fault::Git)]),
                Standing::Busy | Standing::Failed(_) => Standing::Here,
                other => other,
            };
        }
    }
}

/// The sessions of each commit that something reaches.
fn sessions(world: &World) -> BTreeSet<(char, String)> {
    let mut found = BTreeSet::new();
    for one in letters(&[OLDS, MIDDLES, NEWS]) {
        if world.commits[&id(one)].standing != Standing::Here {
            continue;
        }
        for pair in world.ledger.pairs_of_commit(&id(one)) {
            if !pair.links().is_empty() {
                found.insert((one, pair.session().as_str().to_string()));
            }
        }
    }
    found
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (ARCHITECTURE section 5.4): for a queue that is whole before the first drain, and whether each
// commit that meets the conditions of the pairs is called temporary, or none is because there is no reflog, every commit that
// something reaches has the same sessions after each of four drains and at the end, whether a transcript was known before the
// squash, comes later or never comes.
#[test]
fn a_temporary_commit_changes_no_session() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(10000, 14, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = some(&mut rng, *size);
        world.room = *rng.pick(&[None, None, None, Some(1)]);
        let mut none = world.clone();
        none.reflogs.clear();
        let mut n = 100;
        for _ in 0..4 {
            let seed = rng.next();
            for world in [&mut world, &mut none] {
                let mut rng = Rng::new(seed);
                for n in n..n + 2 {
                    goes_on(&mut rng, world, n);
                }
                world.drain();
            }
            n += 2;
            if sessions(&world) != sessions(&none) {
                return false;
            }
        }
        for world in [&mut world, &mut none] {
            for made in world.commits.values_mut() {
                if matches!(made.standing, Standing::Busy | Standing::Failed(_)) {
                    made.standing = Standing::Here;
                }
            }
            let back = std::mem::take(&mut world.failed);
            world.queue.extend(back);
            world.drain();
            world.now += 2 * DAY;
            world.drain();
        }
        sessions(&world) == sessions(&none) && world.queue.is_empty() == none.queue.is_empty()
    });
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (ARCHITECTURE section 5.4, M7-5 item 26): generate the boundary separately,
// without weakening the comparison above. A rewrite failed in three different drains. While it was aside a
// squash finished, with a real origin for the session. After repair, the restored pair alone cannot tell that
// its old commit once had an event. An explicit link to the origin before repair recovers that branch too.
#[test]
fn a_pair_put_back_after_a_squash_needs_its_origin() {
    let generate = |rng: &mut Rng, _| {
        let middle = *rng.pick(&['T', 'U', 'V']);
        let tips = *rng.pick(&[('M', 'N'), ('N', 'M')]);
        let pair = *rng.pick(&[(3, 4), (4, 3)]);
        (middle, tips, pair, *rng.pick(&[ONE, TWO]))
    };
    check(64, 1, generate, |&(middle, (lost, tip), (a, b), one)| {
        let mut world = World::new(200);
        let make = |world: &mut World, at| {
            let records = world
                .ledger
                .plan_link(&id(at), &key(one), time(100))
                .unwrap();
            for record in records {
                world.ledger.insert(record);
            }
        };
        let has = |world: &World, at| {
            let pairs = world.ledger.pairs_of_commit(&id(at));
            pairs
                .iter()
                .any(|pair| pair.session() == &key(one) && !pair.links().is_empty())
        };
        world.made(&id(lost), 102, &[]);
        world.commits.get_mut(&id(lost)).unwrap().standing = Standing::Failed(Fault::Git);
        add_rewrite(&mut world, 5, How::Amend, 98, &[(middle, lost)]);
        for _ in 0..3 {
            world.drain();
        }
        assert_eq!(world.failed.len(), 1);
        world.made(&id(tip), 102, &[]);
        world.made(&id(middle), 101, &["x.rs"]);
        world.commits.get_mut(&id(middle)).unwrap().standing = Standing::Unreached;
        make(&mut world, 'b');
        world.moves(HERE, &id(middle), "rebase (fixup): one");
        world.add(1, Body::Session(session(160, one, Phase::End)));
        world.write(one, &(header(one, None) + &edit(90, "x.rs") + &moment(150)));
        world.add(2, Body::Commit(commit(101, &id(middle), &[])));
        add_rewrite(&mut world, a, How::Amend, 98, &[(middle, tip)]);
        add_rewrite(&mut world, b, How::Rebase, 98, &[('b', tip)]);
        let mut ordinary = world.clone();
        ordinary.reflogs.clear();
        world.drain();
        ordinary.drain();
        assert!(has(&world, tip) && has(&ordinary, tip));
        assert!(has(&ordinary, middle) && !has(&world, middle));
        let mut recovered = world.clone();
        make(&mut recovered, middle);
        for world in [&mut ordinary, &mut world, &mut recovered] {
            world.commits.get_mut(&id(lost)).unwrap().standing = Standing::Here;
            let back = std::mem::take(&mut world.failed);
            world.queue.extend(back);
            world.now += DAY;
            world.drain();
            assert!(world.queue.is_empty() && world.failed.is_empty());
        }
        has(&ordinary, lost) && !has(&world, lost) && has(&recovered, lost)
    });
}
