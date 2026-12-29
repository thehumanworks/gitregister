//! A new snapshot of a session is news for every commit that waits for it, whatever caused the capture (ARCHITECTURE
//! sections 5.1 and 5.2).

use register_core::drain::{Carried, Standing};
use register_core::event::{self, Body, Pairs, Phase, Rewrite};
use register_core::ids::CommitId;
use register_core::record;

use crate::events::{
    HERE, ONE, TWO, commit, commit_id, key, name, path, session, time, transcript_of,
};
use crate::format::{edit, header, moment};
use crate::round::stopped;
use crate::support::{Rng, check};
use crate::world::World;

/// The sub-session of `ONE`.
const SUB: &str = "claude-code:sub";

fn made(number: u64) -> CommitId {
    commit_id('a', usize::try_from(number).unwrap())
}

/// Commits number `number` at `at`, as the event of the same number.
fn commits(world: &mut World, number: u64, at: u64, markers: &[&str]) {
    let id = made(number);
    world.made(&id, at, &["src/a.rs"]);
    world.add(number, Body::Commit(commit(at, &id, markers)));
    world.now = at + 1;
}

/// Somebody amended one commit, which became another.
fn amended(old: u64, new: u64) -> Body {
    Body::Rewrite(Rewrite {
        at: time(103),
        worktree: path(HERE),
        how: record::Rewrite::Amend,
        pairs: Pairs::new(vec![(made(old), made(new))]).unwrap(),
    })
}

fn is_linked(world: &World, number: u64, session: &str) -> bool {
    let pair = world.ledger.pair(&made(number), &key(session));
    !pair.links().is_empty()
}

// REQ-LINK-008 (ARCHITECTURE section 5.1, DECISIONS D102): a commit waits for one session, and then another one tells that it
// began before, whose state file cannot be written. What a round captures of it for the next commit is news for the first one all
// the same.
// model: Drain.EveryEventIsDecided (UnwrittenTold)
#[test]
fn a_commit_hears_of_a_session_whose_state_cannot_be_written() {
    for fails in [false, true] {
        let mut world = World::new(100);
        world.write(TWO, &(header(TWO, None) + &moment(80)));
        world.add(1, Body::Session(session(80, TWO, Phase::Start)));
        commits(&mut world, 2, 100, &[]);
        world.drain();
        assert_eq!(left(&world), [2]);
        let wrote = edit(90, "src/a.rs") + &edit(103, "src/a.rs") + &moment(110);
        world.write(ONE, &(header(ONE, None) + &wrote));
        world.add(3, Body::Session(session(85, ONE, Phase::Start)));
        commits(&mut world, 4, 105, &[]);
        world.fail_states(&[ONE], fails);
        world.drain();
        assert!(is_linked(&world, 4, ONE), "{fails}");
        assert!(is_linked(&world, 2, ONE), "{fails}");
    }
}

/// The commits from which the links of a commit to `ONE` were copied.
fn origins(world: &World, number: u64) -> Vec<CommitId> {
    let pair = world.ledger.pair(&made(number), &key(ONE));
    let links = pair.links().iter();
    links.filter_map(|link| link.origin().cloned()).collect()
}

/// The numbers of the events that are left.
fn left(world: &World) -> Vec<u64> {
    (1..20).filter(|number| world.has_event(*number)).collect()
}

/// What the agent of `ONE` has told before the commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    Nothing,
    /// That the session began. A drain looks at its file, because no other event may come.
    Start,
    /// That it stopped, so its next event tells what is new of it. Its transcript is there and was captured.
    Stop,
}

