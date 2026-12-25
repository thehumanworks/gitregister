//! What the reflog of the `HEAD` of a worktree says of commits: which of them are only steps of a rebase (ARCHITECTURE section
//! 5.4).

use std::collections::BTreeSet;

use crate::ids::CommitId;

/// How the text before the first colon of a message ends when a rebase wrote the commit. What stands before that is the name of
/// the action, which can be any: `rebase (continue)` with an old Git, `pull --rebase origin main`, or what the user set.
const STEPS: [&[u8]; 6] = [
    b" (pick)",
    b" (fixup)",
    b" (squash)",
    b" (reword)",
    b" (edit)",
    b" (merge)",
];

/// The commits that a rebase made in a worktree as its steps, and on which its `HEAD` never stood otherwise. No text of a message is
/// kept.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reflog {
    made: BTreeSet<CommitId>,
}

impl Reflog {
    /// Reads what `git log -g --format=%H %gs` prints: a line for each entry, with the commit that `HEAD` came to and the message.
    /// A line that does not begin with the ID of a commit says nothing.
    pub fn parse(printed: &[u8]) -> Reflog {
        let mut made = BTreeSet::new();
        let mut others = BTreeSet::new();
        for line in printed.split(|byte| *byte == b'\n') {
            let mut parts = line.splitn(2, |byte| *byte == b' ');
            let commit = parts
                .next()
                .and_then(|commit| std::str::from_utf8(commit).ok());
            let Some(commit) = commit.and_then(CommitId::new) else {
                continue;
            };
            match is_step(parts.next().unwrap_or_default()) {
                true => made.insert(commit),
                false => others.insert(commit),
            };
        }
        made.retain(|commit| !others.contains(commit));
        Reflog { made }
    }

    /// Whether every entry of the commit is a step of a rebase, and there is one.
    pub fn is_of_rebase(&self, commit: &CommitId) -> bool {
        self.made.contains(commit)
    }
}

/// Whether the message is that of a step of a rebase which came to a commit. Any other one says that `HEAD` stood there outside of
/// the steps, where somebody can have made the commit or can have amended it later: `commit`, `checkout`, or `rebase (finish)`. The
/// commit that `rebase --continue` makes can be all the work of somebody on a conflict, and an old Git writes `rebase` for a commit
/// in an `exec` line, so these are none either.
fn is_step(message: &[u8]) -> bool {
    let end = message.windows(2).position(|two| two == b": ");
    let Some(action) = end.and_then(|end| message.get(..end)) else {
        return false;
    };
    // `git commit` writes `commit (merge)` for a merge that somebody ended, and a rebase only has the same end.
    let is_commit = action.starts_with(b"commit (");
    !is_commit && STEPS.iter().any(|step| action.ends_with(step))
}
