//! A commit that nothing reaches and that no rewrite names yet (ARCHITECTURE section 5.1): Git calls `post-commit` before
//! `post-rewrite`, so a drain can see the commit gone before anybody has said what took its place.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::{Carried, Fault, Kind, MAX_EVENTS, Standing};
use register_core::event::{Body, Pairs, Phase, Rewrite};
use register_core::ids::CommitId;
use register_core::record::Rewrite as How;

use crate::events::{
    HERE, ONE, TWO, commit, commit_id, key, name, path, session, time, transcript_of,
};
use crate::format::{edit, header, moment};
use crate::support::{Rng, check};
use crate::world::World;

/// The events of the commits `A`, `B` and `C`, each of which can take the place of the one before.
const COMMITS: [u64; 3] = [11, 12, 13];

fn id(letter: char) -> CommitId {
    commit_id('c', letter as usize)
}

/// The event of a commit that `ONE` or nobody made, when it says so in its environment.
fn made(at: u64, letter: char, markers: &[&str]) -> Body {
    Body::Commit(commit(at, &id(letter), markers))
}

fn rewrite(at: u64, how: How, old: char, new: char) -> Body {
    Body::Rewrite(Rewrite {
        at: time(at),
        worktree: path(HERE),
        how,
        pairs: Pairs::new(vec![(id(old), id(new))]).unwrap(),
    })
}

fn stands(world: &mut World, letter: char, standing: Standing) {
    world.commits.get_mut(&id(letter)).unwrap().standing = standing;
}

/// The sessions of a commit, each with the kind of its link and the commit that this was copied from.
fn links(world: &World, letter: char) -> Vec<String> {
    let mut links = Vec::new();
    for pair in world.ledger.pairs_of_commit(&id(letter)) {
        for link in pair.links() {
            let origin = "ABC".chars().find(|one| Some(&id(*one)) == link.origin());
            let origin = origin.map(|one| format!(" {one}"));
            let kind = link.kind().as_str();
            let session = pair.session().as_str();
            links.push(format!("{session} {kind}{}", origin.unwrap_or_default()));
        }
    }
    links
}

/// The notes, as the number of the event and the time.
fn notes(world: &World) -> Vec<(u64, u64)> {
    if world.tried.is_empty() {
        return Vec::new();
    }
    let tried = world.tried();
    let number = |event| (1..100).find(|number| name(*number) == event).unwrap();
    let notes = tried.unreached().iter();
    notes
        .map(|(event, at)| (number(*event), at.seconds()))
        .collect()
}

/// At 100 the session made `A` with its marker, and at once nothing reaches it any more. No drain has seen it.
fn lost() -> World {
    let mut world = World::new(100);
    world.write(ONE, &(header(ONE, None) + &moment(150)));
    world.made(&id('A'), 100, &[]);
    world.add(11, made(100, 'A', &[ONE]));
    stands(&mut world, 'A', Standing::Unreached);
    world
}

fn drain_at(world: &mut World, now: u64) {
    world.now = now;
    world.drain();
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.1): what an aborted rebase leaves is kept for 60 seconds after a drain first found it,
// whenever the commit was made, and then it is gone with its note. Nothing was wrong, and nothing is recorded.
#[test]
fn a_commit_that_nothing_reaches_stays_for_a_minute() {
    for first in [100, 5000, 100 + 3 * 86_400] {
        let mut world = lost();
        for now in [first, first + 1, first + 59] {
            drain_at(&mut world, now);
            assert!(world.has_event(11), "{now}");
            assert_eq!(notes(&world), [(11, first)]);
            assert!(!world.tried().is_decided(&name(11)));
        }
        let mut later = world.clone();
        for (world, now) in [(&mut world, first + 60), (&mut later, first + 9999)] {
            drain_at(world, now);
            assert!(world.queue.is_empty() && notes(world).is_empty(), "{now}");
            assert!(world.log.is_empty() && world.links().is_empty());
        }
    }
}

