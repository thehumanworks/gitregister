//! The commits that the reflogs of the worktrees name, with both versions of Git.

use std::fs;
use std::path::Path;
use std::process::Command;

use register_cli::scan::reflog::{InWorktree, made};
use register_core::ids::{CommitId, Time};
use register_core::scan::{Bound, Made, Origin, Reflog};
use register_host::{Mode, RealHost};

use crate::Fixture;
use crate::install::squashed::gits;
use crate::support::{TempDir, ceiling, plain_env};

/// A repository in which one version of Git is used. Its clock goes on by ten seconds with each command.
struct World<'a> {
    git: &'a Path,
    code: String,
    clock: u64,
    /// What the clock said first.
    start: u64,
}

impl World<'_> {
    fn on<'a>(git: &'a Path, dir: &TempDir, format: &str) -> World<'a> {
        let code = dir.at("code");
        let mut world = World {
            git,
            code: "/".to_string(),
            clock: 1_700_000_000,
            start: 1_700_000_000,
        };
        let format = format!("--object-format={format}");
        world.run(&["init", "-q", "-b", "main", &format, &code]);
        world.code = code;
        world
    }

    fn command(&mut self, at: &str, args: &[&str]) -> Command {
        self.clock += 10;
        let mut command = Command::new(self.git);
        let time = format!("{} +0130", self.clock);
        command
            .current_dir(at)
            .args(args)
            .env_clear()
            .envs([ceiling()]);
        for (name, value) in [
            ("PATH", std::env::var("PATH").unwrap().as_str()),
            ("HOME", "/dev/null"),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_AUTHOR_NAME", "a"),
            ("GIT_AUTHOR_EMAIL", "a@x"),
            // It is another one, so that a mistake is seen.
            ("GIT_AUTHOR_DATE", "1500000000 +0000"),
            ("GIT_COMMITTER_NAME", "c"),
            ("GIT_COMMITTER_EMAIL", "c@x"),
            ("GIT_COMMITTER_DATE", &time),
            ("GIT_EDITOR", "true"),
            // The first commit of a rebase is stopped at.
            ("GIT_SEQUENCE_EDITOR", "sed -i.old -e 1s/pick/edit/"),
        ] {
            command.env(name, value);
        }
        command
    }

    fn run(&mut self, args: &[&str]) {
        let at = self.code.clone();
        assert!(self.tries(&at, args), "{args:?}");
    }

    /// Whether the command ended well.
    fn tries(&mut self, at: &str, args: &[&str]) -> bool {
        self.command(at, args).output().unwrap().status.success()
    }

    /// Writes a file and adds it.
    fn put(&mut self, name: &str, content: &str) {
        fs::write(format!("{}/{name}", self.code), content).unwrap();
        self.run(&["add", name]);
    }

    /// The machine on which this Git is the one of the path.
    fn host(&self) -> RealHost {
        let mut env = plain_env(Path::new("/dev/null"));
        let path = std::env::var("PATH").unwrap();
        let first = self.git.parent().unwrap().display();
        env.push(("PATH".into(), format!("{first}:{path}").into()));
        RealHost::new((&self.code).into(), env, "/bin/sh".into(), Mode::Foreground)
    }

    fn made(&self, worktrees: &[&str], bound: Bound) -> Vec<InWorktree> {
        let mut host = self.host();
        let layout = host.discover().unwrap();
        let worktrees: Vec<String> = worktrees.iter().map(|path| path.to_string()).collect();
        made(&mut host, &layout, &worktrees, bound)
    }
}

/// What the file of a reflog says, which has the old commit and the time of the entry itself: the entries of commits that were made,
/// the newest first, and how many entries there are.
fn written(file: &str) -> (Vec<Made>, Vec<String>) {
    let text = fs::read_to_string(file).unwrap();
    let mut messages = Vec::new();
    let mut found = Vec::new();
    for line in text.lines().rev() {
        let (who, message) = line.split_once('\t').unwrap_or((line, ""));
        messages.push(message.to_string());
        let ids: Vec<&str> = who.split(' ').take(2).collect();
        let time = who.rsplit(' ').nth(1).unwrap();
        let action = message.split(':').next().unwrap();
        let origin = match action {
            "commit (amend)" => Origin::Amend(CommitId::new(ids[0])),
            "commit" | "commit (initial)" | "commit (merge)" | "commit (cherry-pick)" => {
                Origin::New
            }
            "cherry-pick" if message != "cherry-pick: fast-forward" => Origin::New,
            "revert" => Origin::New,
            _ => continue,
        };
        found.push(Made {
            commit: CommitId::new(ids[1]).unwrap(),
            at: Time::new(time.parse().unwrap()).unwrap(),
            origin,
        });
    }
    (found, messages)
}

