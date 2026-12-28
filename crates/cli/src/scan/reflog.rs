//! The commits that were made in the worktrees, by the reflogs of their `HEAD`s (ARCHITECTURE section 5.10, "Which commits").

use std::collections::BTreeSet;

use register_core::scan::{Bound, Reflog};
use register_host::{Host, Layout, Repo};

use crate::drain::reflog::{NEWEST, head, head_of, printed};
use crate::worktrees::linked;

/// What the reflog of a worktree says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InWorktree {
    /// The worktree, as it was given.
    pub worktree: String,
    /// It has no entries while the branch of the worktree has no commit. None when it cannot be read.
    pub reflog: Option<Reflog>,
}

/// Reads the reflog of each of these worktrees, the newest 10,000 entries of it. One that has several names here is read once and
/// has the first of them. Of one whose directory somebody deleted Git keeps the reflog until it prunes it, and that is read too. One
/// that the repository does not know is left out.
///
/// Before an amend is taken for one, the two commits have to be compared: see [`register_core::scan::Origin::Amend`].
pub fn made(
    host: &mut impl Host,
    layout: &Layout,
    worktrees: &[String],
    bound: Bound,
) -> Vec<InWorktree> {
    // Who could not list them has no other names for them either.
    let linked = linked(host, layout).unwrap_or_default();
    let mut found = Vec::new();
    let mut heads = BTreeSet::new();
    for worktree in worktrees {
        let of_deleted = || {
            let one = linked.iter().find(|one| one.worktree == *worktree)?;
            Some(head_of(layout, &one.git_dir))
        };
        let reflog = match head(host, layout, worktree).map(|head| head.or_else(of_deleted)) {
            Ok(None) => continue,
            Ok(Some(head)) if heads.contains(&head) => continue,
            Ok(Some(head)) => {
                let reflog = read(host, &head, bound);
                heads.insert(head);
                reflog
            }
            Err(_) => None,
        };
        let worktree = worktree.clone();
        found.push(InWorktree { worktree, reflog });
    }
    found
}

fn read(host: &mut impl Host, head: &str, bound: Bound) -> Option<Reflog> {
    if let Some(printed) = printed(host, head, "--format=%H %ct %gs") {
        return Some(Reflog::parse(&printed, bound, NEWEST));
    }
    // Git fails also while there is no commit.
    let commit = format!("{head}^{{commit}}");
    let args = ["rev-parse", "--verify", "--quiet", &commit];
    let output = host.git(Repo::Code, &args, b"").ok()?;
    (output.status == 1).then(Reflog::default)
}
