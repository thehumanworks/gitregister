//! Squashes of commits that still wait for the transcript of their session (ARCHITECTURE section 5.4). Git makes the new commit
//! by way of temporary ones, which nobody ever sees and which are no origin of it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use super::World;
use super::drained::wait_until;
use super::rewritten::{EDITED, commit, shown};
use crate::support::put_program;
use crate::{TempDir, git};

/// What Git runs on the list of a rebase, so that all commits go into the first one.
const SQUASH: (&str, &str) = ("GIT_SEQUENCE_EDITOR", "sed -i.old -e '2,$s/^pick/fixup/'");

/// How long a drain waits for the lock before it leaves the queue to whoever has it (ARCHITECTURE section 5.1).
const LOCK_WAIT: Duration = Duration::from_secs(10);

impl World {
    /// When the session has ended, wait for the work itself. A fast return can
    /// also mean that another drain still has the queue (ARCHITECTURE §5.1).
    pub fn drains_until_empty(&self) {
        wait_until("the last events were never processed", || {
            self.ok(&["drain"]);
            self.waiting() == 0
        });
    }

    /// Runs a drain that gets the lock. On a busy machine the drain of a hook can have it for so long that another one gives up and
    /// says nothing. One that took less time than that did not give up.
    pub fn drains(&self) {
        wait_until("no drain got the lock", || {
            let start = Instant::now();
            self.ok(&["drain"]);
            start.elapsed() < LOCK_WAIT
        });
    }

    /// Makes one commit of the last ones, where they are or on another base.
    pub fn squashes(&mut self, count: usize, base: Option<&str>) {
        self.env.push((SQUASH.0.to_string(), SQUASH.1.to_string()));
        let last = format!("HEAD~{count}");
        let base = base.unwrap_or(&last);
        self.git(&["rebase", "-q", "-i", "--onto", base, &last]);
        self.env.pop();
    }

    /// A commit beside the last ones, with the files that were there before them. No hook knows of it.
    pub fn another_base(&self, count: usize) -> String {
        let before = format!("HEAD~{count}");
        let tree = format!("{before}^{{tree}}");
        let args = ["commit-tree", &tree, "-p", &before, "-m", "another base"];
        git(self.code(), &args).trim_end().to_string()
    }

    /// Opens a session that makes `count` commits, which wait for its transcript. The first two are of files that it edited, and
    /// only the transcript will say so. Each other one has the marker of the session, and so a link.
    pub fn waits_with(&mut self, count: usize) -> Vec<String> {
        self.ok(&["init"]);
        self.write_transcript_without_calls();
        self.tells("SessionStart");
        let mut made = Vec::new();
        for n in 0..count {
            if n == EDITED.len() {
                self.begins_to_work();
            }
            let other = format!("f{n}");
            made.push(commit(self, EDITED.get(n).unwrap_or(&&*other), "text"));
        }
        self.env.clear();
        self.drains();
        assert_eq!(self.waiting(), count);
        made
    }

    /// The beginnings of the IDs of the commits from which the links of a commit were copied, sorted.
    pub fn origins(&self, commit: &str) -> Vec<String> {
        let links = shown(self, commit);
        let copied = links
            .iter()
            .filter_map(|link| link.strip_prefix("rewritten copied from "));
        let mut origins: Vec<String> = copied.map(|rest| rest[..12].to_string()).collect();
        origins.sort();
        origins
    }
}

/// A world with this Git in which a session is open and made `count` commits that wait for its transcript.
pub fn with_waiting(git: &Path, count: usize) -> (World, Vec<String>) {
    let mut world = World::with_git(git);
    let made = world.waits_with(count);
    (world, made)
}

/// Whoever is at work now: the agent, or a person.
pub fn goes_on(world: &mut World, is_agent: bool) {
    world.is_taken_over();
    if is_agent {
        world.begins_to_work();
    }
}

/// The transcript has the rest, and all is recorded.
pub fn tells_the_rest(world: &World) {
    tells_all_but(world, 0);
}

/// The same when nothing reaches so many commits and Git named none in their place. They stay for a minute.
pub fn tells_all_but(world: &World, lost: usize) {
    world.says("Stop");
    world.drains();
    assert_eq!(world.waiting(), lost);
    if lost > 0 {
        world.drains_later(60);
        assert_eq!(world.waiting(), 0);
    }
    let status = world.ok(&["status"]);
    assert!(status.contains("0 events, 0 failed"), "{status}");
}

