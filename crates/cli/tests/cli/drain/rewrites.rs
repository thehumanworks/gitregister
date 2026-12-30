//! Commits that Git replaced (ARCHITECTURE section 5.4), from the event to what `show` says. The hooks themselves are in
//! `install::rewritten`.

use std::fs;

use register_core::event::{Body, Pairs, Phase, Rewrite};
use register_core::ids::{CommitId, Time};
use register_core::record::Rewrite as How;
use register_kernel::names::LEDGER_REF;

use super::commits::{BEGIN, commit_in, link, made};
use super::waiting::{at, behind};
use super::{CLAUDE, CLAUDE_ID, CODEX_ID, absolute, claude, codex, name, spoke};
use crate::disturbed::Disturbed;
use crate::{Fixture, copy, git, run_on};

/// The event of the hook about commits that were replaced in the first worktree.
pub fn replaced(fixture: &Fixture, seconds: u64, how: How, pairs: &[(CommitId, CommitId)]) -> Body {
    Body::Rewrite(Rewrite {
        at: Time::new(BEGIN + seconds).unwrap(),
        worktree: absolute(&fixture.code),
        how,
        pairs: Pairs::new(pairs.to_vec()).unwrap(),
    })
}

/// A repository with a commit that is linked to a session by its marker, and an empty queue.
pub fn linked(format: &str) -> (Fixture, CommitId) {
    let fixture = Fixture::with_store(format);
    let commit = fixture.commit(11, &["x"]);
    let transcript = fixture.place("p/s.jsonl", fixture.told(CLAUDE, &commit));
    let session = claude(CLAUDE_ID);
    fixture.queue(
        1,
        spoke(&fixture.code, BEGIN + 12, Phase::End, &session, &transcript),
    );
    let markers = [("claude-code", Some(CLAUDE_ID))];
    fixture.queue(2, made(&fixture.code, 11, &commit, &markers));
    fixture.drain();
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert_eq!(fixture.links(&commit).len(), 1);
    (fixture, commit)
}

// REQ-LINEAGE-001, REQ-CAPTURE-009: the next answer has the links, and `show` says where they come from. The kind of the
// rewrite is told, and a second event of the same pair writes nothing.
#[test]
fn a_replaced_commit_hands_its_links_on() {
    for (format, how, tag, words) in [
        ("sha1", How::Amend, "rewrite:amend", "which was amended"),
        ("sha256", How::Rebase, "rewrite:rebase", "which was rebased"),
    ] {
        let (fixture, old) = linked(format);
        git(&fixture.code, &["checkout", "-q", "--detach", "HEAD~1"]);
        let new = commit_in(&fixture.code, 20, &["x"]);
        fixture.queue(
            3,
            replaced(&fixture, 20, how, &[(old.clone(), new.clone())]),
        );
        let expected = link(claude(CLAUDE_ID), "rewritten", &[tag]);
        assert_eq!(fixture.links(&new), [expected]);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        let shown = fixture.run(&["show", "HEAD"]).out;
        let reason = format!("copied from {}, {words} ({tag})", &old.as_str()[..12]);
        assert!(shown.contains(&reason), "{shown}");
        assert!(
            shown.contains(CLAUDE_ID) && shown.contains("rewritten"),
            "{shown}"
        );

        let ledger = || git(fixture.store(), &["rev-parse", LEDGER_REF]);
        let before = ledger();
        fixture.queue(3, replaced(&fixture, 30, how, &[(old, new)]));
        fixture.drain();
        assert_eq!((ledger(), fixture.queued()), (before, vec![]));
    }
}

