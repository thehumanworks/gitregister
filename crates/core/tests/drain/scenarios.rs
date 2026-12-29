//! "Decided again" of ARCHITECTURE section 5.2, as whole drains: what is recorded while the transcripts of open sessions
//! do not reach past the commit, and what is added when they do.

use register_core::drain::{Fault, Standing};
use register_core::event::{Body, Phase};
use register_core::ids::CommitId;
use register_core::record;

use crate::events::{DAY, ONE, TWO, commit, commit_id, key, name, session};
use crate::format::{call, edit, header, moment};
use crate::world::{World, say};

fn id() -> CommitId {
    commit_id('a', 1)
}

/// What `git commit` prints.
fn shown() -> String {
    format!("[main {}] x", &id().as_str()[..7])
}

/// A session that began at 50, edited a file at 90 and started `git commit` at 100, which made the commit at 101. Then
/// the hook of Git queued the event 5. The transcript does not have the end of the call yet.
fn committing() -> World {
    let mut world = World::new(102);
    world.add(1, Body::Session(session(50, ONE, Phase::Start)));
    world.write(ONE, &open_call());
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    world
}

fn before() -> String {
    header(ONE, None) + &edit(90, "src/a.rs")
}

fn open_call() -> String {
    before() + &call(100, None, "git commit -m x")
}

fn finished_call() -> String {
    before() + &call(100, Some((103, &shown())), "git commit -m x")
}

const FILES: &str = "claude-code:one assisted files:1";
const MADE: &str = "claude-code:one agent files:1 tool-commit";

// REQ-LINK-008, REQ-CAPTURE-009: the commit right after the call started.
#[test]
fn an_open_call_gives_the_files_and_the_event_stays() {
    // With the line of the call in the transcript, and before it is there.
    for text in [open_call(), before()] {
        let mut world = committing();
        world.write(ONE, &text);
        let rounds = world.drain();
        assert_eq!(rounds.len(), 1);
        assert_eq!(world.links(), [FILES]);
        assert!(world.has_event(5) && !world.has_event(1));
        // The commit is linked to the session, so the session is captured.
        assert_eq!(world.trees[&key(ONE)].len(), 1);
        assert!(world.log.is_empty() && world.tried().is_decided(&name(5)));
        assert_eq!(world.tried().count(&name(5)), 0);
    }
}

// REQ-LINK-008, REQ-CAPTURE-009: the transcript then has the end of the call and its output.
#[test]
fn a_finished_call_adds_the_tool_commit_and_the_event_goes() {
    let mut world = committing();
    world.drain();
    world.write(ONE, &finished_call());
    world.now = 110;
    world.add(6, Body::Session(session(109, ONE, Phase::Stop)));
    world.drain();
    // The first record stays, and the second one says more.
    assert_eq!(world.links(), [MADE, FILES]);
    assert!(world.queue.is_empty());
    assert!(world.log.is_empty());
}

/// What the ledger says of one commit.
fn links_of(world: &World, commit: &CommitId) -> Vec<String> {
    let mut links = Vec::new();
    for (_, bytes) in world.ledger.files() {
        if let Ok(record::Parsed::Known(record)) = record::parse(bytes)
            && let record::Body::Link(link) = record.body()
            && link.commit() == commit
        {
            links.push(say(link));
        }
    }
    links.sort();
    links
}

/// The commit of a person, which no session has to do with.
fn by_hand() -> CommitId {
    commit_id('b', 1)
}

/// In the second 100 a session starts `git commit`, a person commits a file of their own, and the call makes its commit,
/// whose process carries `markers`. The call is still open.
fn one_second(session: &str, markers: &[&str], lines: &str) -> World {
    let mut world = World::new(102);
    world.add(
        1,
        Body::Session(crate::events::session(50, session, Phase::Start)),
    );
    world.write(
        session,
        &(lines.to_string() + &call(100, None, "git commit -m x")),
    );
    world.made(&by_hand(), 100, &["mine.rs"]);
    world.add(4, Body::Commit(commit(100, &by_hand(), &[])));
    world.made(&id(), 100, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(100, &id(), markers)));
    world
}