/// The beginnings of these IDs, sorted.
pub fn short(ids: &[String]) -> Vec<String> {
    let mut short: Vec<String> = ids.iter().map(|id| id[..12].to_string()).collect();
    short.sort();
    short
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): the new commit has each of the old ones as an origin, and no other
// one, whoever ran the rebase. An agent leaves its marker at the temporary commits as well.
#[test]
fn a_squash_of_waiting_commits_has_their_links_and_no_others() {
    let cases = (2..=5).map(|count| (count, false));
    let cases = cases.chain([(2, true), (3, true), (5, true)]);
    let gits = gits();
    for (count, is_elsewhere) in cases {
        for (git, is_agent) in gits.iter().flat_map(|git| [(git, true), (git, false)]) {
            let what = format!(
                "{}: {count}, by an agent: {is_agent}, elsewhere: {is_elsewhere}",
                git.display()
            );
            let (mut world, made) = with_waiting(git, count);
            let base = is_elsewhere.then(|| world.another_base(count));
            goes_on(&mut world, is_agent);
            world.squashes(count, base.as_deref());
            world.env.clear();
            world.drains();
            assert!(world.waiting() > 0, "{what}");
            tells_the_rest(&world);
            assert_eq!(world.origins("HEAD"), short(&made), "{what}");
            // Its marker, or the files that the session edited.
            let own = shown(&world, "HEAD").len() - made.len();
            assert_eq!(own, 1, "{what}");
        }
    }
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): a person amends the commit, and what comes of it is the first one of
// a squash by the agent. The commit is none that Git made on the way.
#[test]
fn a_commit_that_was_amended_before_a_squash_is_decided() {
    for git in gits() {
        let (mut world, mut made) = with_waiting(&git, 2);
        goes_on(&mut world, false);
        world.git(&["checkout", "-q", "--detach", &made[0]]);
        world.git(&["commit", "-q", "--amend", "-m", "again"]);
        let first = world.id("HEAD");
        world.git(&["cherry-pick", &made[1], "--no-commit"]);
        world.git(&["commit", "-q", "-m", "the second one"]);
        let before = std::mem::replace(&mut made, vec![first, world.id("HEAD")]);
        goes_on(&mut world, true);
        world.squashes(2, None);
        world.env.clear();
        // Nothing reaches the commits of before any more.
        world.git(&["branch", "-q", "-f", "main", "HEAD"]);
        // Of the second one of these no rewrite says what became of it.
        tells_all_but(&world, 1);
        assert_eq!(world.origins("HEAD"), short(&made));
        let links = shown(&world, &before[0]);
        assert!(links[0].contains("(files:1)"), "{links:?}");
    }
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.1): the drain of the hooks comes when the transcript of the open session is
// empty for a moment, because it is being written anew. It stops before the commits, so the new ones wait like the old ones.
#[test]
fn a_squash_keeps_its_origins_when_the_transcript_is_empty_for_a_moment() {
    for git in gits() {
        let (mut world, mut made) = with_waiting(&git, 2);
        let queue = world.hold_queue();
        goes_on(&mut world, false);
        world.git(&["checkout", "-q", "--detach", &made[0]]);
        world.git(&["commit", "-q", "--amend", "-m", "again"]);
        let first = world.id("HEAD");
        world.git(&["cherry-pick", &made[1], "--no-commit"]);
        world.git(&["commit", "-q", "-m", "the second one"]);
        made = vec![first, world.id("HEAD")];
        goes_on(&mut world, true);
        world.squashes(2, None);
        world.env.clear();
        world.git(&["branch", "-q", "-f", "main", "HEAD"]);
        fs::write(world.transcript(), "").unwrap();
        drop(queue);
        world.drains();
        tells_all_but(&world, 1);
        assert_eq!(world.origins("HEAD"), short(&made), "{}", git.display());
    }
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): an agent amends a commit that waits, and no rebase has to do with it.
#[test]
fn a_waiting_commit_that_an_agent_amends_is_decided() {
    let (mut world, made) = with_waiting(&gits()[0], 1);
    goes_on(&mut world, true);
    world.git(&["commit", "-q", "--amend", "-m", "again"]);
    world.env.clear();
    tells_the_rest(&world);
    let links = shown(&world, &made[0]);
    assert!(links[0].contains("(files:1)"), "{links:?}");
    assert_eq!(world.origins("HEAD"), short(&made));
}

