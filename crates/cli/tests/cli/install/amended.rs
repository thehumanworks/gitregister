//! Commits that somebody replaces before a drain has decided them (ARCHITECTURE section 5.1, "One more commit is kept"): with the
//! hooks that `init` put in place, both Gits, and no other drain than those that the hooks start.

use std::fs::File;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use register_core::drain::{Parsed, Tried};
use register_core::event::{self, Body, Event, EventName};
use register_core::ids::Time;
use register_kernel::names::LEDGER_REF;

use super::World;
use super::drained::wait_until;
use super::rewritten::{commit, shown};
use super::squashed::{gits, goes_on, short};
use crate::disturbed::Disturbed;
use crate::drain::CLAUDE_ID;
use crate::{git, run_on};

/// How the agent makes the commit that a person amends then. In the last one the person had amended it more than a minute before
/// as well, when the rebase had stopped.
const WAYS: [&str; 6] = [
    "commit",
    "commit, amended twice",
    "pick",
    "rebase",
    "quit",
    "quit, amended before",
];

impl World {
    /// What the drains remember of the events that they left.
    fn remembered(&self) -> Tried {
        let tried = std::fs::read(format!("{}/state/tried", self.register()));
        match tried.map(|bytes| Tried::parse(&bytes)) {
            Ok(Ok(Parsed::Known(tried))) => tried,
            Ok(other) => panic!("{other:?}"),
            Err(_) => Tried::new(),
        }
    }

    /// How many commits of the queue have a note that nothing reaches them.
    fn noted(&self) -> usize {
        self.remembered().unreached().len()
    }

    /// Whether a drain has looked at every event that is there.
    fn is_looked_at(&self) -> bool {
        let events = std::fs::read_dir(format!("{}/events", self.register())).unwrap();
        let names = events.map(|entry| entry.unwrap().file_name());
        // First the events, and then what is remembered of them.
        let names = names.filter_map(|name| EventName::parse(name.to_str()?));
        let names: Vec<EventName> = names.collect();
        let tried = self.remembered();
        names.iter().all(|name| tried.names(name))
    }

    /// Amends the last commit. When the queue is held, no drain gets to work before Git has made the new commit. Then another hook
    /// of the user, after that of the register, takes its time, and ends when the drains have looked at all there is so far: they
    /// know of the new commit, and not of the pair.
    fn amends(&self, message: &str, queue: Option<File>) {
        let mut amend = self.command("git", &["commit", "-q", "--amend", "-m", message]);
        let mut amend = amend.spawn().unwrap();
        if queue.is_some() {
            let reached = self.dir.at("reached");
            wait_until("the hook", || std::fs::exists(&reached).unwrap());
            drop(queue);
            wait_until("the drains", || self.is_looked_at());
            // The one that looked at them last has ended when its lock is free.
            drop(self.hold_queue());
            std::fs::remove_file(&reached).unwrap();
        }
        assert!(amend.wait().unwrap().success());
    }

    /// Makes the rewrites of the queue so many seconds older than they are, and says how many there are. A drain sees each file
    /// as it was or as it is then.
    fn made_rewrites_older(&self, seconds: u64) -> usize {
        let older = self.dir.at("older");
        let mut count = 0;
        for entry in std::fs::read_dir(format!("{}/events", self.register())).unwrap() {
            let path = entry.unwrap().path();
            let bytes = std::fs::read(&path).unwrap_or_default();
            let Ok(event::Parsed::Known(event)) = event::parse(&bytes) else {
                continue;
            };
            let Body::Rewrite(mut rewrite) = event.body().clone() else {
                continue;
            };
            rewrite.at = Time::new(rewrite.at.seconds() - seconds).unwrap();
            let event = Event::new(Body::Rewrite(rewrite)).unwrap();
            std::fs::write(&older, event.encode()).unwrap();
            std::fs::rename(&older, &path).unwrap();
            count += 1;
        }
        count
    }

