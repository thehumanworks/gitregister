//! Which commits of a rebase are Git's own (ARCHITECTURE section 5.4): what somebody commits or amends in the middle of one is
//! real and keeps its session, also where the hooks of Git say the same of it as of a temporary commit of a squash.

use std::path::Path;
use std::process::Output;

use register_core::event::{Body, Parsed, parse};
use register_core::ids::CommitId;
use register_core::record::Rewrite as How;

use super::World;
use super::rewritten::{EDITED, commit, shown};
use super::squashed::{gits, goes_on, short, tells_all_but, tells_the_rest, with_waiting};

impl World {
    /// Starts a rebase whose list `sed` changes. It can end or stop.
    pub fn rebases(&mut self, edit: &str, args: &[&str]) {
        let editors = [
            ("GIT_SEQUENCE_EDITOR", format!("sed -i.old -e '{edit}'")),
            ("GIT_EDITOR", "true".to_string()),
        ];
        let before = self.env.len();
        for (name, value) in editors {
            self.env.push((name.to_string(), value));
        }
        let _: Output = self.try_git(&[&["rebase", "-q", "-i"], args].concat());
        self.env.truncate(before);
    }

    /// Starts a rebase that does what this list says.
    pub fn rebases_by(&mut self, list: &[String], args: &[&str]) {
        let path = self.dir.at("list");
        std::fs::write(&path, list.join("\n") + "\n").unwrap();
        let copies = ("GIT_SEQUENCE_EDITOR".to_string(), format!("cp '{path}'"));
        self.env.push(copies);
        let _: Output = self.try_git(&[&["rebase", "-q", "-i"], args].concat());
        self.env.pop();
    }

    pub fn is_rebasing(&self) -> bool {
        std::fs::exists(format!("{}/.git/rebase-merge", self.code())).unwrap()
    }

    /// Goes on with the rebase, which ends then.
    pub fn ends_the_rebase(&mut self) {
        assert!(self.is_rebasing());
        self.env
            .push(("GIT_EDITOR".to_string(), "true".to_string()));
        let output = self.try_git(&["rebase", "--continue"]);
        self.env.pop();
        assert!(!self.is_rebasing(), "{output:?}");
    }

    /// Whether a rebase in the queue says that one commit became the other.
    pub fn has_rebase(&self, old: &str, new: &str) -> bool {
        let events = std::fs::read_dir(format!("{}/events", self.register()));
        let files = events.unwrap().map(|entry| entry.unwrap().path());
        let mut events = files.filter_map(|path| parse(&std::fs::read(path).ok()?).ok());
        events.any(|event| match event {
            Parsed::Known(event) => match event.body() {
                Body::Rewrite(rewrite) => {
                    let mut pairs = rewrite.pairs.as_slice().iter();
                    let is_it = |(from, to): &(CommitId, CommitId)| {
                        (from.as_str(), to.as_str()) == (old, new)
                    };
                    rewrite.how == How::Rebase && pairs.any(is_it)
                }
                _ => false,
            },
            Parsed::Newer => false,
        })
    }

    /// Puts a file in the index.
    pub fn adds(&self, file: &str, text: &str) {
        let path = self.dir.at(&format!("code/{file}"));
        self.put(&path, text.as_bytes(), 0o644);
        self.git(&["add", file]);
    }

    /// The messages of the reflog of `HEAD` for a commit, before their first colon.
    pub fn entries(&self, commit: &str) -> Vec<String> {
        let output = self.try_git(&["reflog", "--format=%H %gs"]);
        let text = String::from_utf8(output.stdout).unwrap();
        let entries = text.lines().filter_map(|line| line.strip_prefix(commit));
        let entries = entries.map(|entry| entry.split_once(": ").unwrap().0.trim().to_string());
        entries.collect()
    }
}

/// A session is open that has made nothing yet, and a person has made two commits.
fn with_commits_of_a_person(git: &Path) -> World {
    let (mut world, _) = with_waiting(git, 0);
    goes_on(&mut world, false);
    commit(&world, "f1", "text");
    commit(&world, "f2", "text");
    world
}

