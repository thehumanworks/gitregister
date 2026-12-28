//! The scenarios of the model of the queue and the drain (`verification/models/drain/Drain.tla`) in which the rules broke a
//! promise before DECISIONS D73, D82 and D92, each under its name there: with real Git, real files, and the steps in the order of
//! the model.

use std::fs::{self, OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;

use register_cli::drain::{Purpose, drain};
use register_core::drain::MAX_EVENTS;
use register_core::event::{Event, Phase};
use register_core::ids::{CommitId, SessionKey};
use register_core::json::Json;

use super::commits::{BEGIN, commit_in, made};
use super::ends::{bound, large, line, of_sub_agent, session as key, with_sub_agent};
use super::turns::{NOT_READ, begin_again, gives_way, sign_of};
use super::waiting::{DAY, at};
use super::{
    CLAUDE, CLAUDE_ID, CLAUDE_SUB, CODEX, CODEX_ID, CODEX_SUB, CODEX_SUB_ID, before_the_calls,
    claude, codex, name, spoke,
};
use crate::disturbed::{Disturbed, Fault};
use crate::{Fixture, copy, git, real, run_on, take};

// REQ-REDACT-003, REQ-CAPTURE-009 (ARCHITECTURE section 5.1, DECISIONS D73): the user has named a secret. One turn of a drain
// stores a session, has no room for its sub-agent and gives way, and the user names one more secret. No event has come when the
// next turn begins. In it the session stops, with nothing new in its transcript. What the first turn stored was captured without
// the new secret, so it does not do for that event. The snapshot from before stays beside the new one until `scrub`.
// model: Drain.NoEventIsLost (BetweenSecrets)
#[test]
fn between_secrets() {
    const SECRETS: [&str; 2] = ["the-first-secret", "the-second-secret"];
    let (fixture, transcript) = with_sub_agent();
    fixture.configure("register.redact.literal", SECRETS[0]);
    let mut file = OpenOptions::new().append(true).open(&transcript).unwrap();
    let said = line('a', &fixture.code, 2, &SECRETS.join(" and "));
    file.write_all(said.as_bytes()).unwrap();
    let fixture = Rc::new(fixture);
    let mut machine = at(&fixture, 10);
    let (of, mut rounds) = (Rc::clone(&fixture), 0);
    machine.meanwhile = Some(Box::new(move || {
        rounds += 1;
        match rounds {
            1 => {
                let add = ["config", "--add", "register.redact.literal", SECRETS[1]];
                git(&of.code, &add);
            }
            2 => of.says(2, 4, Phase::Stop, 'a', &of.code),
            _ => {}
        }
    }));
    gives_way(&mut machine, &fixture, &[1], || ());
    fixture.drain_with(&mut machine);
    assert!(machine.pauses >= 3, "it gave way");
    drop(machine);
    // What had no room in the first drain has it in the next one.
    fixture.drain_with(&mut at(&fixture, 20));
    assert_eq!(fixture.queued(), [""; 0]);
    let stored = fixture.stored(&key('a'));
    assert!(stored.iter().all(|text| !text.contains(SECRETS[0])));
    assert!(stored.iter().any(|text| !text.contains(SECRETS[1])));
}

// REQ-CAPTURE-009, REQ-QUERY-006 (ARCHITECTURE section 5.1, DECISIONS D73): somebody asks for the sessions. A round has room
// for one of them and not for its sub-agent beside it. In each round both write on, another session begins, and a person makes a
// commit in a second worktree. The command leaves the events alone that came after its first look, so it ends, and it says that
// events wait.
// model: Drain.ADrainEnds, Drain.AnAnswerSaysWhatItLacks (LateStarts)
#[test]
fn late_starts() {
    let (fixture, transcript) = with_sub_agent();
    let side = fixture.dir.at("side");
    git(&fixture.code, &["worktree", "add", "-q", &side, "side"]);
    let sub = of_sub_agent(&fixture);
    let fixture = Rc::new(fixture);
    let mut machine = at(&fixture, 10);
    machine.drains = true;
    let (of, mut rounds) = (Rc::clone(&fixture), 0);
    write_on(&mut machine, &fixture, &[&transcript, &sub], move || {
        rounds += 1;
        of.says(2 * rounds, 4, Phase::Start, 'b', &of.code);
        of.made_by(2 * rounds + 1, 4, &side, None);
    });
    // The queue of its first look: one event, of a session with a sub-agent.
    bound(&mut machine, (1, 2));
    let done = drain(&mut &mut machine, &fixture.layout(), Purpose::Answer).unwrap();
    assert_eq!((done.rounds, done.is_unread), (3, true));
    assert_eq!(fixture.queued(), (1..=7).map(name).collect::<Vec<_>>());
    assert!(!fixture.states().iter().any(|state| state.contains("b1e6")));

    // The next command finds those too, and does them. Again it leaves what comes later.
    bound(&mut machine, (7, 3));
    let ran = run_on(&["sessions", "--json"], &mut machine);
    assert_eq!((ran.status, ran.err.lines().count()), (0, 1));
    assert!(ran.err.contains(NOT_READ), "{}", ran.err);
    assert_eq!(ran.json().get("queueNotRead"), Some(&Json::Bool(true)));
    let left = fixture.queued();
    assert!(left.contains(&name(1)) && left.len() > 1, "{left:?}");
    assert!(
        (2..=7).all(|number| !left.contains(&name(number))),
        "{left:?}"
    );

    // Everybody is quiet, and the next drain does it all.
    machine.meanwhile = None;
    bound(&mut machine, (left.len(), 3));
    let done = drain(&mut &mut machine, &fixture.layout(), Purpose::Answer).unwrap();
    assert!(!done.is_unread);
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-LINK-008, REQ-CAPTURE-001, REQ-STORE-007 (ARCHITECTURE section 5.1, step 3, DECISIONS D73): an agent without hooks made a
// commit whose marker names it, and its transcript does not reach that far yet. The drain ends after any of its writes, also
// between `tried` and `captured/`, or cannot write `captured/` or `facts/`. When the transcript has grown, the next drain
// captures it and settles the commit.
// model: Drain.QuietQueueIsDecided (Silent)
#[test]
fn silent() {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(60, &["x"]);
    let place = format!("p/{CLAUDE_ID}.jsonl");
    let text = fixture.told(CLAUDE, &commit);
    let begun = before_the_calls(&text);
    let transcript = fixture.place(&place, begun);
    let markers = [("claude-code", Some(CLAUDE_ID))];
    fixture.queue(1, made(&fixture.code, 60, &commit, &markers));
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let mut machine = at(&fixture, 61);
    fixture.drain_with(&mut machine);
    assert_eq!(fixture.queued(), [name(1)]);
    assert_eq!(fixture.states().len(), 3);

    // Whether what it learned of the transcript is on the disk, when `tried` calls the commit decided.
    let mut seen = Vec::new();
    let ends = machine.changes.iter().map(|at| (Some(*at), None));
    let unwritten = ["/state/captured/", "/state/facts/"].map(|part| (None, Some(part)));
    for (at_call, part) in ends.chain(unwritten) {
        copy(&start, &register);
        fixture.place(&place, begun);
        let mut machine = at(&fixture, 61);
        machine.fault = at_call.map(|at| (at, Fault::EndsAfter));
        machine.unwritten = part;
        fixture.drain_with(&mut machine);
        drop(machine);
        assert_eq!(fixture.queued(), [name(1)]);
        if fixture.tried().contains(&name(1)) {
            seen.push(fixture.states().len() - 1);
        }

        fixture.place(&place, &text);
        let mut machine = at(&fixture, 1_000);
        fixture.drain_with(&mut machine);
        let what = format!("{at_call:?} {part:?}");
        assert_eq!(machine.reads_of(&transcript), 1, "{what}");
        assert_eq!(
            (fixture.queued(), fixture.log()),
            Default::default(),
            "{what}"
        );
        assert_eq!(
            fixture.stored(&claude(CLAUDE_ID)),
            [text.as_str()],
            "{what}"
        );
        assert_eq!(fixture.links(&commit).len(), 1, "{what}");
    }
    // After `tried`, `captured/`, `facts/` and the lock, and then without one of the two files.
    assert_eq!(seen, [0, 1, 2, 2, 1, 1]);
}

/// As many commits as a round takes, which wait for an idle session. Gives a second worktree as well.
fn batch_that_waits() -> (Fixture, String) {
    let fixture = Fixture::with_store("sha1");
    let side = fixture.dir.at("side");
    git(&fixture.code, &["worktree", "add", "-q", &side, "side"]);
    let session = claude(CLAUDE_ID);
    let idle = fixture.place("p/s.jsonl", before_the_calls(CLAUDE));
    for (number, phase) in [(1, Phase::Start), (2, Phase::Stop)] {
        let event = spoke(&fixture.code, BEGIN + 5, phase, &session, &idle);
        fixture.queue(number, event);
    }
    let commit = fixture.commit(60, &["x"]);
    let event = Event::new(made(&fixture.code, 60, &commit, &[])).unwrap();
    let events = format!("{}/events", fixture.register());
    for number in (3..).take(MAX_EVENTS) {
        fs::write(format!("{events}/{}", name(number)), event.encode()).unwrap();
    }
    fixture.drain_with(&mut at(&fixture, 61));
    assert_eq!(fixture.queued().len(), MAX_EVENTS);
    (fixture, side)
}

// REQ-CAPTURE-009, REQ-LINK-008 (ARCHITECTURE section 5.1, DECISIONS D73): as many commits as a round takes wait for an idle
// session, and a command that waits for the lock was stopped, so that the drain gives way after every round. The commit behind
// them has its turn all the same: those that wait gave up their place in the first one.
// model: Drain.QuietQueueIsDecided (FullBatch)
#[test]
fn full_batch() {
    let (fixture, side) = batch_that_waits();
    let behind = commit_in(&side, 62, &["y"]);
    fixture.queue(100_000, made(&side, 62, &behind, &[]));
    let mut command = real(&fixture.code);
    take(&mut command, &sign_of(&fixture));
    let mut machine = at(&fixture, 63);
    fixture.drain_with(&mut machine);
    assert_eq!((machine.locked, machine.pauses), (2, 2 * 199));
    assert_eq!(fixture.queued().len(), MAX_EVENTS);
    assert!(!fixture.queued().contains(&name(100_000)));
    assert_eq!(fixture.log(), "");
}

// REQ-CAPTURE-008, REQ-LINK-001 (ARCHITECTURE section 5.1): one turn stores a session. While the drain gives way, the register is
// deleted and made again, the session ends, and a commit names it. The next turn begins anew: it stores the session before it
// links the commit to it.
// model: Drain.NoLinkWithoutItsSession (Recreated)
#[test]
fn recreated() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let commit = fixture.commit(60, &["x"]);
    let text = fixture.told(CLAUDE, &commit);
    let transcript = fixture.place("p/s.jsonl", &text);
    let session = claude(CLAUDE_ID);
    let other = fixture.place("c/s.jsonl", CODEX);
    fixture.stop(1, &session, &transcript);
    let mut machine = Disturbed::new(&fixture.code);
    let (of, mut rounds) = (Rc::clone(&fixture), 0);
    machine.meanwhile = Some(Box::new(move || {
        rounds += 1;
        if rounds == 1 {
            // It leaves something to do.
            of.stop(2, &codex(CODEX_ID), &other);
        }
    }));
    let (of, made_by_it, path) = (Rc::clone(&fixture), commit.clone(), transcript.clone());
    gives_way(&mut machine, &fixture, &[1], move || {
        assert_eq!(of.ledger().sessions().len(), 1);
        begin_again(&of);
        of.said_here(3, Phase::End, &claude(CLAUDE_ID), &path);
        let marker = [("claude-code", Some(CLAUDE_ID))];
        of.queue(4, made(&of.code, 60, &made_by_it, &marker));
    });
    fixture.drain_with(&mut machine);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert_eq!(fixture.links(&commit).len(), 1);
    assert_eq!(fixture.stored(&session), [text]);
    assert_eq!(fixture.current(&session).len(), 1);
}

/// Whether the ledger links the commit to the session. It asks no command, because that drains.
pub fn is_linked(fixture: &Fixture, commit: &CommitId, session: &SessionKey) -> bool {
    !fixture.ledger().pair(commit, session).links().is_empty()
}

/// The transcript of a session of the letter that makes a commit at second 60 in a worktree, as in the fixture.
fn commits_at_60(fixture: &Fixture, first: char, worktree: &str, commit: &CommitId) -> String {
    let text = fixture
        .told(CLAUDE, commit)
        .replace(&fixture.code, worktree);
    text.replace(CLAUDE_ID, key(first).native())
}

/// Two agents. `a` works in the first worktree, its transcript is so large that a round has no room for anything beside it, and it
/// has a sub-agent that the store does not have. `d` works in the second one. The store has both as they were some time ago.
/// Gives the second worktree, and the transcripts of `a`, of its sub-agent and of `d`.
fn busy_and_quiet() -> (Fixture, String, [String; 3]) {
    let fixture = Fixture::with_store("sha1");
    let side = fixture.dir.at("side");
    git(&fixture.code, &["worktree", "add", "-q", &side, "side"]);
    let here = fixture.code.clone();
    let busy = fixture.tells('a', &line('a', &here, 1, "begin"));
    let quiet = fixture.tells('d', &line('d', &side, 1, "begin"));
    fixture.says(1, 1, Phase::Stop, 'a', &here);
    fixture.says(2, 1, Phase::Stop, 'd', &side);
    fixture.drain_with(&mut at(&fixture, 2));
    assert_eq!(fixture.queued(), [""; 0]);
    let native = key('a').native().to_string();
    let sub = fixture.told(CLAUDE_SUB, &fixture.commit(3, &["before"]));
    let place = format!("p/{native}/subagents/agent-one.jsonl");
    let sub = fixture.place(&place, sub.replace(CLAUDE_ID, &native));
    (fixture, side, [busy, sub, quiet])
}

/// The agents of these files write one more line in every round, and then this happens.
fn write_on(
    machine: &mut Disturbed,
    fixture: &Fixture,
    files: &[&String],
    mut then: impl FnMut() + 'static,
) {
    let files: Vec<String> = files.iter().map(|file| file.to_string()).collect();
    let line = line('a', &fixture.code, 3000, "more");
    machine.meanwhile = Some(Box::new(move || {
        for path in &files {
            let mut file = OpenOptions::new().append(true).open(path).unwrap();
            file.write_all(line.as_bytes()).unwrap();
        }
        then();
    }));
}

// REQ-CAPTURE-009, REQ-NFR-004 (ARCHITECTURE section 5.1, DECISIONS D92): an agent and its sub-agent write on in every round, and
// a round has never room for both. A commit of that agent is in front, and behind it is one of another session, whose transcript
// has to be read. One drain decides the two.
// model: Drain.NoEventIsHeldUp (HeldBehind)
#[test]
fn held_behind() {
    let (fixture, side, [busy, sub, quiet]) = busy_and_quiet();
    let here = fixture.code.clone();
    let first = fixture.commit(60, &["beds/north.txt"]);
    let second = commit_in(&side, 60, &["beds/north.txt"]);
    let text = commits_at_60(&fixture, 'a', &here, &first);
    fs::write(&busy, [large('a', &here, 2, 34), text].concat()).unwrap();
    let text = commits_at_60(&fixture, 'd', &side, &second);
    fs::write(&quiet, &text).unwrap();
    fixture.says(3, 100, Phase::Stop, 'a', &here);
    fixture.queue_commit(4, 60, &first);
    fixture.queue(5, made(&side, 60, &second, &[]));

    let mut machine = at(&fixture, 200);
    write_on(&mut machine, &fixture, &[&busy, &sub], || ());
    bound(&mut machine, (3, 3));
    machine.drains = true;
    let done = drain(&mut &mut machine, &fixture.layout(), Purpose::Queue).unwrap();
    let left = fixture.queued();
    assert!(
        !left.contains(&name(4)),
        "the commit in front: {left:?} {done:?}"
    );
    assert!(
        !left.contains(&name(5)),
        "the one behind it: {left:?} {done:?}"
    );
    assert!(is_linked(&fixture, &first, &key('a')), "{done:?}");
    assert!(is_linked(&fixture, &second, &key('d')), "{done:?}");
    assert!(fixture.stored(&key('d')).contains(&text));
}

// REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004 (ARCHITECTURE section 5.1, DECISIONS D92): an agent writes on in every round, and a
// round has no room for anything beside its transcript. Another session has said its last word, and a person made a commit in a
// third worktree. One drain does both, also when the turns of the busy agent keep ending, or its sub-agent writes on as well.
// model: Drain.NoEventIsHeldUp (HeldUp, HeldMore, HeldBoth)
#[test]
fn held_up() {
    for (scenario, both_write, turns_end) in [
        ("HeldUp", false, false),
        ("HeldMore", false, true),
        ("HeldBoth", true, false),
    ] {
        let (fixture, side, [busy, sub, quiet]) = busy_and_quiet();
        let here = fixture.code.clone();
        let fixture = Rc::new(fixture);
        fs::write(&busy, large('a', &here, 2, 34)).unwrap();
        let text = [1, 5]
            .map(|at| line('d', &side, at, "its last word"))
            .concat();
        fs::write(&quiet, &text).unwrap();
        fixture.says(3, 100, Phase::Stop, 'a', &here);
        fixture.says(4, 100, Phase::End, 'd', &side);
        let third = fixture.dir.at("third");
        git(&here, &["worktree", "add", "-q", &third, "-b", "third"]);
        let commit = commit_in(&third, 60, &["x"]);
        fixture.queue(5, made(&third, 60, &commit, &[]));

        let mut machine = at(&fixture, 200);
        let files = [&busy, &sub];
        let files = if both_write { &files[..] } else { &files[..1] };
        let (of, mut rounds) = (Rc::clone(&fixture), 0);
        write_on(&mut machine, &fixture, files, move || {
            rounds += 1;
            if turns_end && rounds <= 3 {
                of.says(10 + rounds, 100 + rounds, Phase::Stop, 'a', &of.code);
            }
        });
        // Three more come.
        bound(&mut machine, (6, 3));
        machine.drains = true;
        let done = drain(&mut &mut machine, &fixture.layout(), Purpose::Queue).unwrap();
        let left = fixture.queued();
        assert!(!left.contains(&name(4)), "{scenario}: {left:?} {done:?}");
        assert!(!left.contains(&name(5)), "{scenario}: {left:?} {done:?}");
        let stored = fixture.stored(&key('d'));
        assert!(stored.contains(&text), "{scenario}");
        assert!(!fixture.log().contains("tries="), "{scenario}");
    }
}

/// Where a session of Codex of the fixtures keeps its transcript.
fn of_codex(id: &str) -> String {
    format!("c/2026/11/03/rollout-2026-11-03T08-00-00-{id}.jsonl")
}

/// An open session of Codex whose transcript the store has, and which reaches far past everything. Its sub-session works in a
/// second worktree, and what it says so far stops before all commits. Gives that worktree, the transcript of the sub-session, and
/// what that one says in the end.
fn sub_session_elsewhere() -> (Fixture, String, String, String) {
    let fixture = Fixture::with_store("sha1");
    let side = fixture.dir.at("side");
    git(&fixture.code, &["worktree", "add", "-q", &side, "side"]);
    let last = CODEX
        .lines()
        .find(|line| line.contains("item-agent-2"))
        .unwrap();
    let last = last.replace("2026-11-03T08:00:40", "2026-11-03T10:00:00") + "\n";
    let own = [CODEX, &last]
        .concat()
        .replace("/work/garden", &fixture.code);
    let own = fixture.place(&of_codex(CODEX_ID), own);
    let stopped = spoke(
        &fixture.code,
        BEGIN + 6,
        Phase::Stop,
        &codex(CODEX_ID),
        &own,
    );
    fixture.queue(1, stopped);
    fixture.drain_with(&mut at(&fixture, 3000));
    assert_eq!(fixture.queued(), [""; 0]);
    let text = CODEX_SUB.replace("/work/garden", &fixture.code);
    let until: usize = text.split_inclusive('\n').take(13).map(str::len).sum();
    let sub = fixture.place(&of_codex(CODEX_SUB_ID), &text[..until]);
    (fixture, side, sub, text)
}

const SUB_MARKER: [(&str, Option<&str>); 1] = [("codex", Some(CODEX_SUB_ID))];

// REQ-LINK-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.2, "Decided again", DECISIONS D92): a sub-session works in a second worktree.
// The marker of its commit there is the first that names it, and its commit in the first worktree names nobody. That one waits for
// it because its main session works there. When its transcript has grown, both commits are decided, also when a drain ends after
// any of its writes.
// model: Drain.QuietQueueIsDecided, Drain.EveryEventIsDecided (NewsElsewhere)
#[test]
fn news_elsewhere() {
    let (fixture, side, sub, text) = sub_session_elsewhere();
    let session = codex(CODEX_SUB_ID);
    let first = fixture.commit(3612, &["east.txt"]);
    let second = commit_in(&side, 3613, &["y"]);
    fixture.queue_commit(2, 3612, &first);
    fixture.queue(3, made(&side, 3613, &second, &SUB_MARKER));
    fixture.drain_with(&mut at(&fixture, 3614));
    assert_eq!(fixture.queued(), [2, 3].map(name));
    // Both wait for the sub-session, and a drain without news asks Git nothing for them.
    let mut machine = at(&fixture, 3615);
    fixture.drain_with(&mut machine);
    assert_eq!((machine.git.len(), machine.reads_of(&sub)), (0, 0));
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);

    fixture.place(&of_codex(CODEX_SUB_ID), &text);
    let mut machine = at(&fixture, 3650);
    fixture.drain_with(&mut machine);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert!(is_linked(&fixture, &first, &session));
    assert!(is_linked(&fixture, &second, &session));
    assert_eq!(machine.reads_of(&sub), 1);

    for at_call in std::mem::take(&mut machine.changes) {
        copy(&start, &register);
        let mut machine = at(&fixture, 3650);
        machine.fault = Some((at_call, Fault::EndsAfter));
        fixture.drain_with(&mut machine);
        drop(machine);
        fixture.drain_with(&mut at(&fixture, 3660));
        assert_eq!(fixture.queued(), [""; 0], "{at_call}");
        assert!(is_linked(&fixture, &first, &session), "{at_call}");
    }
}

