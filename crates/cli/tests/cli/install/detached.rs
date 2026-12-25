//! Commits that only look like temporary ones, or that lead to one (ARCHITECTURE section 5.4): what the new commit is linked to
//! does not depend on what a commit on the way is taken for, and the commits before a temporary one are its origins.

use std::path::Path;

use super::World;
use super::rewritten::{commit, shown};
use super::squashed::{gits, goes_on, short, tells_all_but, tells_the_rest, with_waiting};

/// A person made two commits, and an agent, of which nothing but a marker is known, rebased them on a `HEAD` without a branch.
/// Git writes no end of such a rebase in the reflog. Gives the last commit.
fn with_detached_rebase_of_an_agent(git: &Path) -> (World, String) {
    let mut world = World::with_git(git);
    world.ok(&["init"]);
    goes_on(&mut world, false);
    commit(&world, "f1", "text");
    commit(&world, "f2", "text");
    let base = world.another_base(2);
    world.git(&["checkout", "-q", "--detach"]);
    goes_on(&mut world, true);
    world.git(&["rebase", "-q", "--onto", &base, "HEAD~2"]);
    let last = world.id("HEAD");
    assert_eq!(world.entries(&last), ["rebase (pick)"]);
    goes_on(&mut world, false);
    (world, last)
}

/// The commit has the session of the agent, copied from the one of its rebase, which has the marker.
fn has_session_of(world: &World, commit: &str, last: &str, what: &str) {
    assert_eq!(world.origins(commit), [&last[..12]], "{what}");
    let links = shown(world, last);
    assert!(links[0].contains("env:claude-code"), "{what} {links:?}");
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): a person squashes a commit from elsewhere into the one that the
// rebase of the agent left. The pairs and the reflog say of that one what they say of a temporary commit, and nothing else has
// the session. A drain looks at the commit before the squash as well, or none does until after it.
#[test]
fn a_squash_onto_a_detached_rebase_keeps_the_session() {
    let ways = ["exec true", "break"].into_iter();
    let ways = ways.flat_map(|between| [(between, true), (between, false)]);
    for (git, (between, is_known)) in gits()
        .iter()
        .flat_map(|git| ways.clone().map(move |way| (git, way)))
    {
        let what = format!("{} {between} {is_known}", git.display());
        let (mut world, last) = with_detached_rebase_of_an_agent(git);
        if is_known {
            world.ok(&["drain"]);
        }
        let queue = world.hold_queue();
        let linked = world.dir.at("linked");
        world.git(&["worktree", "add", "-q", "--detach", &linked, "HEAD~1"]);
        std::fs::write(format!("{linked}/f3"), "text").unwrap();
        world.git(&["-C", &linked, "add", "f3"]);
        world.git(&["-C", &linked, "commit", "-q", "-m", "elsewhere"]);
        let other = crate::git(&linked, &["rev-parse", "HEAD"]);
        let list = [
            format!("pick {last}"),
            between.to_string(),
            format!("fixup {}", other.trim_end()),
        ];
        world.rebases_by(&list, &["HEAD~1"]);
        if between == "break" {
            world.ends_the_rebase();
        }
        assert!(!world.is_rebasing(), "{what}");
        assert!(
            world.has_rebase(other.trim_end(), &world.id("HEAD")),
            "{what}"
        );
        let entries = world.entries(&last);
        assert!(
            entries.iter().all(|entry| entry == "rebase (pick)"),
            "{what} {entries:?}"
        );
        // One drain finds the squash and the transcript.
        world.env.clear();
        world.says("Stop");
        drop(queue);
        tells_the_rest(&world);
        has_session_of(&world, "HEAD", &last, &what);
    }
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): a person amends the commit that the rebase of the agent left, and
// then a branch whose one commit has nothing left to do there is rebased onto it. An old Git says of that commit that it became
// the amended one, so the pairs are those of a squash.
#[test]
fn a_commit_of_a_detached_rebase_that_was_amended_keeps_its_session() {
    for (n, git) in gits().iter().enumerate() {
        for is_known in [true, false] {
            let what = format!("{} {is_known}", git.display());
            let (mut world, last) = with_detached_rebase_of_an_agent(git);
            if is_known {
                world.ok(&["drain"]);
            }
            let queue = world.hold_queue();
            world.adds("more", "more");
            world.git(&["commit", "-q", "--amend", "-m", "in other words"]);
            let amended = world.id("HEAD");
            world.git(&["branch", "keep"]);
            world.git(&["checkout", "-q", "-b", "side", "HEAD~1"]);
            world.adds("f2", "text");
            world.git(&["commit", "-q", "-m", "the same change"]);
            let other = world.id("HEAD");
            world.try_git(&["rebase", "-q", "keep", "side"]);
            assert_eq!(world.id("HEAD"), amended, "{what}");
            // The new Git names no commit that it dropped.
            assert_eq!(world.has_rebase(&other, &amended), n > 0, "{what}");
            assert_eq!(world.entries(&last), ["rebase (pick)"], "{what}");
            // One drain finds all of it and the transcript.
            world.env.clear();
            world.says("Stop");
            drop(queue);
            tells_all_but(&world, if n > 0 { 0 } else { 1 });
            has_session_of(&world, &amended, &last, &what);
        }
    }
}

// REQ-LINEAGE-001, REQ-LINK-008 (ARCHITECTURE section 5.4): after a line that is no commit Git says of the commits so far that
// they became the temporary one, and of the last ones that they became the new one. All of them are its origins, on another base.
#[test]
fn what_led_to_a_temporary_commit_is_an_origin() {
    // The lines between, with the numbers of the commits.
    let lists: [&[&str]; 5] = [
        &["pick 0", "exec true", "fixup 1"],
        &["pick 0", "break", "fixup 1"],
        &["pick 0", "label x", "fixup 1"],
        &["pick 0", "fixup 1", "break", "fixup 2"],
        &["pick 0", "exec true", "fixup 1", "exec true", "fixup 2"],
    ];
    for git in gits() {
        for (list, is_agent) in lists.iter().flat_map(|list| [(list, true), (list, false)]) {
            let what = format!("{} {list:?} {is_agent}", git.display());
            let count = list
                .iter()
                .filter(|line| line.ends_with(['0', '1', '2']))
                .count();
            let (mut world, made) = with_waiting(&git, count);
            let base = world.another_base(count);
            goes_on(&mut world, is_agent);
            let named = |line: &&str| match line.split_once(' ') {
                Some((word, number)) if word != "exec" && word != "label" => {
                    format!("{word} {}", made[number.parse::<usize>().unwrap()])
                }
                _ => (*line).to_string(),
            };
            let list: Vec<String> = list.iter().map(named).collect();
            world.rebases_by(&list, &["--onto", &base, &format!("HEAD~{count}")]);
            if world.is_rebasing() {
                world.ends_the_rebase();
            }
            world.env.clear();
            world.ok(&["drain"]);
            tells_the_rest(&world);
            assert_eq!(world.origins("HEAD"), short(&made), "{what}");
        }
    }
}
