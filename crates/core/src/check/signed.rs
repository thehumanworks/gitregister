//! The policy `signed`.

use super::input::{History, Range, RangeCommit, RemoteLedger, Signature};
use super::unread::{Doubts, Effect, Unread};
use super::verdict::{Gap, Item, Policy, Verdict, Violation};

fn signed_effect(unread: Unread) -> Effect {
    match unread {
        // The policy is about the published ledgers, and not about the range or the local ledger.
        Unread::RestOfTheRange
        | Unread::RecordOfANewerFormat
        | Unread::Links
        | Unread::MoreNamedSessions
        | Unread::Queue => Effect::None,
    }
}

/// Whether every published ledger commit has a signature that Git accepts. The range has no part in it, and can be one
/// without commits.
pub fn signed(range: &Range, remotes: &[RemoteLedger]) -> Verdict {
    let mut verdict = Verdict::new(Policy::Signed);
    let of_commits = range.commits.iter().flat_map(RangeCommit::unread);
    let doubts = Doubts::new(range.unread().chain(of_commits), signed_effect);
    verdict.leave_open(&Item::new(()), &doubts.gaps);
    if remotes.is_empty() {
        verdict.leave_open(&Item::new(()), &[Gap::NoRemoteLedger]);
    }
    for ledger in remotes {
        let of_remote = Item {
            remote: Some(ledger.remote.clone()),
            ..Item::new(())
        };
        // The copy of a ledger has a commit at least, so an empty list is no whole one.
        let commits = match &ledger.history {
            History::Whole(commits) if !commits.is_empty() => commits,
            History::Whole(_) | History::NotRead => {
                verdict.leave_open(&of_remote, &[Gap::HistoryNotRead]);
                continue;
            }
        };
        for (commit, signature) in commits {
            let this = Item {
                ledger_commit: Some(commit.clone()),
                ..of_remote.clone()
            };
            let is_certain = !doubts.unsettled;
            match signature {
                Signature::LeftOut => continue,
                Signature::Accepted => {}
                Signature::NotSigned => {
                    verdict.find_wrong(&this, Violation::NotSigned, is_certain, &[]);
                }
                Signature::NotAccepted => {
                    verdict.find_wrong(&this, Violation::NotAccepted, is_certain, &[]);
                }
                Signature::CannotVerify => verdict.leave_open(&this, &[Gap::CannotVerify]),
            }
            verdict.look_at_one();
        }
    }
    verdict
}