/// A repository in which a commit waits for the transcript of its session, was amended at second 30, and the rewrite was
/// handled as far as that goes. With them come the new commit, the transcript, and what it says later.
pub fn waiting() -> (Fixture, [CommitId; 2], String, String) {
    let (fixture, old, transcript, text) = behind();
    let session = codex(CODEX_ID);
    let stopped = spoke(
        &fixture.code,
        BEGIN + 12,
        Phase::Stop,
        &session,
        &transcript,
    );
    fixture.queue(3, stopped);
    fixture.drain_with(&mut at(&fixture, 20));
    git(&fixture.code, &["checkout", "-q", "-B", "main", "HEAD~1"]);
    let new = commit_in(&fixture.code, 30, &["x"]);
    let pairs = [(old.clone(), new.clone())];
    fixture.queue(4, replaced(&fixture, 30, How::Amend, &pairs));
    fixture.drain_with(&mut at(&fixture, 31));
    assert_eq!(fixture.queued(), [name(2), name(4)]);
    let decided = format!("\"decided\":[\"{}\",\"{}\"]", name(2), name(4));
    assert!(fixture.tried().contains(&decided), "{}", fixture.tried());
    (fixture, [old, new], transcript, text)
}

/// Asserts that a drain at this second asks Git nothing, takes no lock and writes nothing.
#[track_caller]
fn costs_nothing(fixture: &Fixture, seconds: u64) {
    let before = fixture.everything();
    for command in [&["drain"][..], &["show", "HEAD"]] {
        let mut machine = at(fixture, seconds);
        machine.drains = true;
        let ran = run_on(command, &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        assert_eq!(machine.locked, 0, "{command:?} at {seconds}");
        if command == ["drain"] {
            assert_eq!(machine.git, [""; 0], "at {seconds}");
        }
    }
    assert!(
        fixture.everything() == before,
        "something was written at {seconds}"
    );
}

// REQ-CAPTURE-009, REQ-NFR-004 (ARCHITECTURE section 5.1, DECISIONS D56): a rewrite that waits for its old commit costs
// nothing until there is news, and an event that is no news for it costs what it costs without the rewrite.
#[test]
fn a_rewrite_that_waits_for_its_commit_costs_nothing() {
    let (fixture, [old, new], transcript, text) = waiting();
    for seconds in [32, 89, 91, 3600] {
        costs_nothing(&fixture, seconds);
    }
    let start = fixture.dir.at("start");
    copy(&fixture.register(), &start);
    // Another commit, and a session that works elsewhere.
    let other = made(&fixture.code, 60, &fixture.commit(60, &["y"]), &[]);
    let elsewhere = fixture.place("p/s.jsonl", CLAUDE);
    let session = claude(CLAUDE_ID);
    let session = spoke("/work", BEGIN + 60, Phase::Stop, &session, &elsewhere);
    for event in [other, session] {
        let drain = |has_rewrite: bool| {
            copy(&start, &fixture.register());
            fixture.queue(5, event.clone());
            if !has_rewrite {
                fs::remove_file(format!("{}/events/{}", fixture.register(), name(4))).unwrap();
            }
            let mut machine = at(&fixture, 61);
            fixture.drain_with(&mut machine);
            (machine.git, machine.locked)
        };
        let without = drain(false);
        assert_eq!(drain(true), without);
        let queued = fixture.queued();
        assert!(queued.contains(&name(2)) && queued.contains(&name(4)));
        costs_nothing(&fixture, 62);
    }

    fixture.place("c/s.jsonl", &text);
    let session = codex(CODEX_ID);
    let stopped = spoke(
        &fixture.code,
        BEGIN + 100,
        Phase::Stop,
        &session,
        &transcript,
    );
    fixture.queue(6, stopped);
    fixture.drain_with(&mut at(&fixture, 101));
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    let own = link(session.clone(), "agent", &["tool-commit"]);
    assert_eq!(fixture.links(&old), [own]);
    let copied = link(session, "rewritten", &["rewrite:amend"]);
    assert_eq!(fixture.links(&new), [copied]);
}

// REQ-CAPTURE-009, REQ-NFR-004 (ARCHITECTURE section 5.1): for a minute Git can still tell what became of a new commit that
// is not there. Until then nothing is asked, and then the event goes.
#[test]
fn a_rewrite_that_waits_for_its_minute_costs_nothing() {
    let (fixture, old) = linked("sha1");
    let gone = CommitId::new(&"b".repeat(40)).unwrap();
    fixture.queue(3, replaced(&fixture, 20, How::Amend, &[(old, gone)]));
    fixture.drain_with(&mut at(&fixture, 21));
    assert_eq!(fixture.queued(), [name(3)]);
    assert!(fixture.tried().contains(&name(3)), "{}", fixture.tried());
    costs_nothing(&fixture, 22);
    costs_nothing(&fixture, 80);
    fixture.drain_with(&mut at(&fixture, 81));
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    assert!(fixture.tried().contains("\"decided\":[]"));
}

// REQ-LINEAGE-001, REQ-INST-006 (ARCHITECTURE section 5.1, DECISIONS D56): one of two rewrites that hang together failed
// twice before the other came. Both are set aside, so `repair` puts back a chain that passes the links on.
#[test]
fn a_chain_that_failed_is_put_back_whole() {
    for first in [3, 4] {
        let (fixture, old) = linked("sha1");
        let gone = CommitId::new(&"b".repeat(40)).unwrap();
        let new = fixture.commit(22, &["y"]);
        let queue = |number: u64| {
            let pair = match number {
                3 => (old.clone(), gone.clone()),
                _ => (gone.clone(), new.clone()),
            };
            fixture.queue(number, replaced(&fixture, 18 + number, How::Amend, &[pair]));
        };
        let drain = || {
            let mut machine = at(&fixture, 25);
            machine.refuses = Some("Code: git cat-file --batch-check");
            fixture.drain_with(&mut machine);
        };
        queue(first);
        drain();
        drain();
        queue(7 - first);
        drain();
        let failed = fixture.names("events/failed");
        assert_eq!(failed, [name(3), name(4)], "{first}");
        assert!(fixture.queued().is_empty());
        let ran = fixture.run(&["repair"]);
        assert!(
            ran.out.contains("put back 2 events: 2 settled"),
            "{}",
            ran.out
        );
        let copied = link(claude(CLAUDE_ID), "rewritten", &["rewrite:amend"]);
        assert!(fixture.links(&new).contains(&copied), "{first}");
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-009: a commit that nobody has looked at was replaced, and its rewrite is behind so many others
// that the first round is not given it. The commit is decided all the same, and the link follows.
#[test]
fn a_commit_is_decided_when_its_rewrite_has_no_place_yet() {
    let (fixture, old, transcript, text) = behind();
    fixture.place("c/s.jsonl", &text);
    git(&fixture.code, &["checkout", "-q", "-B", "main", "HEAD~1"]);
    let new = commit_in(&fixture.code, 30, &["x"]);
    let session = codex(CODEX_ID);
    let stopped = spoke(
        &fixture.code,
        BEGIN + 12,
        Phase::Stop,
        &session,
        &transcript,
    );
    fixture.queue(3, stopped);
    let others = (0..250).map(|n| {
        let id = |digit: char| CommitId::new(&format!("{digit}{n:039x}")).unwrap();
        (id('d'), id('e'))
    });
    let others: Vec<(CommitId, CommitId)> = others.collect();
    // A round takes 10,000 pairs, and one more event is looked at.
    for number in 10..51 {
        fixture.queue(number, replaced(&fixture, 30, How::Rebase, &others));
    }
    let pairs = [(old.clone(), new.clone())];
    fixture.queue(99, replaced(&fixture, 30, How::Amend, &pairs));
    fixture.drain_with(&mut at(&fixture, 100));
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
    let own = link(session.clone(), "agent", &["tool-commit"]);
    assert_eq!(fixture.links(&old), [own]);
    let copied = link(session, "rewritten", &["rewrite:amend"]);
    assert_eq!(fixture.links(&new), [copied]);
}

// REQ-NFR-004, REQ-LINEAGE-001: 1,000 pairs, in four events of the hook, cost as many commands of Git as one.
#[test]
fn many_pairs_cost_as_many_commands_as_one() {
    let commands = |pairs: usize| {
        let (fixture, old) = linked("sha1");
        fixture.commit_all((0..pairs).map(|n| (30 + n as u64, format!("f{n}"))));
        let list = format!("main~{pairs}..main");
        let news = git(&fixture.code, &["rev-list", &list]);
        let news = news.lines().map(|id| CommitId::new(id).unwrap());
        // The first one had a session, and nothing is known of the others.
        let olds = (1..pairs).map(|n| CommitId::new(&format!("{n:040x}")).unwrap());
        let pairs: Vec<_> = [old].into_iter().chain(olds).zip(news).collect();
        for (number, pairs) in (3..).zip(pairs.chunks(250)) {
            fixture.queue(number, replaced(&fixture, 2000, How::Rebase, pairs));
        }
        let mut machine = Disturbed::new(&fixture.code);
        fixture.drain_with(&mut machine);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        assert_eq!(fixture.links(&pairs[0].1).len(), 1);
        machine.git.len()
    };
    let one = commands(1);
    println!("{one} commands of Git");
    assert!(one < 20, "{one}");
    assert_eq!(commands(1000), one);
}

// REQ-LINEAGE-001, REQ-CAPTURE-009: Git calls `post-rewrite` before it has ended the rebase, and calls nothing after it. The
// drain that this hook starts waits for the end, without the lock, and for ten seconds at most. Others do not wait: a
// command that a person runs, an amend in the middle of a rebase, and one that finds an event of long ago.
#[test]
fn a_drain_waits_for_the_end_of_the_rebase_that_started_it() {
    const NEVER: usize = usize::MAX;
    let drain: &[&str] = &["drain"];
    for (command, how, later, ends, pauses, is_done) in [
        (drain, How::Rebase, 0, 3, 3, true),
        (drain, How::Rebase, 10, 1, 1, true),
        (drain, How::Rebase, 0, 0, 0, true),
        (drain, How::Rebase, 0, NEVER, 200, false),
        (drain, How::Rebase, 11, 1, 0, false),
        (drain, How::Amend, 0, 1, 0, false),
        (&["show", "HEAD"], How::Rebase, 0, 1, 0, false),
    ] {
        for directory in ["rebase-merge", "rebase-apply"] {
            let what = format!("{command:?} {how:?} {later} {ends} {directory}");
            let (fixture, old) = linked("sha1");
            let new = fixture.commit(20, &["y"]);
            fixture.queue(3, replaced(&fixture, 20, how, &[(old, new.clone())]));
            let rebase = format!("{}/.git/{directory}", fixture.code);
            if ends > 0 {
                fs::create_dir(&rebase).unwrap();
            }
            let mut machine = at(&fixture, 20 + later);
            machine.drains = true;
            let mut left = ends;
            machine.instead_of_pause = Some(Box::new(move || {
                left -= 1;
                if left == 0 {
                    fs::remove_dir(&rebase).unwrap();
                }
            }));
            let ran = run_on(command, &mut machine);
            assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{what}");
            assert_eq!(machine.pauses, pauses, "{what}");
            // An event that has to wait is no work, so the lock is not taken.
            let expected = if is_done { vec![] } else { vec![name(3)] };
            assert_eq!(fixture.queued(), expected, "{what}");
            assert_eq!(machine.locked > 0, is_done, "{what}");
            assert_eq!(fixture.log(), "", "{what}");
        }
    }
}

// REQ-CAPTURE-008: nobody knows whether Git is at work in a worktree that cannot be looked at, so it is not waited for.
#[test]
fn a_worktree_that_cannot_be_looked_at_is_not_waited_for() {
    let (fixture, old) = linked("sha1");
    let new = fixture.commit(20, &["y"]);
    let worktree = fixture.dir.at("closed");
    // A file of more bytes than a file that leads to a Git directory can have.
    crate::write(&format!("{worktree}/.git"), &[b'x'; 100_000]);
    let Body::Rewrite(mut event) = replaced(&fixture, 20, How::Rebase, &[(old, new)]) else {
        panic!("no rewrite");
    };
    event.worktree = absolute(&worktree);
    fixture.queue(3, Body::Rewrite(event));
    let mut machine = at(&fixture, 20);
    machine.instead_of_pause = Some(Box::new(|| {}));
    fixture.drain_with(&mut machine);
    assert_eq!((machine.pauses, fixture.queued()), (0, vec![name(3)]));
}

// REQ-CAPTURE-008: Git cannot say whether the new commits are there, or the ledger cannot be read. The event stays, and is
// set aside after the third time as every other.
#[test]
fn a_rewrite_is_tried_three_times() {
    for word in ["rev-list --stdin", "Code: git cat-file --batch-check"] {
        let (fixture, old) = linked("sha1");
        let new = fixture.commit(20, &["y"]);
        fixture.queue(3, replaced(&fixture, 20, How::Amend, &[(old, new.clone())]));
        let try_it = || {
            let mut machine = at(&fixture, 20);
            machine.refuses = Some(word);
            fixture.drain_with(&mut machine);
        };
        try_it();
        try_it();
        assert_eq!(fixture.queued(), [name(3)], "{word}");
        let logged = fixture.logged();
        assert!(
            logged
                .iter()
                .all(|line| line.starts_with("drain-link git ")),
            "{logged:?}"
        );
        try_it();
        assert_eq!(fixture.queued(), [""; 0], "{word}");
        assert_eq!(fixture.names("events/failed"), [name(3)], "{word}");
    }
}

/// A temporary commit and its replacement, with a real pick in the reflog. The rebase pair has a
/// name earlier than the other events, as it can when the clock goes back.
fn squashed() -> (Fixture, [CommitId; 2]) {
    let (fixture, old) = linked("sha1");
    let code = &fixture.code;
    git(code, &["checkout", "-q", "--detach", "HEAD~1"]);
    let tree = git(code, &["rev-parse", "HEAD^{tree}"]);
    let first = git(
        code,
        &["commit-tree", "-p", "HEAD", "-m", "pick", tree.trim()],
    );
    let temporary = CommitId::new(first.trim()).unwrap();
    let new = fixture.commit(20, &["x"]);
    git(
        code,
        &[
            "update-ref",
            "-m",
            "rebase (pick): pick",
            "HEAD",
            temporary.as_str(),
        ],
    );
    git(
        code,
        &[
            "update-ref",
            "-m",
            "rebase (fixup): end",
            "HEAD",
            new.as_str(),
        ],
    );

    let markers = [("claude-code", Some(CLAUDE_ID))];
    fixture.queue(3, made(code, 19, &temporary, &markers));
    fixture.queue(
        4,
        replaced(&fixture, 20, How::Amend, &[(temporary, new.clone())]),
    );
    fixture.queue(
        0,
        replaced(&fixture, 20, How::Rebase, &[(old.clone(), new.clone())]),
    );
    (fixture, [old, new])
}

// REQ-LINEAGE-001, REQ-CAPTURE-009 (ARCHITECTURE section 5.4): the rebase ends between the look under the
// lock and the question whether Git is busy. Its temporary commit has the agent's marker too. Deciding its
// amend on its own leaves the squash with an extra origin that no later round can take away.
// model: Squash.OnlyRealOrigins, Squash.EveryOriginArrives
#[test]
fn a_squash_ends_between_the_listing_and_the_question() {
    for (backend, reader) in [("rebase-merge", false), ("rebase-apply", true)] {
        let (fixture, [_, new]) = squashed();
        let code = &fixture.code;
        let pair = format!("{}/events/{}", fixture.register(), name(0));
        let staged = format!("{}/pair", fixture.register());
        fs::rename(&pair, &staged).unwrap();

        let busy = format!("{code}/.git/{backend}");
        let mut start = Some(busy.clone());
        let mut machine = at(&fixture, 22);
        machine.before_lock = Some(Box::new(move || {
            if let Some(path) = start.take() {
                fs::create_dir(path).unwrap();
            }
        }));
        let end = busy.clone();
        machine.after_read = Some(Box::new(move |path| {
            // news() asks after the look, before the round asks about the commits.
            if path.contains("/state/sessions/") && std::path::Path::new(&end).exists() {
                fs::rename(&staged, &pair).unwrap();
                fs::remove_dir(&end).unwrap();
            }
        }));
        if reader {
            machine.drains = true;
            let ran = run_on(&["show", "HEAD"], &mut machine);
            assert_eq!(ran.status, 0, "{}", ran.err);
        } else {
            fixture.drain_with(&mut machine);
        }
        assert!(!std::path::Path::new(&busy).exists());
        // A reader did not take the pair that came later, and neither drain wrote an amend alone.
        assert_eq!(fixture.queued(), [name(0), name(3), name(4)], "{backend}");
        fixture.drain_with(&mut at(&fixture, 23));
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        let expected = link(claude(CLAUDE_ID), "rewritten", &["rewrite:rebase"]);
        assert_eq!(fixture.links(&new), [expected], "{backend}");
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-009: if the rebase event goes first and the drain dies, the next
// drain can copy a temporary origin. If removing a prerequisite fails, the rebase stays as well.
// model: Squash.OnlyRealOrigins, Squash.EveryOriginArrives
#[test]
fn the_squash_pairs_outlive_the_amend_even_when_the_clock_went_back() {
    use crate::disturbed::Fault;
    use std::cell::Cell;
    use std::rc::Rc;

    let (fixture, [old, new]) = squashed();
    let start = fixture.dir.at("start");
    copy(&fixture.register(), &start);
    // Count the calls up to and including the removal of each file.
    let count = Rc::new([0, 3, 4].map(|_| Cell::new(0)));
    let calls = Rc::clone(&count);
    let mut machine = at(&fixture, 22);
    let paths = [0, 3, 4].map(|n| format!("{}/events/{}", fixture.register(), name(n)));
    machine.before_each = Some(Box::new(move || {
        for (path, call) in paths.iter().zip(calls.iter()) {
            if std::path::Path::new(path).exists() {
                call.set(call.get() + 1);
            }
        }
    }));
    fixture.drain_with(&mut machine);
    assert!(fixture.queued().is_empty());
    let [rebase, commit, amend] = count.each_ref().map(Cell::get);
    assert!(rebase > commit && rebase > amend);
    for (call, fault, remaining) in [
        (commit, Fault::EndsAfter, vec![name(0), name(4)]),
        (amend, Fault::EndsAfter, vec![name(0)]),
        (amend, Fault::Fails, vec![name(0), name(4)]),
        (commit, Fault::Fails, vec![name(0), name(3)]),
    ] {
        copy(&start, &fixture.register());
        let mut machine = at(&fixture, 22);
        machine.fault = Some((call, fault));
        fixture.drain_with(&mut machine);
        drop(machine);
        assert_eq!(fixture.queued(), remaining, "{fault:?} at {call}");
        fixture.drain_with(&mut at(&fixture, 23));
        if call == commit && fault == Fault::Fails {
            // The amend retired, so no pair now names the unreachable temporary commit.
            // Its minute starts at the restart (§5.1), not at the time of the event.
            assert_eq!(fixture.queued(), [name(3)]);
            let note = format!("\"unreached\":{{\"{}\":{}}}", name(3), BEGIN + 23);
            assert!(fixture.tried().contains(&note), "{}", fixture.tried());
            fixture.drain_with(&mut at(&fixture, 82));
            assert_eq!(fixture.queued(), [name(3)]);
            fixture.drain_with(&mut at(&fixture, 83));
            assert!(!fixture.tried().contains("unreached"));
        }
        assert!(fixture.queued().is_empty(), "{fault:?} at {call}");
        assert!(fixture.names("events/failed").is_empty());
        let ran = fixture.run(&["show", new.as_str(), "--json"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let answer = ran.json();
        let expected = link(claude(CLAUDE_ID), "rewritten", &["rewrite:rebase"]);
        assert_eq!(super::commits::links_in(&answer), [expected], "{fault:?}");
        let commit = &answer.get("commits").unwrap().as_array().unwrap()[0];
        let session = &commit.get("sessions").unwrap().as_array().unwrap()[0];
        let record = &session.get("links").unwrap().as_array().unwrap()[0];
        assert_eq!(record.get("origin").unwrap().as_str(), Some(old.as_str()));
    }
}