// REQ-LINEAGE-001: a commit that a ref reaches again is decided, and nothing is noted any more. When it is lost again after that
// its minute begins again.
#[test]
fn a_commit_that_is_reached_again_is_decided() {
    let mut world = lost();
    drain_at(&mut world, 100);
    stands(&mut world, 'A', Standing::Here);
    let mut waits = world.clone();
    drain_at(&mut world, 170);
    assert_eq!(links(&world, 'A'), ["claude-code:one agent"]);
    assert!(world.queue.is_empty() && notes(&world).is_empty());

    // Here it waits for the transcript.
    waits.write(ONE, &(header(ONE, None) + &moment(90)));
    waits.add(1, Body::Session(session(90, ONE, Phase::Start)));
    drain_at(&mut waits, 170);
    assert!(waits.tried().is_decided(&name(11)) && notes(&waits).is_empty());
    stands(&mut waits, 'A', Standing::Unreached);
    for (n, now) in [(2, 180), (3, 239)] {
        let text = waits.transcripts.get_mut(&transcript_of(ONE)).unwrap();
        *text += &moment(91 + n);
        waits.add(n, Body::Session(session(now, ONE, Phase::Stop)));
        drain_at(&mut waits, now);
        assert_eq!(notes(&waits), [(11, 180)]);
        assert!(!waits.tried().is_decided(&name(11)));
    }
    drain_at(&mut waits, 240);
    assert!(waits.queue.is_empty() && notes(&waits).is_empty());
}

// REQ-LINEAGE-001: the pair comes after a drain has found the commit gone. It is decided and passes its session on, by an amend and
// by a rebase, also long after the minute when no drain ran in between.
#[test]
fn a_pair_that_comes_later_passes_the_session_on() {
    for how in [How::Amend, How::Rebase] {
        for now in [100, 159, 5000] {
            let mut world = lost();
            world.made(&id('B'), 101, &[]);
            world.add(12, made(101, 'B', &[]));
            drain_at(&mut world, 100);
            assert!(links(&world, 'B').is_empty() && !world.has_event(12));
            world.add(20, rewrite(now, how, 'A', 'B'));
            drain_at(&mut world, now);
            assert_eq!(links(&world, 'B'), ["claude-code:one rewritten A"]);
            assert!(world.queue.is_empty() && notes(&world).is_empty());
            assert!(world.log.is_empty());
        }
    }
}

// REQ-LINEAGE-001: a drain at work takes the pair that comes while it runs. No later one is needed, because none may come.
#[test]
fn a_later_round_of_the_same_drain_takes_the_pair() {
    let mut world = lost();
    world.made(&id('B'), 101, &[]);
    let round = world.round(Carried::default());
    assert_eq!(notes(&world), [(11, 100)]);
    // Without anything new there is nothing for another round, and one that comes all the same changes nothing.
    assert!(!round.more && round.kept == [name(11)] && !round.is_unread);
    let round = world.round(round.carried);
    assert_eq!((&round.tried, &round.kept), (&None, &vec![name(11)]));
    world.add(20, rewrite(101, How::Amend, 'A', 'B'));
    let round = world.round(round.carried);
    assert!(!round.more && world.queue.is_empty() && notes(&world).is_empty());
    assert_eq!(links(&world, 'B'), ["claude-code:one rewritten A"]);
}

// REQ-LINEAGE-001: two amends in a row, and a drain after each hook of Git, which finds the first and then the second commit gone.
#[test]
fn a_chain_of_amends_keeps_the_session() {
    let mut world = lost();
    drain_at(&mut world, 100);
    world.made(&id('B'), 101, &[]);
    world.add(12, made(101, 'B', &[]));
    stands(&mut world, 'B', Standing::Unreached);
    drain_at(&mut world, 101);
    world.add(20, rewrite(101, How::Amend, 'A', 'B'));
    world.made(&id('C'), 102, &[]);
    drain_at(&mut world, 102);
    assert_eq!(notes(&world), [(12, 101)]);
    world.add(13, made(102, 'C', &[]));
    drain_at(&mut world, 103);
    world.add(21, rewrite(102, How::Amend, 'B', 'C'));
    drain_at(&mut world, 104);
    assert_eq!(links(&world, 'C'), ["claude-code:one rewritten B"]);
    assert!(COMMITS.iter().all(|event| !world.has_event(*event)));
    drain_at(&mut world, 170);
    assert!(world.queue.is_empty() && world.log.is_empty());
}

