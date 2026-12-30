//! `transcript --fetch` against a remote that has something else at each connection (DECISIONS D93 point 5): the promises of the
//! model `sharing/OnDemand.tla`, over the orders of the audit and over generated ones.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::served::*;
use super::world::*;
use crate::git;
use crate::processes::gits;
use crate::random::Rng;
use crate::sync::session_name;

/// What the second clone has of the session at the start, beside its knowledge of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    Nothing,
    /// The old state, under the name of the remote.
    Kept,
    /// The old state, as its own.
    Own,
    /// The old state among the code, where somebody fetched it by hand.
    Code,
    /// The new state there.
    CodeHasNew,
    /// A part of the new state there.
    CodeHasPart,
    /// The new state in the store without a ref, from a run that was killed.
    Loose,
}

const STARTS: [Start; 7] = [
    Start::Nothing,
    Start::Kept,
    Start::Own,
    Start::Code,
    Start::CodeHasNew,
    Start::CodeHasPart,
    Start::Loose,
];

impl Start {
    /// Brings the second clone there. It asks for the session only while it lacks a state that it knows of.
    fn makes(self, served: &Served) {
        let (store, code) = (served.two.b.store(), &served.two.b.code);
        let remote = served.two.remote.as_str();
        let name = session_name(SESSION);
        let by_hand = format!("{name}:refs/by-hand/one");
        let state = match self {
            Start::Nothing => return,
            Start::Kept | Start::Own | Start::Code => OLD,
            _ => NEW,
        };
        served.remote.has(Some(state), &[Add::Entry]);
        let own = format!("{name}:{name}");
        let kept = format!("{name}:{}", kept_as("origin", SESSION));
        let (place, args) = match self {
            Start::Kept => (&store, vec![remote, &kept]),
            Start::Own => (&store, vec![remote, &own]),
            Start::Loose => (&store, vec!["--no-write-fetch-head", remote, &name]),
            Start::CodeHasPart => {
                git(remote, &["config", "uploadpack.allowFilter", "true"]);
                (code, vec!["--filter=blob:none", "origin", &by_hand])
            }
            _ => (code, vec!["origin", &by_hand]),
        };
        git(place, &[&["fetch", "-q"], &args[..]].concat());
    }
}

fn is_whole() -> bool {
    std::env::var("GITREGISTER_TESTS").is_ok_and(|which| which == "whole")
}

/// Runs the 64 orders of the audit from one state of the clone with protocols 0 and 2, or some of them in the fast gate: another
/// state of the four at each command that asks the remote, and from the start again after the third.
#[track_caller]
fn nothing_stays(start: Start, turn: usize) {
    let served = Served::new(gits()[0].clone());
    served.remote.has(Some(OLD), &[Add::Entry]);
    served.fetches();
    start.makes(&served);
    let saved = served.saves("saved");
    let mut wrong = Vec::new();
    let mut runs = 0;
    for number in 0..128 {
        let (protocol, order) = (number / 64 * 2, number % 64);
        let schedule = [order / 16, order / 4 % 4, order % 4];
        // A child of what the look saw; another state for the fetch alone; and the new state all the time.
        let is_known = matches!(schedule, [1, 3, 0] | [0, 1..=3, 0] | [1, 1, 1]);
        if !(is_whole() || is_known || order % 16 == turn + protocol) {
            continue;
        }
        runs += 1;
        served.restores(&saved);
        served.speaks(protocol);
        served.remote.has(Some(schedule[0]), &[Add::Entry]);
        let steps = schedule.iter().cycle().take(40).map(|state| Step {
            to: Some(Some(*state)),
            ..Step::default()
        });
        let run = served.runs(vec![Add::Entry], steps.collect(), None);
        let (left, kept) = (served.left().len(), served.kept());
        let is_right = left == 0
            && !holds(&served.two.b, FALSE)
            && !matches!(kept, Some(FOREIGN | CHILD))
            && run.ran.status == if kept == Some(NEW) { 0 } else { 2 };
        if !is_right {
            let status = run.ran.status;
            wrong.push(format!(
                "protocol {protocol} {schedule:?}: status {status} left {left} kept {kept:?}"
            ));
        }
    }
    assert!(runs >= 14, "{runs}");
    assert!(wrong.is_empty(), "{start:?}, {runs} runs: {wrong:#?}");
}