/// Every way to make a commit, and ways to come to one.
fn work(world: &mut World<'_>) {
    world.put("a", "1");
    world.run(&["commit", "-qm", "one"]);
    world.put("a", "2");
    world.run(&["commit", "-qm", "two: with a colon"]);
    world.run(&["commit", "-q", "--amend", "-m", "two again"]);
    world.put("a", "2b");
    world.run(&["commit", "-q", "--amend", "--no-edit"]);
    world.run(&[
        "commit",
        "-q",
        "--allow-empty",
        "--allow-empty-message",
        "-m",
        "",
    ]);
    world.run(&["checkout", "-q", "-b", "side", "HEAD~1"]);
    for name in ["b", "c"] {
        world.put(name, name);
        world.run(&["commit", "-qm", name]);
    }
    world.put("a", "side");
    world.run(&["commit", "-qm", "conflict"]);
    world.run(&["checkout", "-q", "main"]);
    world.put("a", "3");
    world.run(&["commit", "-qm", "three"]);
    world.run(&["cherry-pick", "side~2", "side~1"]);
    let code = world.code.clone();
    assert!(!world.tries(&code, &["cherry-pick", "side"]));
    world.put("a", "4");
    world.run(&["commit", "-q", "--no-edit"]);
    world.run(&["revert", "--no-edit", "HEAD"]);
    world.run(&["checkout", "-q", "-b", "behind", "main~1"]);
    world.run(&["cherry-pick", "--ff", "main"]);
    world.run(&["checkout", "-q", "main"]);
    assert!(!world.tries(&code, &["merge", "--no-ff", "-m", "m", "side"]));
    world.put("a", "5");
    world.run(&["commit", "-qm", "merged"]);
    // A fetched commit that a person comes to.
    world.run(&["checkout", "-q", "behind"]);
    world.run(&["merge", "-q", "--ff-only", "main"]);
    world.run(&["checkout", "-q", "main"]);
    for name in ["d", "e", "f"] {
        world.put(name, name);
        world.run(&["commit", "-qm", name]);
    }
    // It stops at the first, which is amended there, and another one is made.
    world.run(&["rebase", "-i", "HEAD~3"]);
    world.put("d", "other");
    world.run(&["commit", "-q", "--amend", "--no-edit"]);
    world.run(&["commit", "-q", "--allow-empty", "-m", "within"]);
    world.run(&["rebase", "--continue"]);
    world.run(&["reset", "-q", "--hard", "HEAD~1"]);
    world.run(&["commit", "-q", "--amend", "-m", "after a reset"]);
}

// REQ-CAPTURE-007, REQ-LINEAGE-001 (ARCHITECTURE section 5.10): the times and the pairs are those that the file of the reflog has, with
// both versions of Git and in both object formats.
#[test]
fn the_times_and_the_pairs_are_those_of_the_entries() {
    for git in gits() {
        for format in ["sha1", "sha256"] {
            let dir = TempDir::new();
            let mut world = World::on(&git, &dir, format);
            work(&mut world);
            let (expected, messages) = written(&format!("{}/.git/logs/HEAD", world.code));
            for start in [
                "commit (initial): ",
                "commit (merge): ",
                "commit (amend): ",
                "commit (cherry-pick): ",
                "commit: ",
                "cherry-pick: ",
                "cherry-pick: fast-forward",
                "revert: ",
                "rebase ",
                "merge main: Fast-forward",
                "reset: ",
                "checkout: ",
            ] {
                let has = messages.iter().any(|message| message.starts_with(start));
                assert!(has, "{start}: {messages:?}");
            }
            assert!(messages.iter().any(|message| message == "commit:"));
            let amends = expected.iter().filter(|one| one.origin != Origin::New);
            assert_eq!(amends.count(), 4);

            let of = |bound| {
                let mut found = world.made(&[&world.code], bound);
                assert_eq!(found.len(), 1);
                let found = found.remove(0);
                assert_eq!(found.worktree, world.code);
                found.reflog.unwrap()
            };
            let (made, is_cut) = (expected.clone(), false);
            assert_eq!(of(Bound::All), Reflog { made, is_cut }, "{git:?}");
            // From the second of one of them on.
            let middle = &expected[expected.len() / 2];
            let from = of(Bound::From(middle.at));
            assert_eq!(from.made, expected[..=expected.len() / 2]);
            assert!(middle.at.seconds() > world.start);
        }
    }
}