// REQ-LINK-008, REQ-CAPTURE-009 (ARCHITECTURE section 5.2, "Decided again", DECISIONS D92): the same, and the sub-session is known from
// a commit before. The commit that names it now was made in the middle of a rebase, so no drain decides that one yet. That the
// transcript of the sub-session has grown is news for the commit in the first worktree all the same.
// model: Drain.QuietQueueIsDecided, Drain.EveryEventIsDecided (NewsMeanwhile)
#[test]
fn news_meanwhile() {
    let (fixture, side, sub, text) = sub_session_elsewhere();
    let session = codex(CODEX_SUB_ID);
    let before = commit_in(&side, 3500, &["before"]);
    fixture.queue(2, made(&side, 3500, &before, &SUB_MARKER));
    fixture.drain_with(&mut at(&fixture, 3602));
    assert_eq!(fixture.queued(), [""; 0]);
    let first = fixture.commit(3612, &["east.txt"]);
    fixture.queue_commit(3, 3612, &first);
    fixture.drain_with(&mut at(&fixture, 3614));
    assert_eq!(fixture.queued(), [name(3)]);

    fixture.place(&of_codex(CODEX_SUB_ID), &text);
    let second = commit_in(&side, 3613, &["y"]);
    fixture.queue(4, made(&side, 3613, &second, &SUB_MARKER));
    let rebase = format!("{}/.git/worktrees/side/rebase-merge", fixture.code);
    fs::create_dir(&rebase).unwrap();
    fixture.drain_with(&mut at(&fixture, 3650));
    assert_eq!(fixture.queued(), [name(4)]);
    assert!(is_linked(&fixture, &first, &session));
    // Now nothing is new for anybody, and the busy worktree costs nothing.
    let mut machine = at(&fixture, 3651);
    fixture.drain_with(&mut machine);
    assert_eq!((machine.git.len(), machine.reads_of(&sub)), (0, 0));

    fs::remove_dir(&rebase).unwrap();
    fixture.drain_with(&mut at(&fixture, 3652));
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert!(is_linked(&fixture, &second, &session));
}

