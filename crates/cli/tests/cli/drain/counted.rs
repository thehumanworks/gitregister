//! How often a drain starts Git (REQ-NFR-004, ARCHITECTURE section 5.1).

use std::time::Instant;

use register_core::event::Phase;
use register_core::ids::{CommitId, SessionKey};
use register_core::record::Rewrite as How;
use register_kernel::names::LEDGER_REF;

use super::commits::{BEGIN, commit_in, made};
use super::rewrites::{linked, replaced};
use super::waiting::at;
use super::whole::{Damage, damage};
use super::{
    CLAUDE, CLAUDE_ID, CLAUDE_SUB, CODEX, CODEX_ID, before_the_calls, claude, codex, spoke,
};
use crate::Fixture;
use crate::disturbed::Disturbed;
use crate::git as git_in;

/// The commands of a drain in which each session has an event, and none of the transcripts changed.
fn commands(sessions: usize) -> Vec<String> {
    let fixture = Fixture::with_store("sha1");
    let placed: Vec<(SessionKey, String)> = (0..sessions)
        .map(|number| {
            let id = CLAUDE_ID.replace("0c1d2e3f4a5b", &format!("{number:012}"));
            let of = |text: &str| text.replace(CLAUDE_ID, &id);
            let sub = format!("p/{id}/subagents/agent-a1b2c3d4e5f60718.jsonl");
            fixture.place(&sub, of(CLAUDE_SUB));
            let transcript = fixture.place(&format!("p/{id}.jsonl"), of(CLAUDE));
            (claude(&id), transcript)
        })
        .collect();
    let mut git = Vec::new();
    for _ in 0..2 {
        for (number, (session, transcript)) in (1..).zip(&placed) {
            fixture.stop(number, session, transcript);
        }
        let mut machine = Disturbed::new(&fixture.code);
        fixture.drain_with(&mut machine);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        // The second time no transcript is read.
        let is_read = |(path, _): &&(String, usize)| path.ends_with(".jsonl");
        let read = machine.read.iter().filter(is_read).count();
        let expected = if git.is_empty() { 2 * sessions } else { 0 };
        assert_eq!(read, expected);
        git = std::mem::take(&mut machine.git);
        // The one ID in the commands is another in each ledger.
        let ledger = git_in(fixture.store(), &["rev-parse", LEDGER_REF]);
        for command in &mut git {
            *command = command.replace(ledger.trim_end(), "<ledger>");
        }
    }
    assert_eq!(fixture.ledger().sessions().len(), 2 * sessions);
    git
}

// REQ-NFR-004, REQ-CAPTURE-010: the number of the sessions, each with a sub-agent, does not matter.
#[test]
fn unchanged_transcripts_cost_a_fixed_number_of_commands() {
    let one = commands(1);
    assert!(one.len() < 20, "{one:#?}");
    for sessions in [10, 200] {
        assert_eq!(commands(sessions), one, "{sessions}");
    }
}

/// A repository in which so many commits wait for the transcript of an open session, whose file this is.
fn with_waiting(commits: usize) -> (Fixture, String) {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", before_the_calls(CLAUDE));
    let session = claude(CLAUDE_ID);
    let start = spoke(
        &fixture.code,
        BEGIN + 8,
        Phase::Start,
        &session,
        &transcript,
    );
    fixture.queue(1, start);
    fixture.commit_all((0..commits).map(|number| (600, format!("f{number}"))));
    let count = format!("--max-count={commits}");
    let made = git_in(&fixture.code, &["rev-list", &count, "main"]);
    for (number, commit) in (2..).zip(made.lines()) {
        fixture.queue_commit(number, 600, &CommitId::new(commit).unwrap());
    }
    fixture.drain_with(&mut at(&fixture, 610));
    assert_eq!(fixture.queued().len(), commits);
    (fixture, transcript)
}

/// What a drain asks for while so many commits wait for a transcript: the commands of Git, and how many files it reads beside
/// the events. First when nothing is new, and then when a session that works elsewhere has stopped, which is news for none of
/// them.
fn while_waiting(commits: usize) -> [(usize, usize); 2] {
    let (fixture, transcript) = with_waiting(commits);
    let asked = || {
        let mut machine = at(&fixture, 700);
        fixture.drain_with(&mut machine);
        assert_eq!(machine.reads_of(&transcript), 0);
        assert_eq!(fixture.queued().len(), commits);
        let reads = machine.read.iter().map(|(path, _)| path);
        let reads = reads.filter(|path| !path.contains("/events/")).count();
        (machine.git.len(), reads)
    };
    let idle = asked();
    let elsewhere = fixture.place("c/s.jsonl", CODEX);
    let stop = spoke("/", BEGIN + 650, Phase::Stop, &codex(CODEX_ID), &elsewhere);
    fixture.queue(5000, stop);
    [idle, asked()]
}

