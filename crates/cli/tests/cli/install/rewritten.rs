//! Amend and rebase with the hooks that `init` put in place: the new commits have the sessions of the old ones (REQ-LINEAGE-001,
//! ARCHITECTURE section 5.4). Nothing is run between the work with Git and the look at its outcome.

use std::process::Command;

use register_kernel::names::LEDGER_REF;

use super::World;
use super::drained::wait_until;
use crate::drain::CLAUDE_ID;
use crate::git;

/// Files that the session edited, as its transcript says.
const EDITED: [&str; 2] = ["plan.txt", "beds/north.txt"];

impl World {
    /// What Git runs is run by the agent from here on.
    fn begins_to_work(&mut self) {
        for (name, value) in [("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", CLAUDE_ID)] {
            self.env.push((name.to_string(), value.to_string()));
        }
    }

    /// A person is at work again. Git makes the same commit again within one second, unless somebody else does it.
    fn is_taken_over(&mut self) {
        let other = ("GIT_COMMITTER_NAME".to_string(), "Another".to_string());
        self.env = vec![other];
    }
}

/// A world in which a session made `count` commits after the first one, each of a file of its own, and ended. All
/// that is recorded, and the queue is empty.
fn with_commits(format: &str, count: usize) -> (World, Vec<String>) {
    let mut world = World::with_format(format);
    world.ok(&["init"]);
    world.begins_to_work();
    // One drain finds all of it, so that no commit waits for the transcript.
    let queue = world.hold_queue();
    let made = (0..count).map(|n| commit(&world, &format!("f{n}"), "text"));
    let made = made.collect();
    world.env.clear();
    world.says("SessionEnd");
    drop(queue);
    wait_until("the commits", || world.waiting() == 0);
    world.is_taken_over();
    (world, made)
}

/// Commits a file with this text, and gives the ID.
fn commit(world: &World, file: &str, text: &str) -> String {
    world.put(
        &world.dir.at(&format!("code/{file}")),
        text.as_bytes(),
        0o644,
    );
    world.git(&["add", file]);
    world.git(&["commit", "-q", "-m", file]);
    world.id("HEAD")
}

/// What `show` says of the links of a commit: the kind, and the reason.
fn shown(world: &World, commit: &str) -> Vec<String> {
    let out = world.ok(&["show", commit]);
    assert!(out.contains(CLAUDE_ID), "{out}");
    let words = out.lines().map(|line| line.split_whitespace().collect());
    words
        .filter_map(|words: Vec<&str>| match words.split_first() {
            Some((&"link", rest)) => Some(rest.join(" ")),
            _ => None,
        })
        .collect()
}

fn from(old: &str, how: &str, tag: &str) -> String {
    format!(
        "rewritten copied from {}, which was {how} ({tag})",
        &old[..12]
    )
}

fn amended(old: &str) -> String {
    from(old, "amended", "rewrite:amend")
}

fn rebased(old: &str) -> String {
    from(old, "rebased", "rewrite:rebase")
}

fn ledger(world: &World) -> String {
    git(
        format!("{}/store.git", world.register()),
        &["rev-parse", LEDGER_REF],
    )
}