// REQ-SYNC-006, REQ-SYNC-007, DECISIONS D93: the clone has the old state as one of the remote.
// model: OnDemand.NothingStaysWithoutARef
#[test]
fn nothing_stays_beside_a_kept_state() {
    nothing_stays(Start::Kept, 1);
}

// REQ-SYNC-006, REQ-SYNC-007, DECISIONS D93: as its own.
// model: OnDemand.NothingStaysWithoutARef
#[test]
fn nothing_stays_beside_an_own_state() {
    nothing_stays(Start::Own, 3);
}

// REQ-SYNC-006, REQ-SYNC-007, DECISIONS D93: not at all.
// model: OnDemand.NothingStaysWithoutARef
#[test]
fn nothing_stays_in_a_clone_without_a_state() {
    nothing_stays(Start::Nothing, 5);
}

// REQ-SYNC-006, REQ-SYNC-007, DECISIONS D93: only among the code, where somebody fetched it by hand.
// model: OnDemand.NothingStaysWithoutARef
#[test]
fn nothing_stays_beside_a_state_among_the_code() {
    nothing_stays(Start::Code, 7);
}

// REQ-SYNC-007, REQ-NFR-004, DECISIONS D93: what each start costs when the remote stands still, in connections and packs. What the store
// has whole by itself is not asked for, and needs no second look. What only the code repository has is copied. Of a part of it
// everything is fetched.
#[test]
fn a_transcript_costs_the_connections_that_it_needs() {
    for git_program in gits() {
        let world = World::new(git_program);
        for begun in world.begun.iter().filter(|begun| begun.knows) {
            for protocol in [0, 2] {
                world.served.restores(&begun.saved);
                world.served.speaks(protocol);
                world.served.remote.has(Some(NEW), &[Add::Entry]);
                let run = world.served.runs(vec![Add::Entry], Vec::new(), None);
                assert_eq!((run.ran.status, run.ran.err.as_str()), (0, ""));
                let expected = match begun.start {
                    Start::Loose => (1, 0),
                    Start::CodeHasNew => (2, 0),
                    _ => (3, 1),
                };
                let cost = (run.connections, run.packs);
                assert_eq!(cost, expected, "{:?} {protocol}", begun.start);
                assert_eq!(world.served.left(), BTreeSet::new());
            }
        }
    }
}

/// What others do to the remote during a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mood {
    /// The ref stands still, and the ledger moves.
    Calm,
    /// They do what they can.
    Busy,
    /// Connections fail too.
    Broken,
    /// The process is killed.
    Killed,
}

fn step(rng: &mut Rng, mood: Mood, number: u8) -> Step {
    let to = match rng.below(18) {
        _ if mood == Mood::Calm => None,
        0 => Some(Some(OLD)),
        1 | 2 => Some(Some(NEW)),
        3 => Some(Some(FOREIGN)),
        4 => Some(Some(CHILD)),
        5 => Some(None),
        _ => None,
    };
    let adds = match rng.below(12) {
        0..=2 => vec![Add::Record(number)],
        3 => vec![Add::Entry],
        4 => vec![Add::PurgeOther],
        5 if mood != Mood::Calm => vec![Add::Purge],
        _ => vec![],
    };
    let wrong = match rng.below(12) {
        _ if mood != Mood::Broken => Wrong::Nothing,
        0 => Wrong::Silent,
        1 | 2 => Wrong::Hollow,
        3 => Wrong::Another([OLD, NEW, FOREIGN][rng.below(3)]),
        4 => Wrong::Late([OLD, NEW, FOREIGN, CHILD][rng.below(4)]),
        _ => Wrong::Nothing,
    };
    Step { to, adds, wrong }
}

/// The second clone at one of its starts.
struct Begun {
    start: Start,
    /// Whether it knows the entry of the new state.
    knows: bool,
    /// What no ref leads to.
    left: BTreeSet<String>,
    saved: String,
}