    /// Runs a drain of a machine whose clock is so many seconds ahead.
    pub fn drains_later(&self, seconds: u64) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let mut machine = Disturbed::new(self.code());
        machine.now = (now.as_secs() + seconds) * 1_000_000_000;
        machine.drains = true;
        let ran = run_on(&["drain"], &mut machine);
        assert_eq!((ran.status, ran.out, ran.err), Default::default());
    }
}

/// The commit of the ledger.
fn ledger(world: &World) -> String {
    git(
        format!("{}/store.git", world.register()),
        &["rev-parse", LEDGER_REF],
    )
}

/// The agent makes a commit, and a person amends it at once.
fn is_kept(git_path: &Path, way: &str, is_slow: bool) {
    let what = format!("{}: {way}, slow: {is_slow}", git_path.display());
    let mut world = World::with_git(git_path);
    world.ok(&["init"]);
    // What the session says comes after all commits of this test, so no commit waits for its transcript.
    world.write_transcript(3600);
    world.tells("Stop");
    goes_on(&mut world, false);
    let made = ["f1", "f2"].map(|file| commit(&world, file, "text"));
    let base = world.another_base(2);
    wait_until("the first commits", || world.waiting() == 0);
    if is_slow {
        let (hook, reached) = (world.hook("post-commit"), world.dir.at("reached"));
        let own = std::fs::read_to_string(&hook).unwrap();
        // It ends when the directory of the test is gone, and at the latest after five minutes.
        let waits = format!(
            "[ \"$GIT_COMMITTER_NAME\" = Another ] || exit 0\ntouch '{reached}'\nn=0; while [ -e '{reached}' ]; do n=$((n + 1)); [ $n -gt 6000 ] && exit 1; sleep 0.05; done\n"
        );
        world.put(&hook, format!("{own}\n{waits}").as_bytes(), 0o755);
    }
    // Until the amend no drain gets to work.
    let queue = is_slow.then(|| world.hold_queue());
    goes_on(&mut world, true);
    world.env.retain(|(name, _)| name != "GIT_COMMITTER_NAME");
    match way {
        "pick" => {
            world.git(&["checkout", "-q", "--detach", &base]);
            let output = world.try_git(&["cherry-pick", &made[0], &made[1]]);
            assert!(output.status.success(), "{what}: {output:?}");
        }
        "rebase" => world.git(&["rebase", "-q", "--onto", &base, "HEAD~2"]),
        "quit" | "quit, amended before" => {
            world.rebases("1s/^pick/edit/", &["--onto", &base, "HEAD~2"]);
            assert!(world.is_rebasing(), "{what}");
            if way == "quit, amended before" {
                goes_on(&mut world, false);
                // The hook that waits is for the amend after the rebase.
                world
                    .env
                    .push(("GIT_COMMITTER_NAME".to_string(), "Third".to_string()));
                world.git(&["commit", "-q", "--amend", "-m", "in the first words"]);
                assert_eq!(world.made_rewrites_older(3600), 1, "{what}");
            }
            world.git(&["rebase", "--quit"]);
        }
        _ => {
            commit(&world, "f3", "text");
        }
    }
    let mut old = world.id("HEAD");
    goes_on(&mut world, false);
    world.amends("in other words", queue);
    if way == "commit, amended twice" {
        old = world.id("HEAD");
        let queue = is_slow.then(|| world.hold_queue());
        world.amends("and in others", queue);
    }
    wait_until(&what, || world.waiting() == 0);
    let links = shown(&world, "HEAD");
    assert_eq!(links.len(), 1, "{what}: {links:?}");
    assert_eq!(world.origins("HEAD"), short(&[old]), "{what}");
    let status = world.ok(&["status"]);
    assert!(status.contains("0 events, 0 failed"), "{what}: {status}");
}