// REQ-LINK-006, REQ-LINK-007, REQ-LINK-008 (ARCHITECTURE section 5.2, "Decided again"): while the call is open nobody knows which
// commit it makes, so its words give nothing yet. With its end each commit has what the output leaves, and nothing that was
// recorded before says too much.
#[test]
fn the_words_of_an_open_call_wait_for_its_output() {
    const CODEX: &str = "codex:one";
    let named = "claude-code:one agent env:claude-code files:1";
    let all_named = "claude-code:one agent env:claude-code files:1 tool-commit";
    let shown = shown();
    // The session, the marker, whether it edited the file, the output; then the links of the agent's commit before and
    // after, and those of the person's.
    type Row<'a> = (
        &'a str,
        &'a [&'a str],
        bool,
        &'a str,
        &'a [&'a str],
        &'a [&'a str],
        &'a [&'a str],
    );
    let rows: [Row<'_>; 5] = [
        (ONE, &[], true, &shown, &[FILES], &[MADE, FILES], &[]),
        // An output without a line, as of most rebases, says nothing, and the words count for both.
        (
            ONE,
            &[],
            true,
            "Successfully rebased",
            &[FILES],
            &[MADE, FILES],
            &["claude-code:one agent tool-commit"],
        ),
        // A marker that names the session does not wait.
        (
            ONE,
            &[ONE],
            true,
            &shown,
            &[named],
            &[named, all_named],
            &[],
        ),
        // One without a name goes where the call goes.
        (
            CODEX,
            &["codex"],
            true,
            &shown,
            &["codex:one assisted files:1"],
            &[
                "codex:one agent env:codex files:1 tool-commit",
                "codex:one assisted files:1",
            ],
            &[],
        ),
        (
            CODEX,
            &["codex"],
            false,
            &shown,
            &[],
            &["codex:one agent env:codex tool-commit"],
            &[],
        ),
    ];
    for (session, markers, has_edit, output, first, then, of_hand) in rows {
        let note = format!("{session} {markers:?} {has_edit} {output}");
        let edited = if has_edit {
            edit(90, "src/a.rs")
        } else {
            moment(90)
        };
        let lines = header(session, None) + &edited;
        let mut world = one_second(session, markers, &lines);
        world.drain();
        assert_eq!(links_of(&world, &id()), first, "{note}");
        assert_eq!(links_of(&world, &by_hand()), [""; 0], "{note}");
        assert!(world.has_event(4) && world.has_event(5), "{note}");
        // The call ends in the same second, and the answer after it is later.
        let ended = call(100, Some((100, output)), "git commit -m x") + &moment(103);
        world.write(session, &(lines + &ended));
        world.now = 110;
        world.add(
            6,
            Body::Session(crate::events::session(104, session, Phase::Stop)),
        );
        world.drain();
        assert_eq!(links_of(&world, &id()), then, "{note}");
        assert_eq!(links_of(&world, &by_hand()), of_hand, "{note}");
        assert!(world.queue.is_empty() && world.log.is_empty(), "{note}");
    }
}

// REQ-LINK-008: the call never ends in the transcript. When the day is over its words count as the table gives them.
#[test]
fn after_a_day_the_words_of_an_open_call_count() {
    let lines = header(ONE, None) + &edit(90, "src/a.rs");
    let mut world = one_second(ONE, &[], &lines);
    world.drain();
    world.now = 100 + DAY;
    world.drain();
    assert_eq!(world.links(), [FILES]);
    world.now += 1;
    world.drain();
    assert_eq!(links_of(&world, &id()), [MADE, FILES]);
    let of_hand = ["claude-code:one agent tool-commit"];
    assert_eq!(links_of(&world, &by_hand()), of_hand);
    assert!(world.queue.is_empty());
}

/// A commit that a person made while a session is open in the worktree and idle. No session has to do with it.
fn by_a_person() -> World {
    let mut world = committing();
    world.write(ONE, &(header(ONE, None) + &moment(90)));
    world
}

// REQ-LINK-008, REQ-NFR-004: drains without a new capture read nothing and ask Git nothing, for a commit with a link and
// for one without any.
#[test]
fn a_waiting_commit_costs_nothing_until_there_is_news() {
    assert_waits_for_free(committing(), &[FILES]);
    assert_waits_for_free(by_a_person(), &[]);
}