/// While a rebase was under way somebody amended `A`, and so long after that gave the rebase up with `--quit` and amended `B`: the
/// hook of the new commit starts a drain, and Git has not named the pair yet.
fn amended_again(age: u64) -> World {
    let mut world = lost();
    // The session went on past the last commit, so no commit waits for it.
    world.write(ONE, &(header(ONE, None) + &moment(102 + age)));
    world.made(&id('B'), 101, &[]);
    world.add(12, made(101, 'B', &[]));
    world.add(20, rewrite(101, How::Amend, 'A', 'B'));
    stands(&mut world, 'B', Standing::Unreached);
    world.made(&id('C'), 101 + age, &[]);
    world.add(13, made(101 + age, 'C', &[]));
    drain_at(&mut world, 101 + age);
    world
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.1): a pair whose new commit is gone stays while that commit has a note, however old the
// pair is. Then the pair that Git names a moment later, or most of a minute later, passes the session of the first commit on.
#[test]
fn an_old_pair_stays_while_its_new_commit_is_noted() {
    for age in [0, 60, 61, 3600] {
        for wait in [1, 59] {
            let mut world = amended_again(age);
            let what = format!("{age} {wait}");
            assert_eq!(notes(&world), [(12, 101 + age)], "{what}");
            assert!(world.has_event(20) && !world.has_event(11), "{what}");
            assert!(world.tried().is_decided(&name(20)), "{what}");
            drain_at(&mut world, 101 + age + wait);
            assert!(world.has_event(20) && links(&world, 'C').is_empty());
            world.add(21, rewrite(101 + age, How::Amend, 'B', 'C'));
            drain_at(&mut world, 101 + age + wait);
            assert_eq!(
                links(&world, 'C'),
                ["claude-code:one rewritten B"],
                "{what}"
            );
            assert!(world.queue.is_empty() && world.log.is_empty(), "{what}");
            assert!(notes(&world).is_empty(), "{what}");
        }
    }
}

// REQ-LINEAGE-001: when Git names nothing, the pair goes with the commit and its note a minute after a drain first found the commit
// gone, and not later. Another pair that led to the first one goes with them.
#[test]
fn an_old_pair_goes_with_the_note() {
    for age in [61, 3600] {
        let mut world = amended_again(age);
        let first = commit_id('d', 1);
        for record in world.ledger.plan_link(&first, &key(TWO), time(1)).unwrap() {
            world.ledger.insert(record);
        }
        let earlier = Rewrite {
            at: time(91),
            worktree: path(HERE),
            how: How::Amend,
            pairs: Pairs::new(vec![(first, id('A'))]).unwrap(),
        };
        world.add(19, Body::Rewrite(earlier));
        drain_at(&mut world, 101 + age + 59);
        assert!([12, 19, 20].iter().all(|event| world.has_event(*event)));
        drain_at(&mut world, 101 + age + 60);
        assert!(world.queue.is_empty() && notes(&world).is_empty());
        assert!(world.log.is_empty() && links(&world, 'C').is_empty());
    }
}

// REQ-LINEAGE-001: a ref reaches the new commit again, so it has the session of the first one at once.
#[test]
fn an_old_pair_is_decided_when_its_new_commit_is_reached_again() {
    let mut world = amended_again(3600);
    stands(&mut world, 'B', Standing::Here);
    drain_at(&mut world, 3710);
    assert_eq!(links(&world, 'B'), ["claude-code:one rewritten A"]);
    assert!(world.queue.is_empty() && notes(&world).is_empty());
}

// REQ-LINEAGE-001: no note is needed when a rewrite in the queue says what became of the new commit. While nobody can handle that
// one, because Git is at work or fails, the old pair stays, for as long as that takes.
#[test]
fn an_old_pair_stays_while_a_rewrite_leads_on_from_it() {
    for standing in [Standing::Busy, Standing::Failed(Fault::Git)] {
        let mut world = lost();
        world.made(&id('B'), 101, &[]);
        world.add(20, rewrite(101, How::Amend, 'A', 'B'));
        stands(&mut world, 'B', Standing::Unreached);
        world.made(&id('C'), 102, &[]);
        world.add(21, rewrite(102, How::Amend, 'B', 'C'));
        stands(&mut world, 'C', standing);
        for now in [5000, 9000] {
            drain_at(&mut world, now);
            assert!(world.has_event(20) && world.has_event(21), "{standing:?}");
            assert!(notes(&world).is_empty());
        }
        stands(&mut world, 'C', Standing::Here);
        drain_at(&mut world, 9001);
        assert_eq!(links(&world, 'C'), ["claude-code:one rewritten B"]);
        assert!(world.queue.is_empty());
    }
}