// REQ-LINEAGE-001, REQ-CAPTURE-009: in both object formats, also when a second amend comes right after the first.
#[test]
fn an_amended_commit_has_the_session_of_the_old_one() {
    for format in ["sha1", "sha256"] {
        let (world, made) = with_commits(format, 1);
        world.git(&["commit", "-q", "--amend", "-m", "again"]);
        let first = world.id("HEAD");
        assert_eq!(shown(&world, "HEAD"), [amended(&made[0])], "{format}");
        world.git(&["commit", "-q", "--amend", "-m", "and again"]);
        let second = world.id("HEAD");
        world.git(&["commit", "-q", "--amend", "-m", "and once more"]);
        assert_ne!(first, second);
        assert_eq!(shown(&world, "HEAD"), [amended(&second)], "{format}");
        assert_eq!(world.waiting(), 0);
    }
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.1, DECISIONS D56): the commits of an agent still wait for its
// transcript when a person amends or rebases them. When the transcript says which files the agent edited, the new commits have
// the session.
#[test]
fn commits_that_wait_for_a_transcript_pass_the_session_on() {
    for (count, command) in [
        (1, &["commit", "-q", "--amend", "-m", "again"][..]),
        (2, &["rebase", "-q", "--force-rebase", "HEAD~2"]),
    ] {
        let mut world = World::new();
        world.ok(&["init"]);
        world.write_transcript_without_calls();
        world.tells("SessionStart");
        let made: Vec<String> = (0..count)
            .map(|n| commit(&world, EDITED[n], "text"))
            .collect();
        world.is_taken_over();
        // Whoever is at work on the queue has ended when this returns, and those who come later find nothing to do.
        world.ok(&["drain"]);
        assert_eq!(world.waiting(), count);
        world.git(command);
        world.ok(&["drain"]);
        let out = world.ok(&["show", "HEAD"]);
        assert!(!out.contains(CLAUDE_ID), "{out}");

        world.says("Stop");
        world.ok(&["drain"]);
        assert_eq!(world.waiting(), 0, "{command:?}");
        for (n, old) in made.iter().enumerate() {
            let new = format!("HEAD~{}", count - 1 - n);
            let expected = match count {
                1 => amended(old),
                _ => rebased(old),
            };
            assert_ne!(&world.id(&new), old);
            // The session edited the files that are in the new commit as well, so that one can have a link of its own.
            let links = shown(&world, &new);
            assert!(links.contains(&expected), "{command:?}: {links:?}");
            let own = shown(&world, old);
            assert!(own[0].contains("(files:1)"), "{own:?}");
        }
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-009: the drain that the hook of the rebase started does all of it, with both of the ways in
// which Git rebases.
#[test]
fn rebased_commits_have_the_sessions_of_the_old_ones() {
    for way in ["--merge", "--apply"] {
        let (world, made) = with_commits("sha1", 3);
        world.git(&["rebase", "-q", way, "--force-rebase", "HEAD~3"]);
        assert_ne!(world.id("HEAD"), made[2]);
        wait_until("the end of the queue", || world.waiting() == 0);
        let status = world.ok(&["status"]);
        assert!(status.contains("0 events, 0 failed"), "{way}: {status}");
        for (name, old) in ["HEAD~2", "HEAD~1", "HEAD"].iter().zip(&made) {
            assert_eq!(shown(&world, name), [rebased(old)], "{way} {name}");
        }
    }
}

// REQ-LINEAGE-001: a squash gives the new commit the links of all three, each with its own origin.
#[test]
fn a_squash_has_the_links_of_all() {
    let (mut world, made) = with_commits("sha1", 3);
    let editor = "sed -i.old -e '2,$s/^pick/fixup/'";
    world
        .env
        .push(("GIT_SEQUENCE_EDITOR".to_string(), editor.to_string()));
    world.git(&["rebase", "-q", "-i", "HEAD~3"]);
    assert_eq!(world.id("HEAD~1"), world.id("main~1"));
    wait_until("the end of the queue", || world.waiting() == 0);
    let mut found = shown(&world, "HEAD");
    found.sort();
    let mut expected: Vec<String> = made.iter().map(|old| rebased(old)).collect();
    expected.sort();
    assert_eq!(found, expected);
}

// REQ-LINEAGE-001, REQ-CAPTURE-009 (ARCHITECTURE section 5.4): Git calls no hook when a rebase is given up, so what its
// commits left goes with the next command, and nothing is recorded of it. The agent whose session is known runs the rebase, so
// that its commit would have a link.
#[test]
fn an_aborted_rebase_leaves_nothing() {
    let (mut world, made) = with_commits("sha1", 2);
    world.git(&["checkout", "-q", "-b", "other", "HEAD~2"]);
    commit(&world, "f1", "another text");
    wait_until("the other commit", || world.waiting() == 0);
    world.git(&["checkout", "-q", "main"]);
    let before = ledger(&world);
    world.begins_to_work();
    let mut rebase: Command = world.command("git", &["rebase", "-q", "other"]);
    let output = rebase.output().unwrap();
    assert!(!output.status.success(), "{output:?}");
    // The first commit was made again, and the second is in conflict.
    assert_eq!(git(world.code(), &["log", "-1", "--format=%s"]), "f0\n");
    assert_eq!(world.waiting(), 1);
    world.git(&["rebase", "--abort"]);
    world.is_taken_over();
    assert_eq!(world.id("HEAD"), made[1]);
    let status = world.ok(&["show", "HEAD"]);
    assert!(!status.contains("rewritten"), "{status}");
    assert_eq!((world.waiting(), ledger(&world)), (0, before));
}