// REQ-NFR-004, REQ-LINK-008 (ARCHITECTURE section 5.2, "Decided again"): while a commit waits, a turn that ends asks for what it asks
// without the commit. These are the numbers of the program before it knew which sessions have no file any more. The entry of
// another session is damaged, and the log says nothing of it: nobody asked about every session.
#[test]
fn a_turn_that_ends_while_a_commit_waits_asks_nothing_of_the_whole_store() {
    let (fixture, transcript) = with_waiting(1);
    let elsewhere = fixture.place("c/s.jsonl", CODEX);
    let (here, codex) = (&fixture.code, codex(CODEX_ID));
    let stop = |number, cwd: &str, session: &SessionKey, transcript: &str| {
        let event = spoke(cwd, BEGIN + 650, Phase::Stop, session, transcript);
        fixture.queue(number, event);
    };
    stop(5000, "/", &codex, &elsewhere);
    stop(5001, here, &claude(CLAUDE_ID), &transcript);
    fixture.drain_with(&mut at(&fixture, 700));
    assert_eq!(fixture.ledger().sessions().len(), 2);
    let mut found = Vec::new();
    for (session, cwd, transcript, other) in [
        (&codex, "/", &elsewhere, &claude(CLAUDE_ID)),
        (&claude(CLAUDE_ID), &here[..], &transcript, &codex),
    ] {
        let (register, whole) = (fixture.register(), fixture.dir.at("whole"));
        crate::copy(&register, &whole);
        damage(&fixture, other, Damage::Words);
        stop(5002, cwd, session, transcript);
        let mut machine = at(&fixture, 710);
        fixture.drain_with(&mut machine);
        assert_eq!((fixture.queued().len(), fixture.log().as_str()), (1, ""));
        found.push((machine.git.len(), machine.read.len(), machine.opened.len()));
        crate::copy(&whole, &register);
    }
    assert_eq!(found, [(12, 8, 8), (12, 8, 8)]);
}

// REQ-NFR-004, REQ-LINK-008: between two decisions the number of the commits that wait does not matter.
#[test]
fn a_thousand_commits_that_wait_cost_what_one_costs() {
    let one = while_waiting(1);
    assert_eq!(one[0].0, 0);
    let many = while_waiting(1000);
    println!("one commit waits: {one:?}, a thousand: {many:?}");
    assert_eq!(many, one);
}

// REQ-NFR-004, REQ-LINEAGE-001 (ARCHITECTURE section 5.1): commits that nothing reaches, each with a note. Until their
// minute is over a drain starts no Git and asks for no lock, also when the clock went back. Then their number does not matter.
#[test]
fn commits_that_wait_for_their_pairs_cost_nothing() {
    let mut found = Vec::new();
    for commits in [1, 1000] {
        let fixture = Fixture::with_store("sha1");
        fixture.commit_all((0..commits).map(|number| (600, format!("f{number}"))));
        let count = format!("--max-count={commits}");
        let made = git_in(&fixture.code, &["rev-list", &count, "main"]);
        let before = format!("HEAD~{commits}");
        git_in(&fixture.code, &["checkout", "-q", "--detach", &before]);
        git_in(&fixture.code, &["branch", "-q", "-f", "main", "HEAD"]);
        for (number, commit) in (2..).zip(made.lines()) {
            fixture.queue_commit(number, 600, &CommitId::new(commit).unwrap());
        }
        let drain = |now| {
            let mut machine = at(&fixture, now);
            fixture.drain_with(&mut machine);
            (machine.git.len(), machine.locked)
        };
        let first = drain(700);
        for now in [700, 759, 400] {
            assert_eq!(drain(now), (0, 0), "{commits} {now}");
            assert_eq!(fixture.queued().len(), commits);
        }
        let last = drain(760);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        assert_eq!((first.1, last.1), (1, 1));
        found.push((first.0, last.0));
    }
    assert!(found[0].0 > 0 && found[0] == found[1], "{found:?}");
}