// REQ-LINEAGE-001, REQ-LINK-001 (ARCHITECTURE section 5.4): at an `edit` stop an agent makes a commit, and a person amends it
// and goes on. The pairs are those of a temporary commit: an amend leads from it to what the rebase says it made.
#[test]
fn a_commit_that_an_agent_made_at_a_stop_keeps_its_session() {
    for git in gits() {
        let mut world = with_commits_of_a_person(&git);
        goes_on(&mut world, true);
        world.rebases("1s/^pick/edit/", &["HEAD~2"]);
        let made = commit(&world, "f3", "by the agent");
        goes_on(&mut world, false);
        world.git(&["commit", "-q", "--amend", "-m", "in other words"]);
        let amended = world.id("HEAD");
        world.ends_the_rebase();
        assert_eq!(world.id("HEAD~1"), amended);
        world.env.clear();
        tells_the_rest(&world);
        assert_eq!(world.origins(&amended), short(std::slice::from_ref(&made)));
        let links = shown(&world, &made);
        assert!(links[0].contains("env:claude-code"), "{links:?}");
    }
}

// REQ-LINEAGE-001, REQ-LINK-001 (ARCHITECTURE section 5.4): the same when the agent amends the commit at which the rebase
// stopped, which Git has made again on another base, and a person amends it once more.
#[test]
fn a_commit_that_an_agent_amended_at_a_stop_keeps_its_session() {
    for git in gits() {
        let mut world = with_commits_of_a_person(&git);
        let base = world.another_base(2);
        goes_on(&mut world, true);
        world.rebases("1s/^pick/edit/", &["--onto", &base, "HEAD~2"]);
        let first = world.id("HEAD");
        world.adds("f3", "by the agent");
        world.git(&["commit", "-q", "--amend", "-m", "one"]);
        let made = world.id("HEAD");
        goes_on(&mut world, false);
        world.git(&["commit", "-q", "--amend", "-m", "in other words"]);
        let amended = world.id("HEAD");
        world.ends_the_rebase();
        world.env.clear();
        tells_the_rest(&world);
        let links = shown(&world, &made);
        assert!(links[0].contains("env:claude-code"), "{links:?}");
        assert_eq!(world.origins(&amended), short(std::slice::from_ref(&made)));
        // The commit that Git made at the stop is before a real one, so it is decided, and has the marker of the agent as well.
        assert!(shown(&world, &first)[0].contains("env:claude-code"));
    }
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4): a commit that waits is amended, and then a branch is rebased onto it whose one
// commit has nothing left to do there. An old Git says of that commit that it became the amended one.
#[test]
fn a_commit_that_was_amended_before_a_branch_came_onto_it_keeps_its_session() {
    let [_, git] = &gits()[..] else {
        return;
    };
    let (mut world, _) = with_waiting(git, 0);
    assert!(String::from_utf8_lossy(&world.try_git(&["version"]).stdout).contains("2.34"));
    world.git(&["branch", "side"]);
    world.adds("more", "more");
    let made = commit(&world, EDITED[0], "text");
    world.git(&["checkout", "-q", "side"]);
    goes_on(&mut world, false);
    let other = commit(&world, EDITED[0], "text");
    world.git(&["checkout", "-q", "main"]);
    world.git(&["commit", "-q", "--amend", "-m", "in other words"]);
    let amended = world.id("HEAD");
    // Nobody looks at the queue before the rebase has ended.
    let queue = world.hold_queue();
    world.try_git(&["rebase", "-q", "main", "side"]);
    assert_eq!(world.id("HEAD"), amended);
    assert!(world.has_rebase(&other, &amended));
    drop(queue);
    world.ok(&["drain"]);
    tells_the_rest(&world);
    // The person changed a file on the other branch that the session had edited.
    assert_eq!(world.origins(&amended), short(&[made, other]));
}