// REQ-CAPTURE-007: each worktree has its own, whichever of them the command runs in, and each is read once.
#[test]
fn each_worktree_is_read_once() {
    for git in gits() {
        let dir = TempDir::new();
        let mut world = World::on(&git, &dir, "sha1");
        let [linked, gone, empty] = ["linked", "gone", "empty"].map(|name| dir.at(name));
        // Before the first commit there is nothing to read.
        let code = world.code.clone();
        let found = world.made(&[&code], Bound::All);
        let nothing = InWorktree {
            worktree: code.clone(),
            reflog: Some(Reflog::default()),
        };
        assert_eq!(found, [nothing]);

        world.put("a", "1");
        world.run(&["commit", "-qm", "one"]);
        for tree in [&linked, &gone] {
            world.run(&["worktree", "add", "-q", "--detach", tree]);
        }
        let made_there = ["commit", "-q", "--allow-empty", "-m", "there"];
        for tree in [&linked, &gone] {
            assert!(world.tries(tree, &made_there));
        }
        fs::remove_dir_all(&gone).unwrap();
        fs::create_dir(&empty).unwrap();
        let link = dir.at("link");
        std::os::unix::fs::symlink(&linked, &link).unwrap();

        let trees = [&code, &gone, &link, &linked, &empty, &code].map(String::as_str);
        for at in [&code, &linked] {
            world.code = at.clone();
            let found = world.made(&trees, Bound::All);
            let names: Vec<&str> = found.iter().map(|one| one.worktree.as_str()).collect();
            // Git keeps the one of a worktree that somebody deleted, until it prunes it.
            assert_eq!(names, [&code, &gone, &link]);
            let main = written(&format!("{code}/.git/logs/HEAD")).0;
            let of = |name| written(&format!("{code}/.git/worktrees/{name}/logs/HEAD")).0;
            for (one, expected) in found.iter().zip([main, of("gone"), of("linked")]) {
                assert_eq!(expected.len(), 1);
                assert_eq!(one.reflog.as_ref().unwrap().made, expected);
            }
        }
    }
}

// REQ-CAPTURE-007, REQ-NFR-004: the newest 10,000 entries, and whether that is all from the bound on.
#[test]
fn a_very_long_reflog_is_cut_and_says_so() {
    let fixture = Fixture::new("sha1");
    let layout = fixture.layout();
    let head = crate::git(&fixture.code, &["rev-parse", "HEAD"]);
    let head = head.trim_end();
    let file = format!("{}/.git/logs/HEAD", fixture.code);
    // The time of an entry is that of its commit, and Git reads that from the commit.
    let at = Time::new(1_700_000_000).unwrap();
    for (entries, bound, count, is_cut) in [
        (9_999, Bound::All, 9_999, false),
        (10_001, Bound::All, 10_000, true),
        (10_001, Bound::From(at), 10_000, true),
        (
            10_001,
            Bound::From(Time::new(1_700_000_001).unwrap()),
            0,
            false,
        ),
    ] {
        let line = format!("{head} {head} c <c@x> 1700000000 +0000\tcommit: x\n");
        fs::write(&file, line.repeat(entries)).unwrap();
        let mut host = crate::real(&fixture.code);
        let found = made(
            &mut host,
            &layout,
            std::slice::from_ref(&fixture.code),
            bound,
        );
        let reflog = found[0].reflog.as_ref().unwrap();
        assert_eq!((reflog.made.len(), reflog.is_cut), (count, is_cut));
    }
}