// REQ-LINEAGE-001: the clock went back after the note. The commit does not stay until the noted time has come and gone.
#[test]
fn a_note_of_a_time_to_come_counts_as_now() {
    let mut world = lost();
    drain_at(&mut world, 9000);
    for (now, noted) in [(200, 200), (259, 200)] {
        drain_at(&mut world, now);
        assert_eq!(notes(&world), [(11, noted)]);
    }
    drain_at(&mut world, 260);
    assert!(world.queue.is_empty() && notes(&world).is_empty());
}

// REQ-CAPTURE-008, REQ-NFR-007: a newer version wrote `tried`, so nothing can be noted, and nobody knows how long the commit has
// been gone. It stays until that version drains.
#[test]
fn a_commit_that_cannot_be_noted_stays() {
    let mut world = lost();
    world.tried = br#"{"t":"tried","v":2}"#.to_vec();
    let before = world.tried.clone();
    for now in [100, 200, 9000] {
        drain_at(&mut world, now);
        assert!(world.has_event(11) && world.tried == before && world.log.is_empty());
    }
    world.made(&id('B'), 101, &[]);
    world.add(20, rewrite(9000, How::Amend, 'A', 'B'));
    drain_at(&mut world, 9001);
    assert_eq!(links(&world, 'B'), ["claude-code:one rewritten A"]);
    assert!(world.queue.is_empty() && world.tried == before);
}

// REQ-LINEAGE-001, REQ-CAPTURE-008: while Git is at work in the worktree, or fails, nobody knows how the commit stands. The note
// stays as it is, and goes with the event when that is set aside.
#[test]
fn a_note_stays_while_git_cannot_say_more() {
    let mut world = lost();
    drain_at(&mut world, 100);
    stands(&mut world, 'A', Standing::Busy);
    drain_at(&mut world, 200);
    stands(&mut world, 'A', Standing::Failed(Fault::Git));
    for tries in 1..3 {
        drain_at(&mut world, 200 + tries);
        assert_eq!(
            (notes(&world), world.tried().count(&name(11))),
            (vec![(11, 100)], tries)
        );
    }
    let mut fails = world.clone();
    drain_at(&mut fails, 300);
    assert_eq!((fails.failed.len(), notes(&fails)), (1, Vec::new()));
    stands(&mut world, 'A', Standing::Unreached);
    drain_at(&mut world, 300);
    assert!(world.queue.is_empty() && world.failed.is_empty() && notes(&world).is_empty());
    assert!(world.log.iter().all(|line| line.kind == Kind::Git));
}

// REQ-LINEAGE-001: what Git does not have cannot be decided, whoever names it later, so there is nothing to wait for.
#[test]
fn a_commit_that_git_does_not_have_is_dropped_at_once() {
    for is_noted in [false, true] {
        let mut world = lost();
        if is_noted {
            drain_at(&mut world, 100);
        }
        stands(&mut world, 'A', Standing::Gone);
        drain_at(&mut world, 101);
        assert!(world.queue.is_empty() && notes(&world).is_empty());
    }
}

// REQ-CAPTURE-008, REQ-STORE-007 (ARCHITECTURE section 5.1, step 3): a drain that ends after any of its writes loses neither the
// commit nor its session, whether it noted the commit, found the pair or dropped nothing yet.
#[test]
fn a_drain_that_is_killed_loses_no_commit() {
    let start = lost();
    let mut noted = start.clone();
    drain_at(&mut noted, 100);
    for (is_noted, start) in [(false, start), (true, noted)] {
        for has_pair in [false, true] {
            let mut has_ended = false;
            for writes in 0..40 {
                let mut world = start.clone();
                world.made(&id('B'), 101, &[]);
                if has_pair {
                    world.add(20, rewrite(101, How::Amend, 'A', 'B'));
                }
                world.writes = Some(writes);
                drain_at(&mut world, 102);
                has_ended = world.writes != Some(0);
                world.writes = None;
                if !has_pair {
                    world.add(20, rewrite(101, How::Amend, 'A', 'B'));
                }
                drain_at(&mut world, 103);
                let what = format!("{is_noted} {has_pair} {writes}");
                assert_eq!(
                    links(&world, 'B'),
                    ["claude-code:one rewritten A"],
                    "{what}"
                );
                assert!(world.queue.is_empty() && notes(&world).is_empty(), "{what}");
                if has_ended {
                    break;
                }
            }
            assert!(has_ended);
        }
    }
}