/// Two commits that wait, with these markers. The transcript of the session stops before them, or is not there yet.
fn waiting(told: Told, markers: &[&str]) -> World {
    let mut world = World::new(100);
    if told != Told::Nothing {
        world.add(1, Body::Session(session(90, ONE, Phase::Start)));
    }
    if told == Told::Stop {
        world.write(ONE, &begun());
        world.add(2, stopped(91, ONE));
    }
    for number in [11, 12] {
        commits(&mut world, number, 90 + number, markers);
        world.drain();
    }
    assert_eq!(left(&world), [11, 12]);
    let tried = world.tried();
    assert!(tried.is_decided(&name(11)) && tried.is_decided(&name(12)));
    // Of a session that is open and has no transcript yet the log says so.
    world.log.clear();
    world
}

/// The transcript before the commits.
fn begun() -> String {
    header(ONE, None) + &moment(90)
}

fn transcript(last: u64) -> String {
    begun() + &edit(95, "src/a.rs") + &moment(last)
}

/// The transcript is there, and the commit that the session makes now has a drain that captures it.
fn with_third(mut world: World) -> World {
    world.write(ONE, &transcript(150));
    commits(&mut world, 13, 103, &[ONE]);
    world
}

/// The stop after the last commit, which brings nothing new, and its drain.
fn stop(world: &mut World) {
    world.now = 151;
    world.add(14, stopped(151, ONE));
    world.drain();
}

/// What somebody told of the session, and the markers of the first two commits. One names the session, or only the
/// worktree and the files say something.
const CASES: [(Told, &[&str]); 5] = [
    (Told::Nothing, &[ONE]),
    (Told::Start, &[ONE]),
    (Told::Start, &[]),
    (Told::Stop, &[ONE]),
    (Told::Stop, &[]),
];

// REQ-LINK-001, REQ-LINK-008: three commits in a row. The drain of the last one searches for a session of which nobody has
// told, or looks at it as a candidate.
#[test]
fn a_session_that_a_commit_captured_is_news_for_the_commits_before() {
    for (told, markers) in CASES {
        let mut world = with_third(waiting(told, markers));
        world.drain();
        let after_drain = left(&world);
        stop(&mut world);
        assert_eq!(left(&world), [0; 0], "{told:?} {markers:?}");
        assert!((11..=13).all(|number| is_linked(&world, number, ONE)));
        assert!(world.log.is_empty() && world.trees[&key(ONE)].len() == 1);
        // The snapshot reaches past all of them, so they needed no stop.
        assert_eq!(after_drain, [0; 0], "{told:?} {markers:?}");
    }
}

// REQ-LINK-001, REQ-LINK-008: a commit names a sub-session, which another commit captures with the session that started it.
#[test]
fn a_sub_session_is_news_for_the_commits_that_name_it() {
    let mut world = waiting(Told::Nothing, &[SUB]);
    let sub = header(SUB, Some(ONE)) + &edit(95, "src/a.rs") + &moment(150);
    world.write(SUB, &sub);
    let mut world = with_third(world);
    world.drain();
    // Nothing else has told of it.
    assert_eq!(left(&world), [0; 0]);
    assert!(
        [11, 12]
            .iter()
            .all(|number| is_linked(&world, *number, SUB))
    );
    assert!(is_linked(&world, 13, ONE) && world.log.is_empty());
}

// REQ-LINK-001, REQ-LINK-008: the session that started it works in another worktree, so nothing but the marker of the sub-session
// has to do with the commits that wait.
#[test]
fn a_sub_session_is_news_also_when_its_main_session_works_elsewhere() {
    let mut world = waiting(Told::Nothing, &[SUB]);
    let sub = header(SUB, Some(ONE)) + &edit(95, "src/a.rs") + &moment(150);
    world.write(SUB, &sub);
    world.write(ONE, &transcript(150));
    let id = made(13);
    world.made(&id, 103, &["src/a.rs"]);
    let third = event::Commit {
        worktree: path("/work/other"),
        ..commit(103, &id, &[ONE])
    };
    world.add(13, Body::Commit(third));
    world.now = 104;
    world.drain();
    assert_eq!(left(&world), [0; 0]);
    assert!([11, 12].iter().all(|made| is_linked(&world, *made, SUB)));
    assert!([11, 12].iter().all(|made| !is_linked(&world, *made, ONE)));
    assert!(is_linked(&world, 13, ONE) && world.log.is_empty());
}

