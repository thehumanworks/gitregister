//! The policy `transcripts`.

use std::collections::{BTreeMap, BTreeSet};

use super::input::{Range, RangeCommit, SnapshotState, Transcript};
use super::unread::{Doubts, Effect, Unread};
use super::verdict::{Gap, Item, Policy, Verdict, Violation};
use crate::ids::{SessionKey, SnapshotId};
use crate::query::Standing;

/// The sessions with a link that counts to a commit of the range: those that [`transcripts`] wants to know about.
pub fn linked_sessions(range: &Range) -> BTreeSet<&SessionKey> {
    range.commits.iter().flat_map(RangeCommit::linked).collect()
}

fn transcripts_effect(unread: Unread) -> Effect {
    match unread {
        Unread::RestOfTheRange => Effect::MayAdd,
        // Such a record can link the commit to another session, or withdraw the one that it is linked to.
        Unread::RecordOfANewerFormat | Unread::Links => Effect::Unsettles,
        // A session that is only named has no part in this.
        Unread::MoreNamedSessions => Effect::None,
        // An event can link another session to a commit, and a capture may wait there. What the ledger says was removed,
        // and what is damaged, stays so.
        Unread::Queue => Effect::MayAddOrSupply,
    }
}

/// Whether each session that is linked to a commit of the range has its transcript, for each of its current snapshots.
/// `sessions` describes those of [`linked_sessions`]. A session that is missing there is not checked.
pub fn transcripts(range: &Range, sessions: &[Transcript]) -> Verdict {
    let mut verdict = Verdict::new(Policy::Transcripts);
    let mut whole = Doubts::new(range.unread(), transcripts_effect);
    verdict.leave_open(&Item::new(()), &whole.gaps);
    // The sessions that are linked to a commit whatever was not read.
    let mut certain = BTreeSet::new();
    for commit in &range.commits {
        let own = Doubts::new(commit.unread(), transcripts_effect);
        verdict.leave_open(&Item::of_commit(&commit.id, ()), &own.gaps);
        whole.may_supply.extend(own.may_supply);
        if !own.unsettled {
            certain.extend(commit.linked());
        }
    }
    let sessions = sessions.iter().map(|one| (&one.facts.key, one));
    let sessions: BTreeMap<&SessionKey, &Transcript> = sessions.collect();
    for key in linked_sessions(range) {
        verdict.look_at_one();
        let is_certain = certain.contains(key) && !whole.unsettled;
        match sessions.get(key) {
            Some(one) => judge(&mut verdict, one, is_certain, &whole.may_supply),
            None => verdict.leave_open(&Item::of_session(key, ()), &[Gap::NotHere]),
        }
    }
    verdict
}

/// What is wrong with a session of the range. `is_certain` says that it is one, and `may_supply` what could hold a capture
/// that the ledger does not know.
fn judge(verdict: &mut Verdict, one: &Transcript, is_certain: bool, may_supply: &[Gap]) {
    let facts = &one.facts;
    let this = Item::of_session(&facts.key, ());
    // A record that is not understood can replace or remove any snapshot, or be the capture that is missing. A purge is for
    // good, whatever a newer version recorded.
    let is_purged = matches!(facts.standing, Standing::Purged { .. });
    let is_unsettled = facts.newer_format && !is_purged;
    if is_unsettled {
        verdict.leave_open(&this, &[Gap::NewerFormat]);
    }
    let is_certain = is_certain && !is_unsettled;
    let of_snapshot = |id: &SnapshotId| Item {
        snapshot: Some(id.clone()),
        ..this.clone()
    };
    match &facts.standing {
        Standing::NeverCaptured => {
            verdict.find_wrong(&this, Violation::NeverCaptured, is_certain, may_supply);
        }
        Standing::Purged { .. } => {
            verdict.find_wrong(&this, Violation::Purged, is_certain, &[]);
        }
        // Entries that replace each other leave no snapshot, and no tombstone that would name one.
        Standing::NoSnapshot { scrubbed } if scrubbed.is_empty() => {
            verdict.find_wrong(&this, Violation::Scrubbed, is_certain, &[]);
        }
        Standing::NoSnapshot { scrubbed } => {
            for this in scrubbed.iter().map(of_snapshot) {
                verdict.find_wrong(&this, Violation::Scrubbed, is_certain, &[]);
            }
        }
        Standing::Current(current) => {
            for id in std::iter::once(&current.shown).chain(&current.others) {
                let this = of_snapshot(id);
                let state = one.snapshots.get(id).copied();
                match state.unwrap_or(SnapshotState::NotHere) {
                    SnapshotState::Here => {}
                    SnapshotState::Damaged => {
                        verdict.find_wrong(&this, Violation::Damaged, is_certain, &[]);
                    }
                    SnapshotState::NoRemoteHasIt => {
                        verdict.find_wrong(&this, Violation::NoRemoteHasIt, is_certain, &[]);
                    }
                    SnapshotState::NewerFormat => verdict.leave_open(&this, &[Gap::NewerFormat]),
                    SnapshotState::NotHere => verdict.leave_open(&this, &[Gap::NotHere]),
                    SnapshotState::RemoteNotReached => {
                        verdict.leave_open(&this, &[Gap::RemoteNotReached]);
                    }
                }
            }
        }
    }
}
