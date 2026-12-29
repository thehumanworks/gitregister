//! A drain ends, with transcripts as large as those that agents write (ARCHITECTURE section 5.1, "A drain ends"). A round
//! holds 64 MiB of them, before and after redaction together.
//!
//! Each command has a number of calls that it may make, so that a drain that goes round without end fails its test. That a
//! machine is slow fails none.

use std::fs::OpenOptions;
use std::io::Write;
use std::rc::Rc;
use std::time::{Duration, Instant};

use register_cli::drain::{Done, Purpose, drain};
use register_core::event::Phase;
use register_core::ids::{CommitId, SessionKey};
use register_core::json::Json;

use super::commits::{BEGIN, commit_in, made};
use super::waiting::at;
use super::{
    CLAUDE_ID, CLAUDE_SUB, CODEX, CODEX_ID, CODEX_SUB, CODEX_SUB_ID, claude, codex, name, spoke,
};
use crate::disturbed::Disturbed;
use crate::{Fixture, git, run_on};

const MIB: usize = 1024 * 1024;

/// No command goes on for longer. Alone each of them takes seconds.
const BACKSTOP: Duration = Duration::from_secs(30 * 60);

/// More calls of the machine than one round of these drains makes. The most that was counted is 167. It differs by a few from
/// run to run, because each directory of loose objects in the store is one, and never with the speed of the machine.
const CALLS: usize = 250;

/// The most rounds of a drain with so many events of so many sessions, of which each sub-agent is one, by the rule of
/// ARCHITECTURE section 5.1, "A drain ends": it ends after a round that settled nothing. An event settles three things at
/// most (it is judged, it has waited, it leaves the queue or fails) and a session two (it is looked at, it is stored).
/// No file here is something else than an event.
fn most_rounds((events, sessions): (usize, usize)) -> usize {
    3 * events + 2 * sessions + 1
}

/// Gives the next command on the machine as many calls as the most rounds of its queue make, and one round more for what the
/// command does beside its drain. One more call fails the test. So what fails is a drain that goes round without end, and
/// not a slow one.
pub fn bound(machine: &mut Disturbed, queue: (usize, usize)) {
    let most = (most_rounds(queue) + 1) * CALLS;
    let mut calls = 0;
    let start = Instant::now();
    machine.before_each = Some(Box::new(move || {
        calls += 1;
        assert!(
            calls <= most,
            "the drain does not end: more than {most} calls for {queue:?}"
        );
        assert!(
            start.elapsed() < BACKSTOP,
            "a backstop, not the verdict: {calls} of {most} calls in {BACKSTOP:?}"
        );
    }));
}

/// Drains at a time, with so many events and sessions in the queue.
fn drained(fixture: &Fixture, seconds: u64, queue: (usize, usize)) -> Done {
    let mut machine = at(fixture, seconds);
    machine.drains = true;
    drain_on(&mut machine, fixture, queue)
}

/// The same on a machine of the test.
fn drain_on(machine: &mut Disturbed, fixture: &Fixture, queue: (usize, usize)) -> Done {
    bound(machine, queue);
    let done = drain(&mut &mut *machine, &fixture.layout(), Purpose::Queue).unwrap();
    assert!(done.rounds <= most_rounds(queue), "{done:?}");
    done
}

/// A session of Claude Code by the first character of its ID.
fn id(first: char) -> String {
    format!("{first}{}", &CLAUDE_ID[1..])
}

pub fn session(first: char) -> SessionKey {
    claude(&id(first))
}

/// What a person said to a session in a directory, some seconds after `BEGIN`.
pub fn line(first: char, cwd: &str, seconds: u64, text: &str) -> String {
    let (id, minute, second) = (id(first), seconds / 60, seconds % 60);
    format!(
        "{{\"type\":\"user\",\"uuid\":\"u{seconds}\",\"sessionId\":\"{id}\",\"cwd\":\"{cwd}\",\"version\":\"2.1.356\",\"timestamp\":\"2026-11-03T08:{minute:02}:{second:02}.000Z\",\"message\":{{\"role\":\"user\",\"content\":\"{text}\"}}}}\n"
    )
}