struct World {
    served: Served,
    begun: Vec<Begun>,
    /// What the command prints for the old and for the new state.
    texts: [String; 2],
}

/// The error is the promise that is broken.
fn is(promise: &str, holds: bool) -> Result<(), String> {
    holds.then_some(()).ok_or(promise.to_string())
}

impl World {
    fn new(git_program: PathBuf) -> World {
        let served = Served::new(git_program);
        let first = served.saves("first");
        let mut begun = Vec::new();
        for start in STARTS {
            for knows in [true, false] {
                if !knows && matches!(start, Start::Kept | Start::Own) {
                    // The clone has all that it knows of, and asks nobody.
                    continue;
                }
                served.restores(&first);
                let entry = [Add::Entry];
                let adds = if knows { &entry[..] } else { &[] };
                served.remote.has(Some(OLD), adds);
                served.fetches();
                start.makes(&served);
                let saved = served.saves(&format!("{start:?}-{knows}"));
                begun.push(Begun {
                    start,
                    knows,
                    left: served.left(),
                    saved,
                });
            }
        }
        let texts = [(OLD, vec![]), (NEW, vec![Add::Entry])].map(|(state, adds)| {
            served.restores(&first);
            served.remote.has(Some(state), &adds);
            let run = served.runs(adds, Vec::new(), None);
            assert_eq!((run.ran.status, run.ran.err.as_str()), (0, ""));
            run.ran.out
        });
        World {
            served,
            begun,
            texts,
        }
    }

    /// Asks every promise of the model after a run that came to its end. `calm` is the state of the remote, when its ref stood
    /// still and nothing failed. Gives how the run ended, in a word.
    fn keeps(&self, begun: &Begun, run: &Run, calm: Option<usize>) -> Result<&'static str, String> {
        let served = &self.served;
        let (ran, looks, kept) = (&run.ran, run.looks(), served.kept());
        // ItEnds: in a try the remote is looked at twice, or once more when a fetch failed.
        is("it ends", looks.len() <= 3 * 5)?;
        let last = *looks.last().ok_or("it looks")?;
        let said = |words: &str| ran.err.contains(words);
        let has = |add: Add| last.adds.contains(&add);
        let knows_new = begun.knows || has(Add::Entry);
        let has_kept = ran.status == 0
            || said("origin: has only an older state")
            || said("origin: has another state");
        is(
            "it ends with a status",
            [0, 2].contains(&ran.status) && !said("may still be"),
        )?;
        // RefsLeadToWhatIsThere
        let stored = served.stored();
        let is_there = kept.is_none_or(|kept| served.objects(&[kept]).is_subset(&stored));
        is("the ref leads to a whole state", is_there)?;

        // OnlyWhatWasJudgedIsKept
        let is_honest = !matches!(kept, Some(FOREIGN | CHILD));
        is("no falsified state is kept", is_honest)?;
        let is_text = match ran.status {
            0 => kept.is_some_and(|kept| ran.out == self.texts[kept]),
            _ => ran.out.is_empty(),
        };
        is("it prints what it kept", is_text)?;
        if has_kept {
            is("it is described", kept == Some(OLD) || knows_new)?;
            let is_older = kept == Some(OLD) && knows_new;
            is(
                "an old state is not shown as the current one",
                (ran.status == 2) == is_older,
            )?;
            // WhatIsKeptWasStillThere, NothingPurgedIsKept
            is("it was still there", kept.is_some() && last.state == kept)?;
            is("it was not purged", !has(Add::Purge))?;
        } else {
            let before = (begun.start == Start::Kept).then_some(OLD);
            let is_as_before = kept == before || (kept.is_none() && has(Add::Purge));
            is("nothing is kept", is_as_before)?;
        }

        // NothingStaysWithoutARef. What lay there before is not the command's.
        let is_clean = served.left().is_subset(&begun.left);
        is("nothing stays without a ref", is_clean)?;
        // WhatIsPurgedHereStaysAway
        let is_purged = said("was purged");
        let all = served.objects(&[OLD, NEW, FOREIGN, CHILD]);
        is(
            "what is purged here stays away",
            !is_purged || all.is_disjoint(&stored),
        )?;