/// What becomes of the file of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Now {
    Gone,
    /// Nobody may read it.
    Closed,
}

impl Now {
    fn make(self, path: &str) {
        match self {
            Now::Gone => fs::remove_file(path).unwrap(),
            Now::Closed => fs::set_permissions(path, Permissions::from_mode(0o000)).unwrap(),
        }
    }

    fn undo(self, path: &str, text: &str) {
        match self {
            Now::Gone => fs::write(path, text).unwrap(),
            Now::Closed => fs::set_permissions(path, Permissions::from_mode(0o644)).unwrap(),
        }
    }
}

/// A session, or one with a sub-session, that has made a commit. The files are in the order of the levels, and the last one is that
/// of the maker.
pub struct Told {
    pub fixture: Fixture,
    pub commit: CommitId,
    pub seconds: u64,
    pub maker: SessionKey,
    pub files: Vec<(String, String)>,
}

/// The transcript of a session says that it made a commit, and its turn has ended.
fn told_by_itself() -> Told {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(60, &["beds/north.txt"]);
    let text = fixture.told(CLAUDE, &commit);
    let path = fixture.place(&format!("p/{CLAUDE_ID}.jsonl"), &text);
    fixture.queue(
        1,
        spoke(
            &fixture.code,
            BEGIN + 95,
            Phase::Stop,
            &claude(CLAUDE_ID),
            &path,
        ),
    );
    let maker = claude(CLAUDE_ID);
    let files = vec![(path, text)];
    Told {
        fixture,
        commit,
        seconds: 60,
        maker,
        files,
    }
}