/// A person made two commits, and an agent rebased them, whose start nobody told: a marker is all that is known of its session,
/// and without a transcript that is no link. Gives the commits that the rebase made.
fn with_rebase_of_an_agent(git: &Path) -> (World, [String; 2]) {
    let mut world = World::with_git(git);
    world.ok(&["init"]);
    goes_on(&mut world, false);
    commit(&world, "f1", "text");
    commit(&world, "f2", "text");
    let base = world.another_base(2);
    goes_on(&mut world, true);
    world.git(&["rebase", "-q", "--onto", &base, "HEAD~2"]);
    let made = [world.id("HEAD~1"), world.id("HEAD")];
    (world, made)
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): an agent rebased two commits of a person, and then a person makes the
// second one and a commit of the agent one. After a line that is no commit Git says of the second one that it became itself. It
// is on the branch before the rebase, so somebody saw it, although a rebase wrote it and an amend leads from it to the new one.
#[test]
fn a_commit_that_the_rebase_left_as_it_was_keeps_its_session() {
    for git in gits() {
        for between in ["exec true", "break"] {
            let what = format!("{} {between}", git.display());
            let (mut world, [first, second]) = with_rebase_of_an_agent(&git);
            let entries = world.entries(&second);
            assert_eq!(entries, ["rebase (finish)", "rebase (pick)"], "{what}");
            let third = commit(&world, "f3", "by the agent");
            goes_on(&mut world, false);
            let list = [
                format!("pick {first}"),
                "exec true".to_string(),
                format!("pick {second}"),
                between.to_string(),
                format!("fixup {third}"),
            ];
            // Nobody looks at the queue before the rebase has ended.
            let queue = world.hold_queue();
            world.rebases_by(&list, &["HEAD~3"]);
            if between == "break" {
                world.ends_the_rebase();
            }
            assert!(
                !world.is_rebasing() && world.has_rebase(&second, &second),
                "{what}"
            );
            // It moved `HEAD` to the commit, and that is no step.
            assert!(world.entries(&second).contains(&"rebase".to_string()));
            drop(queue);
            world.env.clear();
            tells_the_rest(&world);
            assert_eq!(
                world.origins("HEAD"),
                short(&[second.clone(), third]),
                "{what}"
            );
            let links = shown(&world, &second);
            assert!(links[0].contains("env:claude-code"), "{what} {links:?}");
        }
    }
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): the same with a commit that a rebase wrote before. For an old Git both
// pairs are those of a squash then, and only the end of that rebase in the reflog says that `HEAD` stood on the commit. The other
// branch is of the person or of the agent.
#[test]
fn a_picked_commit_that_was_amended_before_a_branch_came_onto_it_keeps_its_session() {
    for (n, git) in gits().iter().enumerate() {
        for is_agent in [true, false] {
            let what = format!("{} {is_agent}", git.display());
            let (mut world, [_, picked]) = with_rebase_of_an_agent(git);
            // One drain looks at all of it, with the transcript.
            let queue = world.hold_queue();
            world.git(&["checkout", "-q", "-b", "side", "HEAD~1"]);
            goes_on(&mut world, is_agent);
            world.adds("f2", "text");
            world.git(&["commit", "-q", "-m", "the same change"]);
            let other = world.id("HEAD");
            world.git(&["checkout", "-q", "main"]);
            goes_on(&mut world, false);
            world.adds("more", "more");
            world.git(&["commit", "-q", "--amend", "-m", "in other words"]);
            let amended = world.id("HEAD");
            world.try_git(&["rebase", "-q", "main", "side"]);
            assert_eq!(world.id("HEAD"), amended, "{what}");
            // The new Git names no commit that it dropped.
            let is_old = n > 0;
            assert_eq!(world.has_rebase(&other, &amended), is_old, "{what}");
            world.env.clear();
            world.says("Stop");
            drop(queue);
            world.ok(&["drain"]);
            tells_all_but(&world, if is_old { 0 } else { 1 });
            let links = shown(&world, &picked);
            assert!(links[0].contains("env:claude-code"), "{what} {links:?}");
            let mut expected = vec![picked];
            expected.extend((is_old && is_agent).then_some(other));
            assert_eq!(world.origins(&amended), short(&expected), "{what}");
        }
    }
}