// REQ-NFR-004, REQ-LINEAGE-001 (ARCHITECTURE section 5.1): so it is with an old pair that stays for the note of its
// new commit.
#[test]
fn an_old_pair_of_a_commit_that_waits_costs_nothing() {
    let (fixture, old) = linked("sha1");
    let new = fixture.commit(20, &["y"]);
    git_in(&fixture.code, &["checkout", "-q", "--detach", old.as_str()]);
    git_in(&fixture.code, &["branch", "-q", "-f", "main", "HEAD"]);
    fixture.queue_commit(3, 20, &new);
    fixture.queue(4, replaced(&fixture, 20, How::Amend, &[(old, new)]));
    let drain = |now| {
        let mut machine = at(&fixture, now);
        fixture.drain_with(&mut machine);
        (machine.git.len(), machine.locked, fixture.queued().len())
    };
    assert!(drain(700).0 > 0);
    for now in [700, 759, 400] {
        assert_eq!(drain(now), (0, 0, 2), "{now}");
    }
    let (_, locked, left) = drain(760);
    assert_eq!((locked, left, fixture.log().as_str()), (1, 0, ""));
}

/// The commands of a drain in which one more commit makes it capture the session, which is news for all that wait, and how often
/// it read the transcript.
fn with_news(commits: usize) -> (Vec<String>, usize) {
    let (fixture, transcript) = with_waiting(commits);
    // Its agent tells when it stops, so no drain looks at its file for a marker alone.
    let (here, session) = (&fixture.code, claude(CLAUDE_ID));
    let stop = spoke(here, BEGIN + 610, Phase::Stop, &session, &transcript);
    fixture.queue(4000, stop);
    fixture.drain_with(&mut at(&fixture, 612));
    assert_eq!(fixture.queued().len(), commits);
    let new = fixture.commit(620, &["new"]);
    fixture.place("p/s.jsonl", CLAUDE);
    // Its marker names the session, so it is linked and the session goes to the store.
    let marker = [("claude-code", Some(CLAUDE_ID))];
    fixture.queue(5000, made(&fixture.code, 620, &new, &marker));
    let mut machine = at(&fixture, 700);
    let start = Instant::now();
    fixture.drain_with(&mut machine);
    println!("news for {commits}: {:?}", start.elapsed());
    assert_eq!(fixture.current(&claude(CLAUDE_ID)).len(), 1);
    // The transcript does not reach past them, so each was looked at and waits on.
    assert_eq!(fixture.queued().len(), commits + 1);
    // The names of the ledger and of its objects are others in each repository.
    let words = |command: &String| command.split(' ').take(3).collect::<Vec<_>>().join(" ");
    let git = machine.git.iter().map(words).collect();
    (git, machine.reads_of(&transcript))
}

// REQ-NFR-004, REQ-LINK-008: a snapshot that is news for a thousand commits costs no more commands than one for a single commit,
// and the transcript is read once.
#[test]
fn news_for_a_thousand_commits_costs_what_news_for_one_costs() {
    let one = with_news(1);
    assert_eq!(one.1, 1);
    // One for the commit that brought the news, and one for all the others.
    let is_look = |command: &&String| *command == "Code: git rev-list";
    assert_eq!(one.0.iter().filter(is_look).count(), 2);
    let many = with_news(1000);
    println!("{:?}", one.0);
    assert_eq!(many, one);
}

// REQ-NFR-004, REQ-LINK-008: the user has named a secret, so each stop has the transcript read. That is no news for the commits that
// wait when it says what it said before, and Git is asked nothing about them.
#[test]
fn a_transcript_that_is_read_again_asks_nothing_of_git_for_commits() {
    let (fixture, transcript) = with_waiting(2);
    let secret = ["config", "register.redact.literal", "a secret of the user"];
    git_in(&fixture.code, &secret);
    let new = fixture.commit(620, &["new"]);
    fixture.place("p/s.jsonl", CLAUDE);
    let marker = [("claude-code", Some(CLAUDE_ID))];
    fixture.queue(5000, made(&fixture.code, 620, &new, &marker));
    fixture.drain_with(&mut at(&fixture, 700));
    let session = claude(CLAUDE_ID);
    for number in [5001, 5002] {
        let stop = spoke(
            &fixture.code,
            BEGIN + 710,
            Phase::Stop,
            &session,
            &transcript,
        );
        fixture.queue(number, stop);
        let mut machine = at(&fixture, 720);
        fixture.drain_with(&mut machine);
        assert_eq!(machine.reads_of(&transcript), 1);
        let is_look = |command: &String| command.starts_with("Code: git rev-list");
        assert!(!machine.git.iter().any(is_look), "{:#?}", machine.git);
        assert_eq!(fixture.queued().len(), 3);
    }
}

