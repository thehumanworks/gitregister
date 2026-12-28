//! Which commits are published for a remote (ARCHITECTURE section 5.5, "Published commits"), and what it costs to ask.

use std::collections::BTreeMap;

use register_cli::sync::published::{Standings, find};
use register_core::event::RemoteName;
use register_core::sync::commits::Standing;

use super::*;

fn commit(id: &str) -> CommitId {
    CommitId::new(id.trim()).unwrap()
}

/// Asks with this Git, and gives how many programs were started too.
fn ask(
    of: &Fixture,
    git_program: &std::path::Path,
    asked: &BTreeSet<CommitId>,
    heads: &[CommitId],
) -> (Standings, usize) {
    let mut machine = Disturbed::on(Counted::new(of, git_program).host());
    let layout = of.layout();
    let own = (&RemoteName::new("origin").unwrap(), heads);
    let found = find(&mut &mut machine, &layout, asked, own, "gitregister").unwrap();
    (found, machine.git.len())
}

/// A commit with these parents, on no branch.
fn child(of: &Fixture, message: &str, parents: &[&str]) -> String {
    let tree = format!("{}^{{tree}}", parents.first().unwrap_or(&"HEAD"));
    let tree = git(&of.code, &["rev-parse", &tree]);
    let mut args = vec!["commit-tree", tree.trim(), "-m", message];
    for parent in parents {
        args.extend(["-p", parent]);
    }
    git(&of.code, &args).trim().to_string()
}

// REQ-SYNC-001, REQ-PRIV-001: each of the three answers, for every kind of head and every place of local work.
#[test]
fn a_commit_is_published_local_or_neither() {
    for git_program in gits() {
        for format in ["sha1", "sha256"] {
            let of = Fixture::new(format);
            let base = of.id("HEAD");
            let make = |name: &str| child(&of, name, &[&base]);
            let (under_tag, tag_only) = (make("under a tag"), make("another"));
            let (on_branch, detached, own_head, lost) =
                (make("branch"), make("worktree"), make("head"), make("lost"));
            git(&of.code, &["tag", "-a", "-m", "x", "annotated", &under_tag]);
            git(&of.code, &["branch", "topic", &on_branch]);
            // A remote-tracking ref and a tag here say nothing: only what the remote advertises counts.
            git(&of.code, &["update-ref", "refs/remotes/origin/x", &lost]);
            git(&of.code, &["tag", "here", &tag_only]);
            let other = of.dir.at("other worktree");
            git(
                &of.code,
                &["worktree", "add", "-q", "--detach", &other, &detached],
            );
            git(&of.code, &["checkout", "-q", "--detach", &own_head]);
            let missing = "7".repeat(base.len());
            // An ID of the other format that begins like a commit here.
            let foreign = match base.len() {
                40 => format!("{base}{}", "0".repeat(24)),
                _ => base[..40].to_string(),
            };
            let tree = git(&of.code, &["rev-parse", "HEAD^{tree}"]);
            let all = [
                &base, &under_tag, &tag_only, &on_branch, &detached, &own_head, &lost, &missing,
                &foreign,
            ];
            let asked: BTreeSet<CommitId> = all
                .iter()
                .map(|id| commit(id))
                .chain([commit(&tree)])
                .collect();

            // The heads are an annotated tag, a tag on a tree, and two that are not here.
            let heads = [&of.id("annotated"), &tree, &missing, &missing].map(|id| commit(id));
            let (found, _) = ask(&of, &git_program, &asked, &heads);
            assert_eq!((found.heads_not_here, found.is_shallow), (2, false));
            let published: BTreeSet<&str> = [base.as_str(), &under_tag].into();
            let local: BTreeSet<&str> = [on_branch.as_str(), &detached, &own_head].into();
            for id in &asked {
                let expected = match id.as_str() {
                    id if published.contains(id) => Standing::Published,
                    id if local.contains(id) => Standing::Local,
                    _ => Standing::Other,
                };
                assert_eq!(found.commits[id], expected, "{id:?}");
            }
            // Without a head nothing is published.
            let (found, _) = ask(&of, &git_program, &asked, &[]);
            assert_eq!(found.commits[&commit(&base)], Standing::Local);
            assert_eq!(found.commits[&commit(&under_tag)], Standing::Other);
        }
    }
}

