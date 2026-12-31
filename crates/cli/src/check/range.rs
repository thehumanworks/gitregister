//! One walk of the code repository, and the links of its commits at one ledger head.

use register_core::check::{Range, RangeCommit};
use register_core::ids::CommitId;
use register_core::message::Said;
use register_host::{Host, HostError, Store, StoreError};

use crate::code::{Code, Known, Told};

const PIECE: usize = 1_000;

/// Reads one range with the walk of `log`. Only `linked` needs the marks.
pub(super) fn read(
    code: &mut Code<'_, impl Host>,
    name: &str,
    marks: bool,
    queue_not_read: bool,
) -> Result<Range, String> {
    let mut walk = code.walk(name)?;
    let mut commits = Vec::new();
    while !walk.is_over {
        let ids = code.next(&mut walk, usize::MAX)?;
        for ids in ids.chunks(PIECE) {
            let told = code.read(&mut walk, ids)?;
            let whole = told.len() == ids.len();
            for Told {
                commit,
                mut said,
                agents: [mut author, mut committer],
            } in told
            {
                if marks && commit.known == Known::Unread {
                    return Err(format!(
                        "The message of {} is too large to check for agent marks. Check that commit separately.",
                        commit.id.as_str()
                    ));
                }
                // With a named session its link would satisfy the address too. Report only what can repair both.
                if !marks {
                    said = Said::default();
                } else if !said.sessions.is_empty() {
                    said.co_authors.clear();
                    author.clear();
                    committer.clear();
                }
                commits.push(RangeCommit {
                    id: commit.id,
                    said,
                    author,
                    committer,
                    pairs: Vec::new(),
                    newer_format: false,
                    links_not_read: false,
                });
            }
            if !whole {
                break;
            }
        }
    }
    Ok(Range {
        is_cut: walk.is_cut || code.is_shallow()?,
        // A waiting event cannot link anything to an empty range. The document still says the queue was unread.
        queue_not_read: queue_not_read && !commits.is_empty(),
        commits,
    })
}

/// A limit on one read need not make any one commit unreadable.
pub(super) fn links(
    store: &mut Store<'_, impl Host>,
    head: &CommitId,
    range: &mut Range,
) -> Result<(), StoreError> {
    for commits in range.commits.chunks_mut(PIECE) {
        piece(store, head, commits)?;
    }
    Ok(())
}

fn piece(
    store: &mut Store<'_, impl Host>,
    head: &CommitId,
    commits: &mut [RangeCommit],
) -> Result<(), StoreError> {
    let ids: Vec<_> = commits.iter().map(|one| one.id.clone()).collect();
    match store.read_ledger_part(head, &ids, &[]) {
        Ok(part) => {
            for commit in commits {
                commit.pairs = part.ledger.pairs_of_commit(&commit.id);
                commit.newer_format = part.has_unknown_classes
                    || part.ledger.has_unknown_format_of_commit(&commit.id);
                commit.links_not_read = false;
            }
        }
        Err(
            StoreError::TooLarge { .. }
            | StoreError::Host(HostError::OutputTooLarge { .. })
            | StoreError::Damaged { .. }
            | StoreError::Ledger { .. },
        ) => {
            if let [one] = commits {
                one.pairs.clear();
                one.newer_format = false;
                one.links_not_read = true;
            } else {
                let (first, last) = commits.split_at_mut(commits.len() / 2);
                piece(store, head, first)?;
                piece(store, head, last)?;
            }
        }
        Err(error) => return Err(error),
    }
    Ok(())
}