/// Three commits that wait and become one on another base, where the second one has a conflict. The rebase has stopped at it,
/// and what is to come of it is in the index. Gives the three commits, and the one that Git made of the first.
fn with_conflict(git: &Path, is_agent: bool) -> (World, Vec<String>, String) {
    let (mut world, made) = with_waiting(git, 3);
    world.git(&["checkout", "-q", "--detach", "HEAD~3"]);
    goes_on(&mut world, false);
    let base = commit(&world, EDITED[1], "another text");
    world.git(&["checkout", "-q", "main"]);
    goes_on(&mut world, is_agent);
    world.rebases("2,$s/^pick/fixup/", &["--onto", &base, "HEAD~3"]);
    assert!(world.is_rebasing());
    let first = world.id("HEAD");
    world.adds(EDITED[1], "both texts");
    (world, made, first)
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): somebody ends a conflict in the middle of a squash with a commit.
// That commit is real, whoever made it, so it is decided, and it is an origin when an agent left its marker there. No link of
// the old commits is lost.
#[test]
fn a_conflict_that_was_ended_with_a_commit_loses_no_link() {
    for git in gits() {
        for is_agent in [true, false] {
            let (mut world, made, _) = with_conflict(&git, is_agent);
            world.git(&["commit", "-q", "-m", "both"]);
            let own = world.id("HEAD");
            world.ends_the_rebase();
            assert_eq!(world.entries(&own), ["commit"]);
            world.env.clear();
            tells_the_rest(&world);
            let mut expected = made;
            // A person did all of it by hand, and the session has nothing to do with that.
            expected.extend(is_agent.then_some(own));
            assert_eq!(world.origins("HEAD"), short(&expected), "{is_agent}");
        }
    }
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): the same when `rebase --continue` commits what was staged. That can
// be all the work of an agent on the conflict, so it is no temporary commit but one more origin, and the commit that led to it
// is none either.
#[test]
fn a_conflict_that_was_ended_by_going_on_loses_no_link() {
    for git in gits() {
        for is_agent in [true, false] {
            let (mut world, mut made, first) = with_conflict(&git, is_agent);
            world.ends_the_rebase();
            let own = world.id("HEAD@{2}");
            assert_eq!(world.entries(&own), ["rebase (continue)"]);
            // The stop itself leaves nothing in the reflog.
            assert_eq!(world.entries(&first), ["rebase (pick)"]);
            world.env.clear();
            tells_the_rest(&world);
            made.push(own);
            assert_eq!(world.origins("HEAD"), short(&made), "{is_agent}");
            assert!(!shown(&world, &first).is_empty());
        }
    }
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4): a squash that gives the commits a new date and author is one like the others.
#[test]
fn a_squash_with_new_dates_has_no_temporary_origin() {
    for git in gits() {
        let (mut world, made) = with_waiting(&git, 3);
        goes_on(&mut world, true);
        world.rebases("2,$s/^pick/fixup/", &["--reset-author-date", "HEAD~3"]);
        world.env.clear();
        tells_the_rest(&world);
        assert_eq!(world.origins("HEAD"), short(&made));
    }
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4): the reflog is one of a repository that keeps its refs in tables,
// which the old Git cannot read.
#[test]
fn the_reflog_of_a_repository_with_tables_is_read() {
    let mut world = World::new();
    world.git(&["refs", "migrate", "--ref-format=reftable"]);
    let made = world.waits_with(3);
    let base = world.another_base(3);
    goes_on(&mut world, true);
    world.squashes(3, Some(&base));
    world.env.clear();
    tells_the_rest(&world);
    assert_eq!(world.origins("HEAD"), short(&made));
}

// REQ-LINEAGE-001 (ARCHITECTURE section 5.4): the rebase runs in a linked worktree, of which only the own `HEAD` says what
// happened there. The drain runs in the main one.
#[test]
fn the_reflog_is_that_of_the_worktree_of_the_rebase() {
    for git in gits() {
        let (mut world, made) = with_waiting(&git, 3);
        let base = world.another_base(3);
        let linked = world.dir.at("linked");
        world.git(&["worktree", "add", "-q", "--detach", &linked]);
        goes_on(&mut world, true);
        let sequence = "sed -i.old -e '2,$s/^pick/fixup/'".to_string();
        world
            .env
            .push(("GIT_SEQUENCE_EDITOR".to_string(), sequence));
        let onto = ["rebase", "-q", "-i", "--onto", &base, "HEAD~3"];
        world.git(&[&["-C", &linked], &onto[..]].concat());
        world.env.clear();
        let new = crate::git(&linked, &["rev-parse", "HEAD"]);
        tells_the_rest(&world);
        assert_eq!(world.origins(new.trim_end()), short(&made));
    }
}

// REQ-LINEAGE-001, REQ-CAPTURE-008 (ARCHITECTURE section 5.4): without a reflog nobody can tell which commits are Git's own.
// They are decided like others, so there can be one origin more, and no link is lost.
#[test]
fn without_a_reflog_no_link_is_lost() {
    for git in gits() {
        for is_agent in [true, false] {
            let mut world = World::with_git(&git);
            world.git(&["config", "core.logAllRefUpdates", "false"]);
            std::fs::remove_dir_all(world.dir.at("code/.git/logs")).unwrap();
            let made = world.waits_with(4);
            goes_on(&mut world, is_agent);
            world.squashes(4, None);
            world.env.clear();
            tells_the_rest(&world);
            let origins = world.origins("HEAD");
            assert!(short(&made).iter().all(|one| origins.contains(one)));
            // The last one of the two that Git made. What the other one is linked to goes the same way.
            assert_eq!(origins.len(), made.len() + 1, "{is_agent}");
        }
    }
}