// REQ-LINEAGE-001, REQ-CAPTURE-008: whatever the drains of the hooks see first, the new commit has the session of the agent, and
// the commit that it replaced as the origin.
#[test]
fn a_commit_that_is_amended_at_once_keeps_its_session() {
    for git in gits() {
        for way in WAYS {
            is_kept(&git, way, false);
        }
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-008: the same when a drain has certainly seen the commit gone before Git names the pair.
#[test]
fn a_commit_that_a_drain_found_gone_keeps_its_session() {
    for git in gits() {
        for way in WAYS {
            is_kept(&git, way, true);
        }
    }
}

// REQ-LINEAGE-001, REQ-QUERY-009 (ARCHITECTURE section 5.1): Git calls no hook when a rebase is given up. The next drain notes what
// its commits left, which `status` counts, and a drain a minute later drops it. The agent whose session is known runs the rebase,
// so that its commit would have a link.
#[test]
fn an_aborted_rebase_leaves_nothing_after_a_minute() {
    for git_path in gits() {
        let mut world = World::with_git(&git_path);
        world.ok(&["init"]);
        world.begins_to_work();
        let made = ["f0", "f1"].map(|file| commit(&world, file, "text"));
        world.env.clear();
        world.says("SessionEnd");
        world.git(&["checkout", "-q", "-b", "other", "HEAD~2"]);
        commit(&world, "f1", "another text");
        wait_until("the other commit", || world.waiting() == 0);
        world.git(&["checkout", "-q", "main"]);
        let before = ledger(&world);
        world.begins_to_work();
        let output = world.try_git(&["rebase", "-q", "other"]);
        assert!(!output.status.success(), "{output:?}");
        // The first commit was made again, and the second is in conflict.
        assert_eq!(git(world.code(), &["log", "-1", "--format=%s"]), "f0\n");
        world.git(&["rebase", "--abort"]);
        world.is_taken_over();
        assert_eq!(world.id("HEAD"), made[1]);
        for _ in 0..2 {
            let out = world.ok(&["show", "HEAD"]);
            assert!(
                out.contains(CLAUDE_ID) && !out.contains("rewritten"),
                "{out}"
            );
            assert_eq!((world.waiting(), world.noted()), (1, 1));
            let status = world.ok(&["status"]);
            for row in [
                "1 event, 0 failed",
                "0 of sessions, 1 of commits, 0 of rewrites",
            ] {
                assert!(status.contains(row), "{status}");
            }
            assert!(!status.contains("waiting for a transcript"), "{status}");
        }
        world.drains_later(60);
        assert_eq!((world.waiting(), world.noted()), (0, 0));
        assert_eq!(ledger(&world), before);
        let status = world.ok(&["status"]);
        assert!(status.contains("0 events, 0 failed"), "{status}");
    }
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.1): the same when a person amended a commit of that rebase more than a minute before it was
// given up. The pair stays as long as the note of its new commit, and goes with it.
#[test]
fn an_old_pair_of_an_aborted_rebase_is_gone_after_a_minute() {
    for git_path in gits() {
        let mut world = World::with_git(&git_path);
        world.ok(&["init"]);
        world.write_transcript(3600);
        world.tells("Stop");
        goes_on(&mut world, true);
        let made = ["f0", "f1"].map(|file| commit(&world, file, "text"));
        let base = world.another_base(2);
        wait_until("the first commits", || world.waiting() == 0);
        world.rebases("1s/^pick/edit/", &["--onto", &base, "HEAD~2"]);
        assert!(world.is_rebasing());
        goes_on(&mut world, false);
        world.git(&["commit", "-q", "--amend", "-m", "in other words"]);
        assert_eq!(world.made_rewrites_older(3600), 1);
        world.git(&["rebase", "--abort"]);
        assert_eq!(world.id("HEAD"), made[1]);
        for _ in 0..2 {
            world.ok(&["show", "HEAD"]);
            assert_eq!((world.waiting(), world.noted()), (2, 1));
        }
        let status = world.ok(&["status"]);
        let row = "0 of sessions, 1 of commits, 1 of rewrites";
        assert!(status.contains(row), "{status}");
        world.drains_later(60);
        assert_eq!((world.waiting(), world.noted()), (0, 0));
        let status = world.ok(&["status"]);
        assert!(status.contains("0 events, 0 failed"), "{status}");
    }
}