/// A transcript of about this many MiB whose last line is of this time.
pub fn large(first: char, cwd: &str, seconds: u64, mib: usize) -> String {
    let one = line(first, cwd, seconds, &"a word, ".repeat(8000));
    one.repeat(mib * MIB / one.len())
}

impl Fixture {
    /// Writes the transcript of a session, and gives its path.
    pub fn tells(&self, first: char, text: &str) -> String {
        self.place(&format!("p/{}.jsonl", id(first)), text)
    }

    /// Puts an event of a session in the queue.
    pub fn says(&self, number: u64, seconds: u64, phase: Phase, first: char, cwd: &str) {
        let transcript = self.of_agent(&format!("p/{}.jsonl", id(first)));
        let event = spoke(cwd, BEGIN + seconds, phase, &session(first), &transcript);
        self.queue(number, event);
    }

    /// Makes a commit in a worktree and puts it in the queue. A session made it, or a person.
    pub fn made_by(&self, number: u64, seconds: u64, worktree: &str, by: Option<char>) -> CommitId {
        let commit = commit_in(worktree, seconds, &[&format!("f{number}")]);
        let by = by.map(id);
        let marker = by.iter().map(|id| ("claude-code", Some(id.as_str())));
        let event = made(worktree, seconds, &commit, &marker.collect::<Vec<_>>());
        self.queue(number, event);
        commit
    }

    pub fn has_link(&self, commit: &CommitId, seconds: u64, first: char) -> bool {
        let links = self.links_at(commit, seconds);
        links.iter().any(|(of, _, _)| *of == session(first))
    }
}

/// Nothing fails here. A session of 34 MiB, `a`, was captured by its first commit and has grown since. An idle session, `d`,
/// stopped before the commit of a person, which waits for it. Then `a` makes a commit in a second worktree, where `b` has
/// just begun. The result is that commit.
fn two_worktrees() -> (Fixture, String, CommitId) {
    let fixture = Fixture::with_store("sha1");
    let side = fixture.dir.at("side");
    git(&fixture.code, &["worktree", "add", "-q", &side, "side"]);
    let here = fixture.code.clone();
    fixture.tells('d', &line('d', &here, 1, "an idle session"));
    fixture.says(1, 1, Phase::Start, 'd', &here);
    fixture.says(2, 2, Phase::Stop, 'd', &here);
    let mut text = large('a', &here, 3, 34);
    fixture.tells('a', &text);
    fixture.says(3, 3, Phase::Start, 'a', &here);
    fixture.made_by(4, 10, &here, Some('a'));
    drained(&fixture, 11, (4, 2));
    text += &line('a', &here, 12, "after the commit");
    fixture.tells('a', &text);
    let idle = [1, 13].map(|seconds| line('d', &here, seconds, "an idle session"));
    fixture.tells('d', &idle.concat());
    fixture.says(5, 13, Phase::Stop, 'd', &here);
    drained(&fixture, 14, (1, 2));
    assert_eq!(fixture.queued(), [""; 0]);
    fixture.made_by(6, 20, &here, None);
    drained(&fixture, 21, (1, 2));
    assert_eq!(fixture.queued(), [name(6)]);
    fixture.tells('b', &line('b', &side, 22, "begin"));
    fixture.says(7, 22, Phase::Start, 'b', &side);
    text += &line('a', &here, 23, "goes on");
    fixture.tells('a', &text);
    let commit = fixture.made_by(8, 30, &side, Some('a'));
    (fixture, side, commit)
}

// REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-NFR-004: the shape in which the program went round without end, for the drain of a
// hook and for that of a command that reads.
#[test]
fn a_drain_with_two_worktrees_ends() {
    let (fixture, _, commit) = two_worktrees();
    let done = drained(&fixture, 31, (3, 3));
    assert!(fixture.has_link(&commit, 32, 'a'), "{done:?}");
    assert_eq!((done.is_unread, fixture.log()), (false, String::new()));
}

// REQ-CAPTURE-009, REQ-QUERY-006
#[test]
fn a_reader_with_two_worktrees_answers() {
    let (fixture, _, commit) = two_worktrees();
    let mut machine = at(&fixture, 31);
    machine.drains = true;
    bound(&mut machine, (3, 3));
    let ran = run_on(&["sessions", "--json"], &mut machine);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    assert!(fixture.has_link(&commit, 32, 'a'));
}

