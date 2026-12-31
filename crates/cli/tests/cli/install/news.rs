//! Commits of a session one right after the other, with the hooks that `init` put in place (ARCHITECTURE section 5.2, "Decided
//! again"): each has its link, whichever drain captured the session.

use std::fs::File;
use std::time::{Duration, SystemTime};

use register_core::event::{Event, Phase};

use super::World;
use super::drained::wait_until;
use super::rewritten::{commit, shown};
use super::squashed::{goes_on, short, tells_the_rest};
use crate::drain::{CLAUDE_ID, claude, name, spoke};

/// Two commits wait for the transcript, the drain of the third one captures it, and the stop after that brings nothing new.
fn assert_all_are_linked(is_told: bool) {
    let mut world = World::new();
    world.ok(&["init"]);
    if is_told {
        world.tells("SessionStart");
    }
    world.begins_to_work();
    let mut made = Vec::new();
    // Whoever is at work on the queue has ended when a drain returns.
    for file in ["f0", "f1"] {
        made.push(commit(&world, file, "text"));
        world.drains();
    }
    assert_eq!(world.waiting(), 2);
    // No commit of this test is later than what was said last. The file is no new one, of which nobody can tell whether it is
    // still written to and which each drain reads again.
    world.write_transcript(3600);
    let transcript = File::options().write(true).open(world.transcript());
    let earlier = SystemTime::now() - Duration::from_secs(3600);
    transcript.unwrap().set_modified(earlier).unwrap();
    made.push(commit(&world, "f2", "text"));
    world.drains();
    world.env.clear();
    world.tells("Stop");
    world.drains_until_empty();
    assert_eq!(world.waiting(), 0);
    for commit in &made {
        let links = shown(&world, commit);
        let [link] = &links[..] else {
            panic!("{links:?}")
        };
        assert!(link.contains("env:claude-code"), "{link}");
    }
}

// REQ-LINK-001, REQ-LINK-008: nobody told that the session began.
#[test]
fn every_commit_of_a_session_that_a_search_found_is_linked() {
    assert_all_are_linked(false);
}

// REQ-LINK-001, REQ-LINK-008: the hook at the start of the session ran.
#[test]
fn every_commit_of_a_session_that_a_commit_captured_is_linked() {
    assert_all_are_linked(true);
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (ARCHITECTURE section 5.1): the turn of an agent has ended, and a person amends its commit. The
// drain that the new commit starts finds both, and Git has not named the pair yet: another hook of the user, after that of the
// register, takes its time. The old commit is still there for the drain that comes after the pair.
#[test]
fn a_commit_that_is_amended_when_the_session_stops_keeps_its_session() {
    let mut world = World::new();
    world.ok(&["init"]);
    world.begins_to_work();
    let old = commit(&world, "f1", "text");
    world.env.clear();
    world.drains();
    assert_eq!(world.waiting(), 1);

    let (hook, reached, goes) = (
        world.hook("post-commit"),
        world.dir.at("reached"),
        world.dir.at("goes"),
    );
    let own = std::fs::read_to_string(&hook).unwrap();
    // It ends when the directory of the test is gone, and at the latest after five minutes.
    let waits = format!(
        "touch '{reached}'\nn=0; while [ -e '{reached}' ] && [ ! -e '{goes}' ]; do n=$((n + 1)); [ $n -gt 6000 ] && exit 1; sleep 0.05; done\n"
    );
    world.put(&hook, format!("{own}\n{waits}").as_bytes(), 0o755);
    // Its last words are from before the commit. The event is put there by hand, because the hook for it starts one more drain.
    world.write_transcript_without_calls();
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap();
    let stopped = spoke(
        &world.code(),
        now.as_secs(),
        Phase::Stop,
        &claude(CLAUDE_ID),
        &world.transcript(),
    );
    let event = format!("{}/events/{}", world.register(), name(1));
    crate::write(&event, Event::new(stopped).unwrap().encode());

    goes_on(&mut world, false);
    let mut amend = world.command("git", &["commit", "-q", "--amend", "-m", "in other words"]);
    let mut amend = amend.spawn().unwrap();
    wait_until("the hook", || std::fs::exists(&reached).unwrap());
    wait_until("the stop", || !std::fs::exists(&event).unwrap());
    // The drain has ended when its lock is free.
    drop(world.hold_queue());
    std::fs::write(&goes, "").unwrap();
    assert!(amend.wait().unwrap().success());
    world.env.clear();
    tells_the_rest(&world);
    assert_eq!(world.origins("HEAD"), short(std::slice::from_ref(&old)));
    let links = shown(&world, &old);
    assert!(links[0].contains("env:claude-code"), "{links:?}");
}