// REQ-NFR-004 (D92): when a round has room for all, the rules for a crowded round cost nothing.
#[test]
fn a_round_with_room_for_all_asks_for_what_it_needs() {
    let fixture = Fixture::with_store("sha1");
    let commits = [60, 61].map(|at| fixture.commit(at, &[&format!("f{at}")]));
    let session = claude(CLAUDE_ID);
    let sub = format!("p/{CLAUDE_ID}/subagents/agent-a1b2c3d4e5f60718.jsonl");
    fixture.place(&sub, CLAUDE_SUB);
    let transcript = fixture.place(&format!("p/{CLAUDE_ID}.jsonl"), CLAUDE);
    let note = format!("{}/state/packed", fixture.register());
    let mut found = Vec::new();
    let mut drain = |seconds| {
        let mut machine = at(&fixture, seconds);
        fixture.drain_with(&mut machine);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        let totals = (machine.git.len(), machine.read.len(), machine.opened.len());
        let runs = |args: &str| machine.git.iter().filter(|cmd| cmd.ends_with(args)).count();
        let writes = (
            runs(" update-ref --stdin"),
            runs(" count-objects -v"),
            machine.reads_of(&note),
        );
        found.push((totals, writes));
    };
    let stop = |number| {
        let here = &fixture.code;
        let event = spoke(here, BEGIN + 95, Phase::Stop, &session, &transcript);
        fixture.queue(number, event);
    };
    // A turn that ends, a turn with a commit, a commit alone, and a turn in which nothing was written.
    stop(1);
    drain(100);
    stop(2);
    fixture.queue_commit(3, 60, &commits[0]);
    drain(101);
    fixture.queue_commit(4, 61, &commits[1]);
    drain(102);
    stop(5);
    drain(103);
    // Only the first round writes. D72 adds a transaction for the session refs before the ledger.
    // D102 replaces gc --auto with count-objects and adds one open and read of state/packed.
    assert_eq!(
        found,
        [
            ((8, 11, 12), (2, 1, 1)),
            ((19, 9, 10), (0, 0, 0)),
            ((19, 8, 9), (0, 0, 0)),
            ((12, 8, 9), (0, 0, 0)),
        ]
    );
}

/// The commands of a drain that decides a commit which was amended, beside another rewrite that leads to the new commit.
fn after_an_amend(other: How) -> Vec<String> {
    let fixture = Fixture::with_store("sha1");
    let old = fixture.commit(11, &["x"]);
    git_in(&fixture.code, &["checkout", "-q", "--detach", "HEAD~1"]);
    let new = commit_in(&fixture.code, 20, &["x"]);
    git_in(&fixture.code, &["branch", "-q", "-f", "main", "HEAD"]);
    let gone = CommitId::new(&"b".repeat(40)).unwrap();
    fixture.queue_commit(1, 11, &old);
    let pairs = [(How::Amend, old.clone()), (other, gone)];
    for (number, (how, from)) in (2..).zip(pairs) {
        let body = replaced(&fixture, 20, how, &[(from, new.clone())]);
        fixture.queue(number, body);
    }
    let mut machine = at(&fixture, 700);
    fixture.drain_with(&mut machine);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    let named = |command: String| command.replace(old.as_str(), "<old>");
    std::mem::take(&mut machine.git)
        .into_iter()
        .map(named)
        .collect()
}

// REQ-NFR-004 (ARCHITECTURE section 5.4): the reflog is one command, and only when the pairs are those of a squash.
#[test]
fn a_commit_that_can_be_temporary_costs_one_command() {
    let without = after_an_amend(How::Amend);
    let with = after_an_amend(How::Rebase);
    let is_log = |command: &&String| command.contains(" git log ");
    assert!(!without.iter().any(|command| is_log(&command)));
    assert_eq!(with.iter().filter(is_log).count(), 1);
    assert_eq!(with.len(), without.len() + 1);
}