fn assert_waits_for_free(mut world: World, links: &[&str]) {
    world.drain();
    assert_eq!(world.links(), links);
    world.reads.clear();
    world.git = 0;
    // Other events come and go: of the session, but without a capture, and of a session elsewhere.
    world.add(6, Body::Session(session(105, ONE, Phase::Start)));
    let mut elsewhere = session(105, TWO, Phase::Stop);
    elsewhere.cwd = crate::events::path("/other");
    world.write(TWO, &(header(TWO, None) + &moment(104)));
    world.add(7, Body::Session(elsewhere));
    for _ in 0..3 {
        world.drain();
    }
    assert!(world.has_event(5) && !world.has_event(6) && !world.has_event(7));
    assert_eq!((world.reads.as_slice(), world.git), (&[key(TWO)][..], 0));
    world.reads.clear();
    // A stop is news when its transcript was not captured before.
    let is_captured = world.trees.contains_key(&key(ONE));
    world.add(8, Body::Session(session(106, ONE, Phase::Stop)));
    world.drain();
    assert_eq!((world.has_event(5), world.has_event(8)), (true, false));
    assert_eq!(world.git > 0, !is_captured);
    // And one whose transcript did not grow is none.
    world.git = 0;
    world.add(9, Body::Session(session(107, ONE, Phase::Stop)));
    world.drain();
    assert_eq!(
        (world.has_event(5), world.has_event(9), world.git),
        (true, false, 0)
    );
    assert_eq!(world.links(), links);
}

// REQ-NFR-004, REQ-NFR-007: when the file that says so is lost the commit is decided once more, and one that a newer
// version wrote is not read.
#[test]
fn a_lost_file_costs_one_decision() {
    let mut world = by_a_person();
    world.drain();
    let tried = std::mem::take(&mut world.tried);
    for (git, is_there) in [(2, true), (0, true)] {
        world.git = 0;
        world.drain();
        assert_eq!((world.git, world.has_event(5)), (git, is_there));
    }
    assert_eq!(world.tried, tried);
    world.tried = String::from_utf8(tried)
        .unwrap()
        .replace(":1}", ":3}")
        .into_bytes();
    let newer = world.tried.clone();
    for _ in 0..2 {
        world.git = 0;
        world.drain();
        assert_eq!((world.git, world.has_event(5)), (2, true));
    }
    assert_eq!(world.tried, newer);
}

/// Two open sessions. `ONE` runs a script that has "git commit" in its words from 95 to 120. `TWO` makes the commit at
/// 101 with a command that does not say so.
fn two_sessions() -> World {
    let mut world = World::new(102);
    for (n, one) in [(1, ONE), (2, TWO)] {
        world.add(n, Body::Session(session(50, one, Phase::Start)));
    }
    let words = call(95, Some((120, "ok")), "git commit --dry-run");
    world.write(ONE, &(header(ONE, None) + &edit(90, "src/a.rs") + &words));
    world.write(TWO, &(header(TWO, None) + &moment(99)));
    world.made(&id(), 101, &["src/a.rs"]);
    world.add(5, Body::Commit(commit(101, &id(), &[])));
    world
}

// REQ-LINK-007, REQ-LINK-008: the one with the words is not the one that committed.
#[test]
fn nothing_early_goes_to_the_session_that_did_not_commit() {
    let mut world = two_sessions();
    world.drain();
    assert_eq!(world.links(), [FILES]);
    assert!(world.has_event(5));
    // The transcript of the other one shows the commit ID.
    let made = call(100, Some((104, &shown())), "make release");
    world.write(TWO, &(header(TWO, None) + &moment(99) + &made));
    world.now = 110;
    world.add(6, Body::Session(session(109, TWO, Phase::Stop)));
    world.drain();
    assert_eq!(world.links(), [FILES, "claude-code:two agent tool-commit"]);
    assert!(world.queue.is_empty());
}

// REQ-LINK-008: the other one did something else, so the words count.
#[test]
fn the_words_count_when_the_other_transcript_reaches_past_the_commit() {
    let mut world = two_sessions();
    world.drain();
    let other = header(TWO, None) + &moment(99) + &call(100, Some((104, "ok")), "ls");
    world.write(TWO, &other);
    world.add(6, Body::Session(session(109, TWO, Phase::Stop)));
    world.drain();
    assert_eq!(world.links(), [MADE, FILES]);
    assert!(world.queue.is_empty());
}

// REQ-LINK-008: the other one ends without a word more. Nobody is waited for any longer.
#[test]
fn the_end_of_the_other_session_is_news() {
    let mut world = two_sessions();
    world.drain();
    // Its transcript was captured before, so its end makes no new snapshot.
    world.add(6, Body::Session(session(105, TWO, Phase::Stop)));
    world.drain();
    assert!(world.has_event(5));
    assert_eq!(world.links(), [FILES]);
    world.add(7, Body::Session(session(109, TWO, Phase::End)));
    world.drain();
    assert_eq!(world.links(), [MADE, FILES]);
    assert!(world.queue.is_empty());
}