// REQ-CAPTURE-008, REQ-LINK-008: the transcripts of one commit do not fit into a round together. It is judged with both.
#[test]
fn a_commit_with_two_large_transcripts_is_decided_in_one_drain() {
    let fixture = Fixture::with_store("sha1");
    let here = fixture.code.clone();
    for (number, first) in [(1, 'a'), (2, 'b')] {
        fixture.tells(first, &large(first, &here, 50, 40));
        fixture.says(number, 5, Phase::Start, first, &here);
    }
    let commit = fixture.made_by(3, 40, &here, Some('b'));
    let done = drained(&fixture, 60, (3, 2));
    assert_eq!((done.rounds, done.is_unread), (1, false));
    assert!(fixture.has_link(&commit, 61, 'b'));
    assert_eq!((fixture.queued(), fixture.log()), (vec![], String::new()));
}

/// A session of 34 MiB with a sub-agent, for whose transcript a round has no room beside that of the session.
pub fn with_sub_agent() -> (Fixture, String) {
    let fixture = Fixture::with_store("sha1");
    let here = fixture.code.clone();
    let transcript = fixture.tells('a', &large('a', &here, 1, 34));
    let sub = CLAUDE_SUB.replace(CLAUDE_ID, &id('a'));
    fixture.place(&format!("p/{}/subagents/agent-one.jsonl", id('a')), sub);
    fixture.says(1, 2, Phase::Stop, 'a', &here);
    (fixture, transcript)
}

/// The transcript of the sub-agent of [`with_sub_agent`].
pub fn of_sub_agent(fixture: &Fixture) -> String {
    fixture.of_agent(&format!("p/{}/subagents/agent-one.jsonl", id('a')))
}

/// The agent and its sub-agent write one more line in each round, and a hook tells of it once, in the third one.
fn writes_on(machine: &mut Disturbed, fixture: &Rc<Fixture>, transcript: &str) {
    let (paths, of) = (
        [transcript.to_string(), of_sub_agent(fixture)],
        Rc::clone(fixture),
    );
    let mut rounds = 0;
    machine.meanwhile = Some(Box::new(move || {
        for path in &paths {
            let mut file = OpenOptions::new().append(true).open(path).unwrap();
            let line = line('a', &of.code, 3, "more");
            file.write_all(line.as_bytes()).unwrap();
        }
        rounds += 1;
        if rounds == 3 {
            of.says(2, 4, Phase::Stop, 'a', &of.code);
        }
    }));
}

// REQ-CAPTURE-008, REQ-CAPTURE-009, REQ-QUERY-006 (ARCHITECTURE section 5.1): an agent and its sub-agent write in every round, and no
// round has room for both. The first one stores the agent's transcript and the second one that of the sub-agent. The drain ends
// after the one that stored the session a second time. The log and `status` say so, a command that reads says that events
// wait, and the event is there, with no try counted. So is one that came in the last round, which has a drain of its own.
// When the agent is quiet the next drain does it.
// model: Drain.ADrainEnds, Drain.ADrainIsBounded, Drain.AnAnswerSaysWhatItLacks
#[test]
fn a_transcript_that_grows_in_every_round_does_not_keep_the_drain_going() {
    let (fixture, transcript) = with_sub_agent();
    let fixture = Rc::new(fixture);
    let mut machine = at(&fixture, 10);
    machine.drains = true;
    writes_on(&mut machine, &fixture, &transcript);
    let done = drain_on(&mut machine, &fixture, (2, 2));
    assert_eq!((done.rounds, done.is_unread), (3, true));
    let logged = fixture.logged();
    assert_eq!(logged.len(), 1, "{logged:?}");
    assert!(
        logged[0].ends_with("drain-queue stalled events=1"),
        "{logged:?}"
    );
    assert_eq!(fixture.queued(), [name(1), name(2)]);
    assert!(!fixture.tried().contains(&name(1)));
    let status = fixture.run(&["status"]).out;
    let row = status.lines().find(|row| row.contains("last failure"));
    assert!(row.unwrap().ends_with("drain-queue: stalled"), "{row:?}");

    bound(&mut machine, (2, 2));
    let ran = run_on(&["sessions", "--json"], &mut machine);
    assert_eq!((ran.status, ran.err.lines().count()), (0, 1));
    assert!(ran.err.contains(super::turns::NOT_READ), "{}", ran.err);
    assert_eq!(ran.json().get("queueNotRead"), Some(&Json::Bool(true)));
    assert_eq!(fixture.queued(), [name(1), name(2)]);

    machine.meanwhile = None;
    let done = drain_on(&mut machine, &fixture, (2, 2));
    assert!(!done.is_unread);
    assert_eq!(fixture.queued(), [""; 0]);
    assert_eq!(fixture.ledger().sessions().len(), 2);
}