// REQ-SYNC-004, REQ-PRIV-001: what only a tracking branch of another remote reaches is work that is elsewhere, for a remote whose
// name begins like the own one too. A branch of the own remote, a tag and what nothing reaches say nothing, and what is
// published or on a branch here is that.
#[test]
fn a_commit_that_only_another_remote_has_is_elsewhere() {
    for git_program in gits() {
        for format in ["sha1", "sha256"] {
            let of = Fixture::new(format);
            let base = of.id("HEAD");
            let make = |name: &str| child(&of, name, &[&base]);
            for (name, to) in [
                ("origin", "refs/remotes/origin/*"),
                ("origin/stream", "refs/remotes/origin/stream/*"),
                ("fork", "refs/remotes/fork/*"),
                ("aside", "refs/aside/*"),
            ] {
                let key = format!("remote.{name}.fetch");
                let refspec = format!("+refs/heads/*:{to}");
                git(&of.code, &["config", &key, &refspec]);
            }
            let mut expected = BTreeMap::new();
            for (name, standing) in [
                ("refs/remotes/origin/x", Standing::Other),
                ("refs/remotes/origin/stream/x", Standing::Elsewhere),
                ("refs/remotes/fork/deep/x", Standing::Elsewhere),
                ("refs/remotes/gone/x", Standing::Elsewhere),
                ("refs/aside/x", Standing::Elsewhere),
                ("refs/tags/x", Standing::Other),
            ] {
                let commit_there = make(name);
                let tip = child(&of, "more", &[&commit_there]);
                git(&of.code, &["update-ref", name, &tip]);
                expected.insert(commit(&commit_there), standing);
            }
            expected.insert(commit(&make("lost")), Standing::Other);
            let (here, there) = (make("here"), make("there"));
            for (id, standing) in [(&here, Standing::Local), (&there, Standing::Published)] {
                expected.insert(commit(id), standing);
                let tip = child(&of, "both", &[id]);
                let name = format!("refs/remotes/fork/{}", &tip[..9]);
                git(&of.code, &["update-ref", &name, &tip]);
            }
            git(&of.code, &["branch", "topic", &here]);
            // Where a clone puts the first branch of a remote, and one that is gone.
            for (from, to) in [("fork", "deep/x"), ("origin", "gone")] {
                let (from, to) = (
                    format!("refs/remotes/{from}/HEAD"),
                    format!("refs/remotes/{from}/{to}"),
                );
                git(&of.code, &["symbolic-ref", &from, &to]);
            }
            let asked = expected.keys().cloned().collect();
            let (found, _) = ask(&of, &git_program, &asked, &[commit(&there)]);
            assert_eq!(found.commits, expected);
        }
    }
}

// REQ-SYNC-001: on histories with merges the answer is the one that following the parents by hand gives.
#[test]
fn the_answer_is_what_the_parents_say() {
    let of = Fixture::new("sha1");
    let mut random = crate::random::Rng::new(42);
    let mut parents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut all = vec![of.id("HEAD")];
    parents.insert(all[0].clone(), Vec::new());
    for number in 0..40 {
        let count = 1 + random.below(2);
        let mut chosen: Vec<String> = (0..count)
            .map(|_| all[random.below(all.len())].clone())
            .collect();
        chosen.dedup();
        let names: Vec<&str> = chosen.iter().map(String::as_str).collect();
        let id = child(&of, &format!("{number}"), &names);
        parents.insert(id.clone(), chosen);
        all.push(id);
    }
    let reached = |from: &[String]| {
        let mut found = BTreeSet::new();
        let mut next = from.to_vec();
        while let Some(id) = next.pop() {
            if found.insert(id.clone()) {
                next.extend(parents[&id].clone());
            }
        }
        found
    };
    git(&of.code, &["checkout", "-q", "--detach"]);
    let head = of.id("HEAD");
    let asked: BTreeSet<CommitId> = all.iter().map(|id| commit(id)).collect();
    for round in 0..8 {
        let mut some = |count| -> Vec<String> {
            (0..count)
                .map(|_| all[random.below(all.len())].clone())
                .collect()
        };
        let (heads, branches) = (some(2), some(2));
        for (number, id) in branches.iter().enumerate() {
            git(
                &of.code,
                &["update-ref", &format!("refs/heads/b{number}"), id],
            );
        }
        git(&of.code, &["update-ref", "refs/heads/main", &branches[0]]);
        let published = reached(&heads);
        let local = reached(&[branches, vec![head.clone()]].concat());
        let heads: Vec<CommitId> = heads.iter().map(|id| commit(id)).collect();
        let (found, _) = ask(&of, &gits()[round % gits().len()], &asked, &heads);
        for id in &asked {
            let expected = match id.as_str() {
                id if published.contains(id) => Standing::Published,
                id if local.contains(id) => Standing::Local,
                _ => Standing::Other,
            };
            assert_eq!(found.commits[id], expected);
        }
    }
}

