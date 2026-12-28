//! The commits that were made in the worktrees, by the reflogs of their `HEAD`s (ARCHITECTURE section 5.10, "Which commits").

use std::collections::BTreeSet;

use register_core::scan::{Bound, Reflog};
use register_host::{Host, Layout};

use crate::drain::reflog::{NEWEST, head, printed};

/// What the reflog of a worktree says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InWorktree {
    /// The worktree, as it was given.
    pub worktree: String,
    /// None when Git cannot read the reflog. That is also so while the branch of the worktree has no commit.
    pub reflog: Option<Reflog>,
}

/// Reads the reflog of each of these worktrees, the newest 10,000 entries of it. One that has several names here is read once and
/// has the first of them. One that is not there any more is left out.
///
/// Before an amend is taken for one, the two commits have to be compared: see [`register_core::scan::Origin::Amend`].
pub fn made(
    host: &mut impl Host,
    layout: &Layout,
    worktrees: &[String],
    bound: Bound,
) -> Vec<InWorktree> {
    let mut found = Vec::new();
    let mut heads = BTreeSet::new();
    for worktree in worktrees {
        let reflog = match head(host, layout, worktree) {
            Ok(None) => continue,
            Ok(Some(head)) if heads.contains(&head) => continue,
            Ok(Some(head)) => {
                let printed = printed(host, &head, "--format=%H %ct %gs");
                heads.insert(head);
                printed.map(|printed| Reflog::parse(&printed, bound, NEWEST))
            }
            Err(_) => None,
        };
        let worktree = worktree.clone();
        found.push(InWorktree { worktree, reflog });
    }
    found
}