/// The transcript of its sub-session says so, for which no event comes.
pub fn told_by_a_sub_session() -> Told {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(602, &["beds/north.txt"]);
    let first = CLAUDE_ID.chars().next().unwrap();
    let text = [1, 700]
        .map(|at| line(first, &fixture.code, at, "words"))
        .concat();
    let path = fixture.place(&format!("p/{CLAUDE_ID}.jsonl"), &text);
    fixture.queue(
        1,
        spoke(
            &fixture.code,
            BEGIN + 700,
            Phase::Stop,
            &claude(CLAUDE_ID),
            &path,
        ),
    );
    let agent = "a1b2c3d4e5f60718";
    let sub = fixture.told(CLAUDE_SUB, &commit);
    let place = format!("p/{CLAUDE_ID}/subagents/agent-{agent}.jsonl");
    let files = vec![(path, text), (fixture.place(&place, &sub), sub)];
    let maker = claude(&format!("{CLAUDE_ID}.{agent}"));
    Told {
        fixture,
        commit,
        seconds: 602,
        maker,
        files,
    }
}

/// A drain captures the session and ends after any of its writes. Then these files cannot be used, and the event of the commit comes.
/// When the store has the capture, one drain decides the commit from it, also when the event of the session still waits for the file,
/// and when the day of the commit is over. When it has none, the commit is not decided until the files are there again.
fn decided_from_the_store(told: &Told, lost: &[usize], now: Now) {
    let Told {
        fixture,
        commit,
        seconds,
        maker,
        files,
    } = told;
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let mut machine = at(fixture, seconds + 200);
    fixture.drain_with(&mut machine);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    let ends = machine
        .changes
        .iter()
        .map(|at| Some((*at, Fault::EndsAfter)));
    let ends: Vec<_> = ends.chain([None]).collect();
    drop(machine);
    let mut seen = [0; 4];
    for (fault, is_over) in ends.iter().flat_map(|end| [(end, false), (end, true)]) {
        copy(&start, &register);
        let mut machine = at(fixture, seconds + 200);
        machine.fault = *fault;
        fixture.drain_with(&mut machine);
        drop(machine);
        let is_stored = !fixture.stored(maker).is_empty();
        let is_known = fixture
            .ledger()
            .sessions()
            .iter()
            .any(|one| one.session() == maker);
        let has_event = fixture.queued().contains(&name(1));
        let what =
            format!("{now:?} {lost:?} {fault:?} {is_over} {is_stored} {is_known} {has_event}");
        lost.iter().for_each(|file| now.make(&files[*file].0));
        fixture.queue_commit(2, *seconds, commit);
        let later = if is_over { DAY + 10 } else { 210 };
        let mut machine = at(fixture, seconds + later);
        fixture.drain_with(&mut machine);
        let is_there = is_stored && is_known;
        // Nobody can know of a sub-session that went before the store or the main session's files said that it was there.
        let is_unheard_of = !is_there && now == Now::Gone && lost == [1];
        let left = !fixture.queued().contains(&name(2));
        assert_eq!(left, is_there || is_unheard_of, "{what} {}", fixture.log());
        assert_eq!(is_linked(fixture, commit, maker), is_there, "{what}");
        seen[usize::from(is_there) * 2 + usize::from(has_event)] += 1;

        // The files are there again.
        lost.iter()
            .for_each(|file| now.undo(&files[*file].0, &files[*file].1));
        fixture.drain_with(&mut at(fixture, seconds + later + 10));
        assert_eq!(fixture.queued(), [""; 0], "{what}");
        assert_eq!(is_linked(fixture, commit, maker), !is_unheard_of, "{what}");
    }
    // With the capture, there were ends before and after the event went. Without it the event was always there.
    assert!(seen[1] > 0 && seen[2] > 0 && seen[3] > 0, "{seen:?}");
    assert_eq!(seen[0], 0);
}