// REQ-LINK-008, REQ-CAPTURE-010: the marker of a commit names a sub-agent of Codex of which nobody told. For another commit
// the round had looked at its main session, which the store has, and had no room for the new sub-agent. The first commit must
// have that transcript all the same, in the first round: the second round is for the other commit.
#[test]
fn a_transcript_that_a_commit_must_have_is_looked_at_again() {
    let fixture = Fixture::with_store("sha1");
    let side = fixture.dir.at("side");
    git(&fixture.code, &["worktree", "add", "-q", &side, "side"]);
    let here = fixture.code.clone();
    let place = |of: &str, text: &str| {
        let name = format!("c/2026/11/03/rollout-2026-11-03T08-00-00-{of}.jsonl");
        fixture.place(&name, text)
    };
    let main = place(CODEX_ID, CODEX);
    let stopped = spoke(&side, BEGIN + 6, Phase::Stop, &codex(CODEX_ID), &main);
    fixture.queue(1, stopped);
    drained(&fixture, 7, (1, 1));
    assert_eq!(fixture.queued(), [""; 0]);
    place(CODEX_SUB_ID, CODEX_SUB);
    fixture.tells('a', &large('a', &here, 50, 34));
    fixture.says(2, 8, Phase::Start, 'a', &here);
    // The second commit needs this one too, for which there is no room beside the large one.
    fixture.tells('b', &line('b', &side, 9, "begin"));
    fixture.says(5, 9, Phase::Start, 'b', &side);
    let first = commit_in(&here, 40, &["one"]);
    let markers = [("codex", Some(CODEX_SUB_ID))];
    fixture.queue(3, made(&here, 40, &first, &markers));
    let second = commit_in(&side, 41, &["two"]);
    fixture.queue(4, made(&side, 41, &second, &[]));
    let done = drained(&fixture, 60, (4, 4));
    let links = fixture.links_at(&first, 61);
    let is_linked = links.iter().any(|(of, _, _)| *of == codex(CODEX_SUB_ID));
    assert!(is_linked, "{done:?} {:?}", fixture.log());
    assert_eq!(done.rounds, 2);
}

// REQ-CAPTURE-008, REQ-CAPTURE-010 (ARCHITECTURE section 5.1, "A drain ends"): nothing on the disk says that the store has a
// transcript as it is, because the user names a secret or because it cannot be written down. A round has no room for the
// sub-agent beside its session. The next round goes on from what the first one stored, also when the drain gave way.
#[test]
fn a_drain_goes_on_from_what_it_stored() {
    for (has_secrets, gives_way) in [(true, true), (false, true), (false, false)] {
        let (fixture, transcript) = with_sub_agent();
        let mut machine = at(&fixture, 10);
        machine.drains = true;
        if has_secrets {
            fixture.configure("register.redact.literal", "a-word-of-the-user");
        } else {
            machine.unwritten = Some("/state/captured/");
        }
        if gives_way {
            super::turns::gives_way(&mut machine, &fixture, &[1, 2, 3, 4], || ());
        }
        let done = drain_on(&mut machine, &fixture, (1, 2));
        let what = format!("{has_secrets} {gives_way} {done:?}");
        assert_eq!(machine.pauses >= 3, gives_way, "{what}");
        assert!(!done.is_unread, "{what}");
        assert_eq!(fixture.log(), "", "{what}");
        assert_eq!(fixture.queued(), [""; 0], "{what}");
        assert_eq!(fixture.ledger().sessions().len(), 2, "{what}");
        assert_eq!(machine.reads_of(&transcript), 1, "{what}");
    }
}