        // EndsMerge
        is("a merge that was cut is ended", !is_cut(&served.two.b))?;

        // ItSaysWhatIs, NoHonestTranscriptIsRefused
        let has_failed = run.had.iter().any(|had| had.wrong != Wrong::Nothing);
        let differ = |two: &[Had]| (two[0].state, &two[0].adds) != (two[1].state, &two[1].adds);
        let has_moved = run.had.windows(2).any(differ);
        // With protocol 0 a remote refuses a commit that no ref has, also when the ref is back a moment later.
        let was_away = |had: &Had| !had.is_look && had.state != last.state;
        let is_refused = run.had.iter().any(was_away);
        // What lacks its entry is refused only when two looks in a row saw the same.
        let stood_still = match looks.as_slice() {
            [.., one, other] => (one.state, &one.adds) == (other.state, &other.adds),
            _ => false,
        };
        let is_undescribed = last.state == Some(NEW) && !knows_new && stood_still;
        let phrases = [
            ("kept", has_kept, true),
            (
                "no such ref",
                said("origin: no such ref"),
                last.state.is_none(),
            ),
            ("purged", is_purged, has(Add::Purge)),
            (
                "refused",
                said("origin: refused"),
                matches!(last.state, Some(FOREIGN | CHILD)) || is_undescribed,
            ),
            (
                "changed",
                said("origin: it was changed by others at each of 5 tries"),
                has_moved || has_failed,
            ),
            (
                "failed",
                said("origin: incomplete") || said("origin: unreachable"),
                has_failed || is_refused,
            ),
        ];
        for (word, is_said, is_so) in phrases {
            is(&format!("{word} is said when it is so"), !is_said || is_so)?;
        }
        // AnHonestTranscriptComes
        is(
            "an honest transcript comes",
            calm.is_none() || (has_kept && kept == calm),
        )?;
        let word = phrases.into_iter().find(|(_, is_said, _)| *is_said);
        word.map(|(word, ..)| word)
            .ok_or("it says how it ended".to_string())
    }

    /// The same after a run that was killed: when the tombstone reaches this clone, nothing of the session is in it.
    fn keeps_after_a_kill(&self, run: &Run) -> Result<&'static str, String> {
        let served = &self.served;
        let is_honest = !matches!(served.kept(), Some(FOREIGN | CHILD));
        is("no falsified state is kept", is_honest)?;
        // Nothing is missing.
        served.left();
        let last = run.had.last();
        let mut adds = last.map_or(vec![Add::Entry], |had| had.adds.clone());
        if !adds.contains(&Add::Purge) {
            adds.push(Add::Purge);
        }
        served.remote.has(None, &adds);
        let ran = served.two.run(&served.two.b, &["fetch"]);
        is(
            &format!("the next fetch ends: {}", ran.err),
            ran.status == 0,
        )?;
        let all = served.objects(&[OLD, NEW, FOREIGN, CHILD]);
        is("what is purged goes", all.is_disjoint(&served.stored()))?;
        Ok("killed")
    }
}