// REQ-LINK-008, REQ-CAPTURE-008 (ARCHITECTURE sections 5.1 and 5.2, DECISIONS D82): a session is captured, and then its file is gone or
// cannot be read, perhaps while its event still waits.
// model: Drain.NoLinkIsOverlooked, Drain.QuietQueueIsDecided (Vanishes)
#[test]
fn vanishes() {
    for now in [Now::Gone, Now::Closed] {
        decided_from_the_store(&told_by_itself(), &[0], now);
    }
}

// REQ-LINK-008, REQ-CAPTURE-010 (ARCHITECTURE sections 5.1 and 5.2, DECISIONS D82 and D88): the same with a sub-session, which nobody
// waits for, and with its main session as well.
// model: Drain.NoLinkIsOverlooked, Drain.NoEventIsLost (SubVanishes)
#[test]
fn sub_vanishes() {
    for (lost, now) in [
        (&[1][..], Now::Gone),
        (&[1], Now::Closed),
        (&[0, 1], Now::Gone),
        (&[0, 1], Now::Closed),
    ] {
        decided_from_the_store(&told_by_a_sub_session(), lost, now);
    }
}

// REQ-LINK-001, REQ-LINK-008 (ARCHITECTURE section 5.2, DECISIONS D82): a session was captured, its file is gone, and another command has
// taken what the store had of it. What `state/facts` says is of no use then: no link names a session that the store does not have.
// model: Drain.NoLinkWithoutItsSession (Taken)
#[test]
fn taken() {
    for has_event in [false, true] {
        let Told {
            fixture,
            commit,
            files,
            ..
        } = told_by_itself();
        fixture.drain_with(&mut at(&fixture, 100));
        assert_eq!(fixture.states().len(), 3);
        let (state, kept) = (
            format!("{}/state", fixture.register()),
            fixture.dir.at("kept"),
        );
        copy(&state, &kept);
        begin_again(&fixture);
        copy(&kept, &state);
        assert_eq!(fixture.states().len(), 3);
        fs::remove_file(&files[0].0).unwrap();
        if has_event {
            let session = claude(CLAUDE_ID);
            fixture.queue(
                3,
                spoke(
                    &fixture.code,
                    BEGIN + 96,
                    Phase::Stop,
                    &session,
                    &files[0].0,
                ),
            );
        }
        fixture.queue_commit(4, 60, &commit);
        for seconds in [110, 60 + DAY + 1] {
            fixture.drain_with(&mut at(&fixture, seconds));
            let is_linked = is_linked(&fixture, &commit, &claude(CLAUDE_ID));
            assert!(!is_linked, "{has_event}");
            assert_eq!(fixture.ledger().sessions().len(), 0);
        }
        // Tried again with the session's event, or gone when nothing more can come.
        assert_eq!(fixture.queued().contains(&name(4)), has_event);
    }
}