// REQ-LINK-001, REQ-STORE-007 (ARCHITECTURE section 5.1, step 3): the drain that captured the session ends after any of its
// writes. The next one decides the commits that waited, also when it is that of a stop which brings nothing new.
#[test]
fn a_drain_that_ends_after_the_capture_leaves_the_news_to_the_next_one() {
    for (told, markers) in CASES {
        let start = with_third(waiting(told, markers));
        let mut has_ended = false;
        for writes in 0..40 {
            let mut world = start.clone();
            world.writes = Some(writes);
            world.drain();
            has_ended = world.writes != Some(0);
            if has_ended {
                break;
            }
            world.writes = None;
            stop(&mut world);
            assert_eq!(left(&world), [0; 0], "{told:?} {markers:?}: {writes}");
            assert!((11..=13).all(|number| is_linked(&world, number, ONE)));
            assert!(world.log.is_empty() && world.trees[&key(ONE)].len() == 1);
        }
        assert!(has_ended);
    }
}

// REQ-LINK-008, REQ-NFR-004: a commit is decided once for a snapshot, and a commit that waits on asks nothing. The transcript
// does not reach past the commits. Also when what is known of the transcripts cannot be written down, so that each round reads
// it again.
#[test]
fn a_snapshot_is_news_once() {
    for cache_fails in [false, true] {
        let mut world = waiting(Told::Stop, &[ONE]);
        world.cache_fails = cache_fails;
        world.write(ONE, &transcript(100));
        commits(&mut world, 13, 103, &[ONE]);
        world.git = 0;
        let rounds = world.drain();
        assert_eq!(left(&world), [11, 12, 13]);
        assert!((11..=13).all(|number| is_linked(&world, number, ONE)));
        // Two questions for each commit: how it stands, and what it changed.
        assert_eq!((rounds.len(), world.git), (2, 6), "{cache_fails}");
        (world.git, world.reads) = (0, Vec::new());
        assert_eq!(world.drain().len(), 1);
        assert_eq!((world.git, world.reads.len()), (0, 0));
    }
}

// REQ-LINK-008, REQ-NFR-004: the user has named secrets, so nothing in `captured/` can say that a transcript is as it was, and each
// drain reads it. What it says is news once all the same, for the commits before it and after it.
#[test]
fn a_transcript_that_is_read_again_is_no_news() {
    let mut world = waiting(Told::Start, &[ONE]);
    world.has_secrets = true;
    world.write(ONE, &transcript(100));
    commits(&mut world, 13, 103, &[ONE]);
    world.drain();
    assert_eq!(left(&world), [11, 12, 13]);
    for n in 14..17 {
        (world.git, world.reads) = (0, Vec::new());
        world.now += 1;
        world.add(n, stopped(world.now, ONE));
        world.drain();
        assert_eq!((world.git, world.reads.len()), (0, 1), "{n}");
        assert_eq!(left(&world), [11, 12, 13]);
    }
    // It has more to say now.
    world.write(ONE, &transcript(150));
    stop(&mut world);
    assert_eq!(left(&world), [0; 0]);
}

