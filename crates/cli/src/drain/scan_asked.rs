//! What a scan asks Git before it takes the lock (ARCHITECTURE section 5.10): which of the commits of the reflogs are to be decided, and
//! which amends count.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::Fault;
use register_core::event::{AbsolutePath, Commit};
use register_core::ids::{CommitId, Time};
use register_core::marker::Markers;
use register_core::scan::Origin;
use register_host::{Host, Repo};

use super::round::Around;
use super::standing::reached;
use crate::machine::Machine;
use crate::scan::reflog::InWorktree;

/// What Git says of the commits. It is asked before the lock is taken, because no commit changes.
#[derive(Default)]
pub struct Asked {
    /// Those to decide, as if a hook without markers had told of them.
    pub commits: Vec<Commit>,
    /// The amends: the old commit, the new one, and when.
    pub pairs: Vec<(CommitId, CommitId, Time)>,
    /// The new commits of the amends that something reaches.
    pub here: BTreeSet<CommitId>,
    /// How many there are that nothing reaches any more and that no amend replaced.
    pub unreachable: u64,
}

/// Finds out which of the commits are to be decided and which amends count. None where Git would fetch what it lacks.
pub fn ask(
    machine: &mut impl Machine,
    around: &mut Around<'_>,
    made: &[InWorktree],
) -> Result<Option<Asked>, Fault> {
    let mut worktrees = Vec::new();
    for one in made {
        // The hooks name a worktree by where it is.
        let real = around.paths.certain(machine, &one.worktree);
        worktrees.push(AbsolutePath::new(
            &real.unwrap_or_else(|| one.worktree.clone()),
        ));
    }
    let all = made.iter().zip(worktrees);
    let all = all.filter_map(|(one, worktree)| Some((one.reflog.as_ref()?, worktree?)));
    let all = all.flat_map(|(reflog, worktree)| {
        let with_worktree = move |made| (made, worktree.clone());
        reflog.made.iter().map(with_worktree)
    });
    let mut entries: BTreeMap<&CommitId, _> = BTreeMap::new();
    let mut pairs: BTreeMap<(&CommitId, &CommitId), Time> = BTreeMap::new();
    for (made, worktree) in all {
        if let Origin::Amend(Some(old)) = &made.origin {
            pairs.insert((old, &made.commit), made.at);
        }
        entries.entry(&made.commit).or_insert((made.at, worktree));
    }
    let olds = pairs.keys().map(|(old, _)| *old);
    let ids: BTreeSet<&CommitId> = entries.keys().copied().chain(olds).collect();
    let Some(there) = reached(machine, around.layout, &ids)? else {
        return Ok(None);
    };
    let both =
        |(old, new): &(&CommitId, &CommitId)| there.contains_key(old) && there.contains_key(new);
    pairs.retain(|pair, _| both(pair));
    let ends = pairs.keys().flat_map(|(old, new)| [*old, *new]);
    let parents = parents(machine, &ends.collect())?;
    // Git can have dropped the entry between the two, and an amend keeps the parents.
    pairs.retain(|(old, new), _| {
        let old = parents.get(old);
        old.is_some() && old == parents.get(new)
    });

    let mut asked = Asked::default();
    let is_here = |commit: &CommitId| there.get(commit) == Some(&true);
    let replaced: BTreeSet<&CommitId> = pairs.keys().map(|(old, _)| *old).collect();
    for (commit, (at, worktree)) in entries {
        if !is_here(commit) && !replaced.contains(commit) {
            asked.unreachable += 1;
            continue;
        }
        asked.commits.push(Commit {
            at,
            commit: commit.clone(),
            worktree,
            markers: Markers::default(),
        });
    }
    for ((old, new), at) in pairs {
        if is_here(new) {
            asked.here.insert(new.clone());
        }
        asked.pairs.push((old.clone(), new.clone(), at));
    }
    Ok(Some(asked))
}

/// The parents of each of these commits, which are all there. One question for all of them.
fn parents(
    host: &mut impl Host,
    commits: &BTreeSet<&CommitId>,
) -> Result<BTreeMap<CommitId, Vec<String>>, Fault> {
    if commits.is_empty() {
        return Ok(BTreeMap::new());
    }
    let ids = commits.iter().flat_map(|id| [id.as_str(), "\n"]);
    let args = ["rev-list", "--parents", "--no-walk", "--stdin"];
    let output = host.git(Repo::Code, &args, ids.collect::<String>().as_bytes());
    let output = output.ok().filter(|output| output.status == 0);
    let printed = output.and_then(|output| String::from_utf8(output.stdout).ok());
    let printed = printed.ok_or(Fault::Git)?;
    let line = |line: &str| {
        let mut ids = line.split(' ');
        let commit = CommitId::new(ids.next()?)?;
        Some((commit, ids.map(str::to_string).collect()))
    };
    let parents: Option<BTreeMap<_, _>> = printed.lines().map(line).collect();
    parents.ok_or(Fault::Git)
}