// REQ-SYNC-005, REQ-SYNC-006, REQ-SYNC-007, REQ-PRIV-002, REQ-NFR-009, DECISIONS D93: whatever others do to the remote before each time
// that it is asked, whatever goes wrong with its answers, and whenever another program of the clone is cut in its merge: what is kept was judged and was still there, nothing else stays, what
// is said is so, and a transcript whose ref stands still comes.
// model: OnDemand.OnlyWhatWasJudgedIsKept, OnDemand.NothingStaysWithoutARef, OnDemand.WhatIsKeptWasStillThere
// model: OnDemand.NothingPurgedIsKept, OnDemand.WhatIsPurgedHereStaysAway, OnDemand.RefsLeadToWhatIsThere
// model: OnDemand.NoHonestTranscriptIsRefused, OnDemand.AnHonestTranscriptComes, OnDemand.ItSaysWhatIs, OnDemand.ItEnds
#[test]
fn every_order_of_a_remote_keeps_the_promises() {
    let mut ends = BTreeMap::new();
    let mut has_ended = 0;
    let each = if is_whole() { 300 } else { 30 };
    let all = gits();
    for (number, git_program) in all.iter().enumerate() {
        let world = World::new(git_program.clone());
        let served = &world.served;
        for run in 0..each {
            let seed = (run * all.len() + number) as u64;
            let mut rng = Rng::new(seed);
            let begun = &world.begun[run % world.begun.len()];
            let mood = match rng.below(6) {
                0 => Mood::Calm,
                1..=3 => Mood::Busy,
                4 => Mood::Broken,
                _ => Mood::Killed,
            };
            let protocol = 2 * rng.below(2);
            let has_entry = begun.knows || rng.below(2) == 0;
            let adds = if has_entry { vec![Add::Entry] } else { vec![] };
            let state = match rng.below(8) {
                0 if mood != Mood::Calm => None,
                1 if mood != Mood::Calm => Some(FOREIGN),
                2 | 3 => Some(OLD),
                _ if mood == Mood::Calm && !has_entry => Some(OLD),
                _ => Some(NEW),
            };
            served.restores(&begun.saved);
            served.speaks(protocol);
            served.remote.has(state, &adds);
            let steps = (0..30).map(|number| step(&mut rng, mood, number));
            let steps = steps.collect();
            let killed_at = (mood == Mood::Killed).then(|| 1 + rng.below(160));
            let cuts: BTreeSet<usize> = (0..8).filter(|_| rng.below(6) == 0).collect();
            let told = format!(
                "seed {seed} {mood:?} {:?} knows {} protocol {protocol} from {state:?} {adds:?} killed at {killed_at:?} cut at {cuts:?}",
                begun.start, begun.knows
            );
            served.cuts.replace(cuts);
            let ran = served.runs(adds, steps, killed_at);
            has_ended += usize::from(ran.ran.err.contains("cut short while it merged"));
            // A run that was over before its kill is as any other.
            let kept = match killed_at.is_some() && ran.ran.status != 0 {
                true => world.keeps_after_a_kill(&ran),
                false => world.keeps(begun, &ran, state.filter(|_| mood == Mood::Calm)),
            };
            match kept {
                Ok(word) => *ends.entry(word).or_insert(0) += 1,
                Err(promise) => {
                    let had: String = ran.had.iter().map(|had| format!("{had:?}\n")).collect();
                    panic!("{promise}: {told}\n{had}{}", ran.ran.err)
                }
            }
        }
    }
    eprintln!("{ends:?}, {has_ended} ended a merge that was cut");
    assert!(has_ended > 0);
    for word in [
        "kept",
        "purged",
        "refused",
        "no such ref",
        "failed",
        "killed",
    ] {
        assert!(ends.contains_key(word), "{word}: {ends:?}");
    }
}

// REQ-PRIV-002, REQ-SYNC-007. Reuse the locked generator and real protocols with unlocked writers.
// A failed attempt can leave objects. The answer must tell the person how they go.
// model: OnDemand.ItEnds
// model: OnDemand.WhatIsPurgedHereHasNoRef
// model: OnDemand.WhatStaysIsNamed
#[test]
fn a_fetch_without_locks_says_that_unreachable_objects_stay() {
    for program in gits() {
        let world = World::new(program);
        let served = &world.served;
        let mut left = 0;
        for run in 0..if is_whole() { 160 } else { 16 } {
            let mut rng = Rng::new(77 + run as u64);
            let begun = &world.begun[run % world.begun.len()];
            served.restores(&begun.saved);
            served.speaks(2 * (run % 2));
            let state = [FOREIGN, OLD, CHILD, NEW][run % 4];
            let mood = [Mood::Calm, Mood::Broken, Mood::Calm, Mood::Busy][run % 4];
            let adds = vec![Add::Entry];
            served.remote.has(Some(state), &adds);
            let steps = (0..30).map(|number| step(&mut rng, mood, number)).collect();
            let result = served.runs_in(adds, steps, None, true);
            let ran = &result.ran;
            assert!(result.looks().len() <= 3 * 5);
            let kept = served.kept();
            assert!(!matches!(kept, Some(FOREIGN | CHILD)), "{run}: {ran:?}");
            if ran.err.contains("was purged") {
                assert!(kept.is_none(), "{run}: {ran:?}");
            }
            if !served.left().is_subset(&begun.left) {
                assert_eq!(ran.status, 2, "{run}: {ran:?}");
                assert!(
                    ran.err.contains("repair --nothing-running"),
                    "{run}: {ran:?}"
                );
                left += 1;
            }
        }
        assert!(left > 0);
    }
}