// REQ-LINK-008, REQ-CAPTURE-009: nothing ever arrives. When the day is over the commit is decided once more, and goes.
#[test]
fn after_a_day_the_event_goes_with_what_was_decided() {
    let mut world = committing();
    world.drain();
    world.git = 0;
    world.now = 101 + DAY;
    world.drain();
    assert!(world.has_event(5));
    assert_eq!(world.git, 0);
    world.now += 1;
    world.drain();
    assert!(world.queue.is_empty());
    assert_eq!(world.links(), [FILES]);
    // How it stands, and what it changed.
    assert_eq!(world.git, 2);
    assert!(world.log.is_empty() && world.set_aside.is_empty());
}

// REQ-LINK-007, REQ-LINK-008: the other session never says a word more, and never ends. It does not take the evidence
// from the one with the words.
#[test]
fn after_a_day_nobody_is_waited_for() {
    let mut world = two_sessions();
    world.drain();
    assert_eq!(world.links(), [FILES]);
    world.now = 102 + DAY;
    world.drain();
    assert_eq!(world.links(), [MADE, FILES]);
    assert!(world.queue.is_empty());
}

// REQ-LINK-008 (FORMATS section 6): the transcript grows while a rebase makes the commit wait, and is not captured again.
// The commit is decided right after the rebase.
#[test]
fn a_capture_during_a_rebase_counts_after_the_rebase() {
    let mut world = committing();
    world.drain();
    assert!(world.tried().is_decided(&name(5)));
    world.commits.get_mut(&id()).unwrap().standing = Standing::Busy;
    // A rebase alone is no news.
    world.git = 0;
    world.drain();
    assert!(world.tried().is_decided(&name(5)));
    assert_eq!(world.git, 0);
    world.write(ONE, &finished_call());
    world.add(6, Body::Session(session(109, ONE, Phase::Stop)));
    world.drain();
    assert!(world.has_event(5) && !world.has_event(6));
    assert!(!world.tried().is_decided(&name(5)));
    // While it goes on, a drain asks how the commit stands, and nothing else.
    world.git = 0;
    world.reads.clear();
    world.drain();
    assert_eq!((world.git, world.reads.len()), (1, 0));
    assert_eq!(world.links(), [FILES]);
    world.commits.get_mut(&id()).unwrap().standing = Standing::Here;
    world.drain();
    assert_eq!(world.links(), [MADE, FILES]);
    assert!(world.queue.is_empty());
}

// REQ-LINK-008: the call ends in the transcript, and no capture says so. The last decision makes up for it.
#[test]
fn a_transcript_that_no_event_told_of_counts_when_the_day_is_over() {
    let mut world = committing();
    world.drain();
    world.write(ONE, &finished_call());
    world.now = 101 + DAY;
    world.drain();
    assert_eq!(world.links(), [FILES]);
    world.now = 102 + DAY;
    world.drain();
    assert_eq!(world.links(), [MADE, FILES]);
    assert!(world.queue.is_empty());
}

// REQ-LINK-008, REQ-CAPTURE-008: the last decision can fail, and then it is tried again like any other.
#[test]
fn a_last_decision_that_fails_is_made_again() {
    let mut world = committing();
    world.drain();
    world.now = 102 + DAY;
    world.commits.get_mut(&id()).unwrap().standing = Standing::Failed(Fault::Git);
    world.drain();
    assert!(world.has_event(5));
    world.commits.get_mut(&id()).unwrap().standing = Standing::Here;
    world.drain();
    assert!(world.queue.is_empty() && world.set_aside.is_empty());
    assert_eq!(world.links(), [FILES]);
}

// REQ-CAPTURE-008, REQ-LINK-008: the round in which the transcript had grown could not ask Git. The next drain has no
// news, and decides all the same.
#[test]
fn a_failed_decision_is_made_up_for() {
    let mut world = committing();
    world.drain();
    world.write(ONE, &finished_call());
    world.add(6, Body::Session(session(109, ONE, Phase::Stop)));
    world.commits.get_mut(&id()).unwrap().standing = Standing::Failed(Fault::Git);
    world.drain();
    assert!(world.has_event(5) && !world.has_event(6));
    assert_eq!(world.links(), [FILES]);
    world.commits.get_mut(&id()).unwrap().standing = Standing::Here;
    world.drain();
    assert_eq!(world.links(), [MADE, FILES]);
    assert!(world.queue.is_empty());
}

// REQ-LINK-008: a commit that no drain saw for days is decided all the same.
#[test]
fn a_late_commit_is_decided_once() {
    let mut world = committing();
    world.now = 101 + 9 * DAY;
    world.drain();
    assert_eq!(world.links(), [FILES]);
    assert!(world.queue.is_empty());
}