// REQ-LINEAGE-001, REQ-CAPTURE-008: an agent amends a commit that waits. The hook of the new commit starts a drain, which
// captures the session before Git names the pair to the other hook. The news is no reason to drop the old commit then.
#[test]
fn news_drops_no_commit_that_was_just_amended() {
    let mut world = waiting(Told::Start, &[]);
    world.write(ONE, &(begun() + &moment(100)));
    world.commits.get_mut(&made(12)).unwrap().standing = Standing::Unreached;
    commits(&mut world, 13, 103, &[ONE]);
    world.drain();
    assert_eq!(left(&world), [11, 12, 13]);
    assert!(world.trees.contains_key(&key(ONE)));
    // The pair is there now, and later the rest of the transcript.
    world.add(15, amended(12, 13));
    world.drain();
    world.write(ONE, &transcript(150));
    stop(&mut world);
    assert_eq!(left(&world), [0; 0]);
    assert_eq!(origins(&world, 13), [made(12)]);
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.1): the pair of the amend can be a moment away until the drain has ended, whatever the
// session tells in the middle of it: nothing, that it stopped, or a longer transcript of which no event says so. Then the next
// drain passes on what the commit is linked to, or keeps it when nobody has named the pair. After a minute it is dropped, as after
// a rebase that was given up.
#[test]
fn a_commit_that_was_just_amended_stays_for_the_next_drain() {
    for (told, grows) in [
        (Told::Stop, false),
        (Told::Stop, true),
        (Told::Start, false),
        (Told::Start, true),
        (Told::Nothing, false),
        (Told::Nothing, true),
    ] {
        for has_pair in [false, true] {
            let what = format!("{told:?} {grows} {has_pair}");
            let is_told = told != Told::Nothing;
            let mut world = waiting(told, &[ONE]);
            world.write(ONE, &(begun() + &moment(100)));
            world.commits.get_mut(&made(12)).unwrap().standing = Standing::Unreached;
            commits(&mut world, 13, 103, &[ONE]);
            let mut round = world.round(Carried::default());
            // Of a session that only began the first round looks at the file, and at every commit that waits for it.
            let is_first = told == Told::Start;
            assert_eq!(round.more, !is_first, "{what}");
            assert!(world.has_event(12), "{what}");
            if grows {
                world.write(ONE, &transcript(150));
                world.now = 151;
                if is_told {
                    world.add(14, stopped(151, ONE));
                }
            }
            round = world.round(round.carried);
            assert!(world.has_event(12), "{what}");
            while round.more {
                round = world.round(round.carried);
            }
            assert!(world.has_event(12), "{what}");
            if has_pair {
                world.add(15, amended(12, 13));
            }
            world.drain();
            assert_eq!(world.has_event(12), !(has_pair && grows), "{what}");
            let expected = has_pair.then(|| made(12));
            assert_eq!(origins(&world, 13), Vec::from_iter(expected), "{what}");
            // The round that looked at it first found it lost.
            let found = if grows && !is_first { 151 } else { 104 };
            for (later, is_kept) in [(59, true), (60, false)] {
                world.now = found + later;
                world.drain();
                let is_kept = (is_kept && !has_pair) || (has_pair && !grows);
                assert_eq!(world.has_event(12), is_kept, "{what} {later}");
            }
        }
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (ARCHITECTURE section 5.1): the same when an event is the news, so that the first round of the
// drain looks at the commit again: the session stopped or ended, and its transcript does not reach past the commit. That event
// is there from the start, or comes when a round of the drain has found nothing new.
#[test]
fn a_commit_that_was_just_amended_stays_when_an_event_is_the_news() {
    for (told, markers) in CASES {
        for (phase, is_later) in [
            (Phase::Stop, false),
            (Phase::End, false),
            (Phase::Stop, true),
        ] {
            for has_pair in [false, true] {
                let what = format!("{told:?} {markers:?} {phase:?} {is_later} {has_pair}");
                let mut world = waiting(told, markers);
                world.commits.get_mut(&made(12)).unwrap().standing = Standing::Unreached;
                // The person who amends it has no marker.
                commits(&mut world, 13, 103, &[]);
                let mut carried = Carried::default();
                if is_later {
                    carried = world.round(carried).carried;
                    assert!(world.has_event(12), "{what}");
                }
                world.write(ONE, &(begun() + &moment(100)));
                world.add(14, Body::Session(session(102, ONE, phase)));
                let mut round = world.round(carried);
                while round.more {
                    round = world.round(round.carried);
                }
                assert!(world.has_event(12) && !world.has_event(14), "{what}");
                assert!(world.trees.contains_key(&key(ONE)), "{what}");
                if has_pair {
                    world.add(15, amended(12, 13));
                }
                world.write(ONE, &transcript(150));
                stop(&mut world);
                // Without the pair it is dropped a minute after the drain at 104 that found it lost.
                assert_eq!(world.has_event(12), !has_pair, "{what}");
                for (now, is_kept) in [(163, !has_pair), (164, false)] {
                    world.now = now;
                    world.drain();
                    assert_eq!(world.has_event(12), is_kept, "{what} {now}");
                }
                // Its first decision gave it the link when the session was known and it has the marker.
                let is_linked_before = told != Told::Nothing && !markers.is_empty();
                let is_linked = is_linked(&world, 12, ONE);
                assert_eq!(is_linked, has_pair || is_linked_before, "{what}");
                let expected = has_pair.then(|| made(12));
                assert_eq!(origins(&world, 13), Vec::from_iter(expected), "{what}");
            }
        }
    }
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.1): whether its day is over or not, a commit that waited and is looked at again stays for
// its minute when nothing reaches it, and no longer.
#[test]
fn a_lost_commit_stays_for_a_minute_also_after_its_day() {
    for now in [101 + 86_400, 103 + 86_400] {
        let mut world = waiting(Told::Start, &[ONE]);
        world.commits.get_mut(&made(12)).unwrap().standing = Standing::Unreached;
        world.now = now;
        world.write(ONE, &(begun() + &moment(100)));
        world.add(14, stopped(now, ONE));
        world.drain();
        for (later, is_kept) in [(0, true), (59, true), (60, false)] {
            world.now = now + later;
            world.drain();
            assert_eq!(world.has_event(12), is_kept, "{now} {later}");
        }
    }
}

// REQ-NFR-004: a commit that was decided with the snapshot in the round that made it is not decided again, and neither is one
// that the session has nothing to do with.
#[test]
fn a_snapshot_is_no_news_for_who_knows_it() {
    let mut world = World::new(100);
    world.write(ONE, &transcript(100));
    // It names a session of which nothing is here, in a directory where the other one does not work.
    let mut other = commit(101, &made(11), &["codex:three"]);
    other.worktree = path("/work/other");
    world.made(&made(11), 101, &["src/a.rs"]);
    world.add(11, Body::Commit(other));
    world.now = 102;
    world.drain();
    assert_eq!(left(&world), [11]);
    commits(&mut world, 13, 103, &[ONE]);
    world.git = 0;
    let rounds = world.drain();
    assert_eq!(left(&world), [11, 13]);
    assert_eq!((rounds.len(), world.git), (1, 2));
    assert!(world.trees.contains_key(&key(ONE)));
}

const THREE: &str = "codex:three";

/// One thing that happens: a transcript grows, a session tells something, somebody commits, time passes, or a drain runs, to its
/// end or not.
fn step(rng: &mut Rng, world: &mut World, n: u64) {
    let one = *rng.pick(&[ONE, TWO, THREE]);
    let now = world.now;
    match rng.below(10) {
        0..=2 => {
            let text = world.transcripts.entry(transcript_of(one));
            let line = match rng.below(2) {
                0 => moment(now),
                _ => edit(now, rng.pick(&["src/a.rs", "b.rs"])),
            };
            *text.or_insert_with(|| header(one, None)) += &line;
        }
        3 => {
            let phase = *rng.pick(&[Phase::Start, Phase::Start, Phase::Stop, Phase::End]);
            world.add(n, Body::Session(session(now, one, phase)));
        }
        4..=6 => {
            let markers: &[&[&str]] = &[&[], &["claude-code"], &[ONE], &[TWO], &[THREE]];
            let id = made(n);
            world.made(&id, now, &[rng.pick(&["src/a.rs", "b.rs"])]);
            world.add(n, Body::Commit(commit(now, &id, rng.pick(markers))));
        }
        7 => world.now += *rng.pick(&[1, 10, 100]),
        8 => {
            world.writes = Some(rng.below(12));
            world.drain();
            world.writes = None;
        }
        _ => {
            world.drain();
        }
    }
}

// REQ-LINK-001, REQ-LINK-008, REQ-CAPTURE-008: however the captures came about and wherever drains ended, once every session has
// told that it stopped nobody has missed any news: a drain that decides every commit again finds nothing more.
#[test]
fn nothing_would_change_if_every_commit_were_decided_again() {
    let case = |rng: &mut Rng, size| (rng.next(), size);
    check(3000, 40, case, |(seed, size)| {
        let mut rng = Rng::new(*seed);
        let mut world = World::new(200);
        world.room = *rng.pick(&[None, None, Some(1)]);
        world.cache_fails = rng.below(8) == 0;
        for n in 0..*size as u64 {
            step(&mut rng, &mut world, n + 1);
        }
        for (n, one) in (100..).zip([ONE, TWO, THREE]) {
            let text = world.transcripts.entry(transcript_of(one));
            text.or_insert_with(|| header(one, None));
            world.add(n, stopped(world.now, one));
        }
        world.drain();
        let mut other = world.clone();
        other.tried = Vec::new();
        other.drain();
        world.links() == other.links() && world.queue == other.queue
    });
}

// REQ-CAPTURE-009, REQ-NFR-004, REQ-LINK-008: S made a commit, but only Z is known to work here.
// The first event of S, or the marker of another commit, puts the earlier capture to use once.
// model: Drain.NoLinkIsLate, Drain.QuietQueueIsDecided (FirstStart, FirstStop, FirstNamed)
#[test]
fn the_first_event_of_an_imported_session_is_news_once() {
    use register_core::drain::round::Directory;

    for (first, imported, has_facts) in [
        (Some(Phase::Start), true, true),
        (Some(Phase::Stop), true, true),
        (None, true, true),
        (None, true, false),
        (Some(Phase::Start), false, false),
    ] {
        let mut world = World::new(151);
        world.write(ONE, &transcript(150));
        if imported {
            // Keep the capture without a session event, as after an import or a scan.
            world.add(1, stopped(150, ONE));
            world.drain();
            let id = key(ONE).id().clone();
            assert!(
                world
                    .states
                    .remove(&(Directory::Sessions, id.clone()))
                    .is_some()
            );
            assert!(
                world
                    .states
                    .contains_key(&(Directory::Captured, id.clone()))
            );
            // A plain import has no facts cache. The same snapshot can also be known from a scan.
            if !has_facts {
                world.states.remove(&(Directory::Facts, id));
            }
        }
        world.write(TWO, &(header(TWO, None) + &moment(80)));
        world.add(2, Body::Session(session(80, TWO, Phase::Start)));
        commits(&mut world, 3, 100, &[]);
        world.now = 152;
        world.drain();
        assert_eq!(left(&world), [3]);
        assert!(world.tried().is_decided(&name(3)));
        assert!(!is_linked(&world, 3, ONE));
        world.git = 0;
        match first {
            Some(phase) => world.add(4, Body::Session(session(90, ONE, phase))),
            None => commits(&mut world, 4, 105, &[ONE]),
        }
        world.now = 153;
        world.drain();
        assert_eq!(is_linked(&world, 3, ONE), imported, "{first:?}");
        if !imported {
            assert_eq!(world.git, 0);
        }
        assert!(world.has_event(3));
        world.reads.clear();
        world.git = 0;
        world.drain();
        assert!(world.reads.is_empty(), "{first:?} {imported}");
        assert_eq!(world.git, 0, "{first:?} {imported}");
    }
}