// REQ-CAPTURE-009, REQ-NFR-008: as many of them as a round takes keep no other event from being handled by the same drain.
#[test]
fn commits_that_wait_for_their_pairs_hold_up_no_others() {
    let mut world = World::new(100);
    world.write(ONE, &(header(ONE, None) + &moment(150)));
    for n in 0..=MAX_EVENTS {
        let lost = commit_id('d', n);
        world.made(&lost, 100, &[]);
        world.commits.get_mut(&lost).unwrap().standing = Standing::Unreached;
        world.add(100 + n as u64, Body::Commit(commit(100, &lost, &[])));
    }
    world.made(&id('A'), 100, &[]);
    world.add(100_000, made(100, 'A', &[ONE]));
    world.drain();
    assert_eq!(links(&world, 'A'), ["claude-code:one agent"]);
    assert_eq!(world.queue.len(), MAX_EVENTS + 1);
    let tried = world.tried();
    assert_eq!(tried.unreached().len(), MAX_EVENTS);
    // The one without a note is noted when the others have gone.
    drain_at(&mut world, 160);
    assert_eq!((world.queue.len(), world.tried().unreached().len()), (1, 1));
    drain_at(&mut world, 220);
    assert!(world.queue.is_empty());
}

/// A session that is open when the commit is made: what it still writes in its transcript, in the order of the times, the last one
/// first.
struct Works {
    session: &'static str,
    lines: Vec<String>,
}

impl Works {
    /// One whose start is in the queue.
    fn begin(rng: &mut Rng, world: &mut World, n: u64, session: &'static str) -> Works {
        let mut times: Vec<u64> = (0..5).map(|_| 80 + rng.below(50) as u64).collect();
        times.sort_by_key(|at| std::cmp::Reverse(*at));
        let mut lines = vec![moment(170)];
        lines.extend(times.into_iter().map(|at| match rng.below(2) {
            0 => moment(at),
            _ => edit(at, "x.rs"),
        }));
        world.write(session, &header(session, None));
        world.add(n, Body::Session(self::session(70, session, Phase::Start)));
        Works { session, lines }
    }

    /// It writes a line or all that is left, and the agent says that it stopped or ended.
    fn goes_on(&mut self, world: &mut World, n: u64, is_end: bool) {
        let text = world.transcripts.get_mut(&transcript_of(self.session));
        let text = text.unwrap();
        let count = if is_end { self.lines.len() } else { 1 };
        for _ in 0..count {
            text.push_str(&self.lines.pop().unwrap_or_default());
        }
        let phase = if is_end { Phase::End } else { Phase::Stop };
        world.add(n, Body::Session(session(world.now, self.session, phase)));
    }
}

/// What happens beside the events of the commits.
fn goes_on(rng: &mut Rng, world: &mut World, works: &mut [Works; 2], n: u64) {
    match rng.below(4) {
        0 | 1 => {
            let is_end = rng.below(6) == 0;
            works[rng.below(2)].goes_on(world, n, is_end);
        }
        2 => {
            world.drain();
        }
        _ => {
            // The machine goes off in the middle of a drain.
            world.writes = Some(rng.below(6));
            world.drain();
            world.writes = None;
        }
    }
}