// REQ-NFR-005, REQ-SYNC-003: however many links there are, the same few programs are started.
#[test]
fn the_question_costs_the_same_for_any_number_of_links() {
    let of = Fixture::new("sha1");
    of.commits("long", 10_000);
    let ids = git(&of.code, &["rev-list", "long"]);
    let ids: Vec<CommitId> = ids.lines().map(commit).collect();
    let heads = [ids[5_000].clone()];
    for git_program in gits() {
        let mut counts = Vec::new();
        for count in [1, 100, 10_000] {
            let step = ids.len() / count;
            let asked: BTreeSet<CommitId> = ids.iter().step_by(step).take(count).cloned().collect();
            assert_eq!(asked.len(), count);
            let start = std::time::Instant::now();
            let (found, started) = ask(&of, &git_program, &asked, &heads);
            println!("{count} links: {started} programs, {:?}", start.elapsed());
            let published = found
                .commits
                .values()
                .filter(|one| **one == Standing::Published);
            assert_eq!(
                published.count(),
                ids.iter()
                    .skip(5_000)
                    .filter(|id| asked.contains(id))
                    .count()
            );
            counts.push(started);
        }
        assert!(
            counts
                .iter()
                .all(|count| *count == counts[0] && *count <= 5),
            "{counts:?}"
        );
    }
}

// REQ-SYNC-001: a shallow clone does not know everything that is published, and says so. A partial clone with an old Git
// would fetch what it lacks for the question, so nothing is asked and nothing sent.
#[test]
fn a_clone_that_lacks_history_says_so() {
    let two = Two::sharing("ledger", gits()[0].clone());
    two.a.committed("second");
    git(&two.a.code, &["push", "-q", "origin", "main"]);
    let shallow = two.a.dir.at("shallow/code");
    let url = format!("file://{}", two.remote);
    git("/", &["clone", "-q", "--depth", "1", &url, &shallow]);
    let run = |arguments: &[&str]| run_on(arguments, &mut Disturbed::new(&shallow));
    assert_eq!(run(&["share", "origin", "ledger"]).status, 0);
    let ran = run(&["sync", "--json"]);
    assert_eq!(
        about(&ran, "origin").get("isShallow"),
        Some(&Json::Bool(true))
    );
    assert!(run(&["sync"]).out.contains("'git fetch --unshallow'"));

    let partial = two.a.dir.at("partial/code");
    git(&two.remote, &["config", "uploadpack.allowFilter", "true"]);
    git("/", &["clone", "-q", "--filter=blob:none", &url, &partial]);
    for (git_program, is_old) in gits().into_iter().zip([false, true]) {
        let fixture = Fixture {
            dir: crate::support::TempDir::new(),
            code: partial.clone(),
        };
        let machine = || Disturbed::on(Counted::new(&fixture, &git_program).host());
        let head = git(&partial, &["rev-parse", "HEAD"]);
        crate::real(&partial).ensure_store().unwrap();
        fixture.add(vec![crate::recorded::linked(
            head.trim(),
            "codex:1",
            &["tool-commit"],
            None,
        )]);
        assert_eq!(
            run_on(&["share", "origin", "ledger"], &mut machine()).status,
            0
        );
        let ran = run_on(&["sync", "--json"], &mut machine());
        let one = about(&ran, "origin");
        assert_eq!(
            text(&one, "published") == "not tried",
            is_old,
            "{}",
            ran.out
        );
        assert_eq!(ran.err.contains("Install Git 2.45"), is_old);
        assert_eq!(sent(&one), [u64::from(!is_old), 0, 0, 0]);
    }
}