/// Runs a Git in a repository.
fn run(git: &Path, code: &str, args: &[&str]) -> String {
    let output = Command::new(git)
        .args(args)
        .current_dir(code)
        .env_clear()
        .envs([crate::support::ceiling()])
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "A U Thor")
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_COMMITTER_NAME", "C O Mitter")
        .env("GIT_COMMITTER_EMAIL", "committer@example.com")
        .env(SQUASH.0, SQUASH.1)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim_end().into()
}

/// What the hooks of Git say of a squash of so many commits, with `f1` and so on for these, `N` for the new commit, and `T1` and
/// so on for all others in the order in which Git made them.
fn reported(git: &Path, count: usize, is_elsewhere: bool) -> Vec<String> {
    let dir = TempDir::new();
    let (code, log) = (dir.at("code"), dir.at("log"));
    run(git, "/", &["init", "-q", "--initial-branch=main", &code]);
    for (hook, script) in [
        ("post-commit", "echo commit $(git rev-parse HEAD)"),
        ("post-rewrite", "sed \"s/^/$1 /\""),
    ] {
        let path = format!("{code}/.git/hooks/{hook}");
        put_program(&path, format!("#!/bin/sh\n{script} >>'{log}'\n"), 0o755);
    }
    run(
        git,
        &code,
        &["commit", "-q", "--allow-empty", "-m", "first"],
    );
    let mut names = Vec::new();
    for n in 1..=count {
        fs::write(format!("{code}/{n}"), "text").unwrap();
        run(git, &code, &["add", "."]);
        run(git, &code, &["commit", "-q", "-m", "one"]);
        names.push((run(git, &code, &["rev-parse", "HEAD"]), format!("f{n}")));
    }
    fs::remove_file(&log).unwrap();
    let last = format!("HEAD~{count}");
    let tree = format!("{last}^{{tree}}");
    let base = match is_elsewhere {
        true => run(
            git,
            &code,
            &["commit-tree", &tree, "-p", &last, "-m", "base"],
        ),
        false => last.clone(),
    };
    run(git, &code, &["rebase", "-q", "-i", "--onto", &base, &last]);
    names.push((run(git, &code, &["rev-parse", "HEAD"]), "N".to_string()));
    let said = fs::read_to_string(&log).unwrap();
    let commits = said.lines().filter_map(|line| line.strip_prefix("commit "));
    let new = names[count].0.clone();
    for (n, id) in (1..).zip(commits.filter(|id| *id != new)) {
        names.push((id.to_string(), format!("T{n}")));
    }
    let named = |line: &str| {
        let words = line.split(' ').map(|word| {
            let name = names.iter().find(|(id, _)| id == word);
            name.map_or(word, |(_, name)| name)
        });
        words.collect::<Vec<_>>().join(" ")
    };
    said.lines().map(named).collect()
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4): what the rule for temporary commits rests on. An amend leads from the first commit
// over each temporary one to the new commit, and the rebase names every commit that it was given and none that it made on the
// way. On another base the first commit is made again before that, and no pair says so.
#[test]
fn git_reports_a_squash_as_the_rule_expects() {
    for git in gits() {
        for (count, is_elsewhere) in (2..=5).flat_map(|count| [(count, false), (count, true)]) {
            let temporary = if is_elsewhere { count - 1 } else { count - 2 };
            let mut made: Vec<String> = (1..=temporary).map(|n| format!("T{n}")).collect();
            made.push("N".to_string());
            let mut expected = Vec::new();
            let mut last = (!is_elsewhere).then(|| "f1".to_string());
            for new in made {
                expected.push(format!("commit {new}"));
                expected.extend(last.map(|last| format!("amend {last} {new}")));
                last = Some(new);
            }
            expected.extend((1..=count).map(|n| format!("rebase f{n} N")));
            let said = reported(&git, count, is_elsewhere);
            assert_eq!(said, expected, "{} {is_elsewhere}", git.display());
        }
    }
}

/// The Git of the path, and the old one. Only what is built without the dev shell, as the package is, has no old one: there a test
/// that ran with one Git would look as if it had run with both.
pub fn gits() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap();
    let mut gits = std::env::split_paths(&path).map(|dir| dir.join("git"));
    let mut gits = vec![gits.find(|git| git.is_file()).unwrap()];
    let old = std::env::var_os("GITREGISTER_OLD_GIT").map(PathBuf::from);
    let is_in_shell = std::env::var_os("IN_NIX_SHELL").is_some();
    assert!(
        old.is_some() || !is_in_shell,
        "GITREGISTER_OLD_GIT is not set"
    );
    assert!(old.iter().all(|old| old.is_absolute() && old.is_file()));
    gits.extend(old);
    gits
}