/// The sessions of the new commit at the end. The commit `A`, which can have taken the place of an older one, is amended, and Git
/// tells of the pair at once, or after some of the other events and fewer than 60 seconds. Also whether the event of `A` came after the amend, which no hook of Git does.
fn sessions(seed: u64, size: usize, is_at_once: bool) -> (BTreeSet<String>, bool) {
    let mut rng = Rng::new(seed);
    let mut world = World::new(100);
    world.room = *rng.pick(&[None, None, Some(1)]);
    let markers: &[&[&str]] = &[&[], &[ONE], &[TWO]];
    // The events are not always named in the order in which they came.
    let mut names: Vec<u64> = (1..=60).collect();
    let mut next = move |rng: &mut Rng| names.swap_remove(rng.below(names.len()));
    let mut works =
        [(98, ONE), (99, TWO)].map(|(n, session)| Works::begin(&mut rng, &mut world, n, session));
    world.made(&id('A'), 100, rng.pick(&[&[][..], &["x.rs"]]));
    let first = made(100, 'A', rng.pick(markers));
    let (is_first_late, second) = (rng.below(3) == 0, made(101, 'B', rng.pick(markers)));
    if !is_first_late && rng.below(2) == 0 {
        // `A` took the place of another commit, up to more than a minute before.
        let zero = commit_id('d', 0);
        world.made(&zero, 100, &[]);
        world.commits.get_mut(&zero).unwrap().standing = Standing::Unreached;
        let event = Body::Commit(commit(100, &zero, rng.pick(markers)));
        world.add(next(&mut rng), event);
        let pair = Rewrite {
            at: time(*rng.pick(&[100, 60, 39, 1])),
            worktree: path(HERE),
            how: How::Amend,
            pairs: Pairs::new(vec![(zero, id('A'))]).unwrap(),
        };
        world.add(next(&mut rng), Body::Rewrite(pair));
    }
    let files: &[&str] = rng.pick(&[&[][..], &["x.rs"]]);
    let mut late = vec![(next(&mut rng), second)];
    match is_first_late {
        true => late.push((next(&mut rng), first)),
        false => {
            world.add(next(&mut rng), first);
            for _ in 0..rng.below(size) {
                let n = next(&mut rng);
                goes_on(&mut rng, &mut world, &mut works, n);
            }
        }
    }
    world.made(&id('B'), 101, files);
    stands(&mut world, 'A', Standing::Unreached);
    let how = *rng.pick(&[How::Amend, How::Rebase]);
    let pair = (next(&mut rng), rewrite(101, how, 'A', 'B'));
    late.push(pair.clone());
    if is_at_once {
        world.add(pair.0, pair.1);
    }
    let mut left: usize = 59;
    while !late.is_empty() {
        for _ in 0..rng.below(size) {
            let n = next(&mut rng);
            goes_on(&mut rng, &mut world, &mut works, n);
            let step = rng.below(left + 1).min(rng.below(20));
            left -= step;
            world.now += step as u64;
        }
        let (n, body) = late.swap_remove(rng.below(late.len()));
        if !(is_at_once && n == pair.0) {
            world.add(n, body);
        }
    }
    for (n, one) in (70..).zip(&mut works) {
        one.goes_on(&mut world, n, true);
    }
    world.drain();
    world.now += 61;
    world.drain();
    assert!(world.queue.is_empty() && world.log.is_empty() && notes(&world).is_empty());
    let pairs = world.ledger.pairs_of_commit(&id('B'));
    let pairs = pairs.iter().filter(|pair| !pair.links().is_empty());
    let sessions = pairs.map(|pair| pair.session().as_str().to_string());
    (sessions.collect(), is_first_late)
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.1): in whatever order the events of an amended commit, of the new one and of the pair come,
// and whatever drains run between them, also some that are killed, the new commit has the sessions that it has when the pair is
// there from the start. When the event of the old commit comes last of all, a drain between it and the pair knows of no commit to
// decide, so a pair that comes later can only be better. What the generator does not make: a pair more than 59 seconds after the amend, failures of Git,
// and a marker without the name of a session, which goes to the one that the transcripts speak for when the commit is decided.
#[test]
fn when_the_pair_comes_does_not_matter() {
    let found = std::cell::RefCell::new(BTreeMap::new());
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(5000, 6, case, |(seed, size)| {
        let (at_once, is_first_late) = sessions(*seed, *size, true);
        let (later, _) = sessions(*seed, *size, false);
        *found.borrow_mut().entry(at_once.len()).or_insert(0) += 1;
        later == at_once || (is_first_late && later.is_superset(&at_once))
    });
    // Commits without a session would show nothing.
    let found = found.into_inner();
    assert!(found[&1] > 500 && found[&2] > 500, "{found:?}");
}