// REQ-SYNC-007. Reader one has just seen the old state. It stays reachable under the clone's
// own ref. Another reader sees the new state and actually fetches and publishes it. The first
// reader must take a new look even though it could keep the old state without fetching anything.
// model: OnDemand.NoReaderIsUndone
#[test]
fn a_reader_that_finishes_late_does_not_undo_a_second_reader() {
    use crate::run_on;
    for program in gits() {
        let served = Served::new(program);
        served.remote.has(Some(OLD), &[Add::Entry]);
        served.fetches();
        Start::Own.makes(&served);
        let expected = served.two.a.ok(&READ);
        let before = served.saves("before-either-reader");
        for without_locks in [false, true] {
            for also_kept in [false, true] {
                served.restores(&before);
                served.remote.has(Some(OLD), &[Add::Entry]);
                if also_kept {
                    Start::Kept.makes(&served);
                }
                assert_eq!(served.kept(), also_kept.then_some(OLD));
                let mut first = served.two.machine(&served.two.b);
                first.without_locks = without_locks;
                let remote = served.remote.clone();
                let mut second = served.two.machine(&served.two.b);
                second.without_locks = without_locks;
                let shown = expected.clone();
                let mut moved = false;
                first.after_look = Some(Box::new(move || {
                    if !moved {
                        moved = true;
                        remote.has(Some(NEW), &[Add::Entry]);
                        let ran = run_on(&FETCH, &mut second);
                        assert_eq!(ran.status, 0, "second reader: {ran:?}");
                        assert_eq!(ran.out, shown);
                        assert!(second.git.iter().any(|git| git.contains(" fetch ")));
                    }
                }));
                let ran = run_on(&FETCH, &mut first);
                assert_eq!(served.kept(), Some(NEW), "first reader: {ran:?}");
                assert_eq!(ran.status, 0, "first reader: {ran:?}");
                assert_eq!(ran.out, expected);
                assert!(served.left().is_empty());
                assert_eq!(
                    first
                        .git
                        .iter()
                        .filter(|git| git.contains("ls-remote"))
                        .count(),
                    2,
                    "{:#?}",
                    first.git
                );
                assert!(!first.git.iter().any(|git| git.contains(" fetch ")));
            }
        }
    }
}

// REQ-SYNC-007, REQ-PRIV-002. The clone's own ref can stop keeping the old state
// just before the reader replaces the remote copy. Without locks it must say what stays.
// model: OnDemand.WhatStaysIsNamed
#[test]
fn a_replacement_without_locks_checks_what_still_keeps_the_old_state() {
    for program in gits() {
        let served = Served::new(program);
        served.remote.has(Some(OLD), &[Add::Entry]);
        served.fetches();
        Start::Own.makes(&served);
        Start::Kept.makes(&served);
        served.remote.has(Some(NEW), &[Add::Entry]);
        let mut reader = served.two.machine(&served.two.b);
        reader.without_locks = true;
        let store = served.two.b.store();
        reader.before_git = Some(Box::new(move |args| {
            if args.contains(&"update-ref") {
                git(&store, &["update-ref", "-d", &session_name(SESSION)]);
            }
        }));
        let ran = crate::run_on(&FETCH, &mut reader);
        assert_eq!(served.kept(), Some(NEW));
        assert!(served.left().contains(served.commit(OLD)));
        assert_eq!(ran.out, served.two.a.ok(&READ));
        assert_eq!(ran.status, 2, "{ran:?}");
        assert!(ran.err.contains("repair --nothing-running"), "{ran:?}");
    }
}