// REQ-CAPTURE-008, REQ-LINK-008 (ARCHITECTURE section 5.1, DECISIONS D88): the file of a session is not there when its first event comes. In
// a later round of the same drain it is, and one more event tells of it. The commit that the session made is decided in that round.
// model: Drain.QuietQueueIsDecided, Drain.EveryEventIsDecided (Appears)
#[test]
fn appears() {
    // With the sub-session of another one, for which the first round has no room, the drain has a second one. That one has ended, so
    // no commit waits for it.
    let (fixture, _) = with_sub_agent();
    fixture.says(1, 2, Phase::End, 'a', &fixture.code);
    let fixture = Rc::new(fixture);
    let commit = fixture.commit(60, &["beds/north.txt"]);
    let text = commits_at_60(&fixture, 'b', &fixture.code, &commit);
    fixture.says(2, 95, Phase::Stop, 'b', &fixture.code);
    fixture.queue_commit(3, 60, &commit);
    let mut machine = at(&fixture, 100);
    let (of, mut rounds) = (Rc::clone(&fixture), 0);
    machine.meanwhile = Some(Box::new(move || {
        rounds += 1;
        if rounds == 1 {
            of.tells('b', &text);
            of.says(4, 96, Phase::Stop, 'b', &of.code);
        }
    }));
    bound(&mut machine, (4, 3));
    fixture.drain_with(&mut machine);
    // The first event failed, and is tried again by the next drain.
    assert_eq!(fixture.queued(), [name(2)], "{}", fixture.log());
    assert!(is_linked(&fixture, &commit, &key('b')));
    assert_eq!(fixture.logged().len(), 1, "{}", fixture.log());
    fixture.drain_with(&mut at(&fixture, 102));
    assert_eq!(fixture.queued(), [""; 0]);
}

// REQ-CAPTURE-009, REQ-LINK-008 (ARCHITECTURE section 5.1, DECISIONS D82): as `full_batch`, and a later version of the program wrote
// `tried`, so that nobody can say which commits were decided. Those that wait give up their place all the same.
// model: Drain.QuietQueueIsDecided, Drain.EveryEventIsDecided (Newer)
#[test]
fn newer() {
    let (fixture, side) = batch_that_waits();
    let tried = format!("{}/state/tried", fixture.register());
    fs::write(&tried, "{\"t\":\"tried\",\"v\":2}").unwrap();
    let behind = commit_in(&side, 62, &["y"]);
    fixture.queue(100_000, made(&side, 62, &behind, &[]));
    let mut command = real(&fixture.code);
    take(&mut command, &sign_of(&fixture));
    fixture.drain_with(&mut at(&fixture, 63));
    assert_eq!(fixture.queued().len(), MAX_EVENTS);
    assert!(!fixture.queued().contains(&name(100_000)));
}
