//! The refs of sessions on a remote: what they hold before the selection, and step 7 of ARCHITECTURE section 5.5.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::ledger::Ledger;
use register_core::plan::Draft;
use register_core::sync::transport::{Ask, Change, RemoteRef};
use register_core::sync::{
    Held, Item, Left, Push, Selection, Sending, SessionPush, Tree, Visit, Why, session_push,
    sessions_to_visit,
};
use register_host::transport::{End, Transport};

use super::gate::{Basis, Rests};
use super::late::brought;
use super::pushed::Refused;
use super::receive::{Outcome, Run};
use super::sent::{Action, Sent};
use super::stop::Stop;
use super::synced::{Base, Ended, Published, Synced};
use super::there::{Own, There};
use crate::machine::Machine;

/// The most refs in one push. Each takes about one KiB of a command line.
pub(super) const REFS_AT_ONCE: usize = 200;

/// What happens to the ref of a session on the remote.
pub(super) struct Decided {
    session: SessionKey,
    push: Push,
}

impl Decided {
    pub(super) fn push(&self) -> &Push {
        &self.push
    }
}

impl Run<'_> {
    /// Step 7. `next` is the ledger that the remote has now, and `commit` the one that it is in.
    #[allow(clippy::too_many_arguments)] // allow: each is a result of a step before
    pub(super) fn publish_sessions<M: Machine>(
        &self,
        machine: &mut M,
        basis: &Basis,
        base: &Base,
        selection: &Selection,
        next: &Ledger,
        commit: Option<CommitId>,
        mut there: There,
        own: &Own,
        done: &mut Synced,
    ) -> Result<(), Ended> {
        let refs = base.sessions.keys().map(|id| {
            let held = match there.trees.get(id) {
                Some(Tree::Holds(held)) => Some(held.clone()),
                _ => None,
            };
            (id.clone(), held)
        });
        let visits = sessions_to_visit(&Visit {
            ledger: next,
            known: &base.merged,
            selection,
            refs: &refs.collect(),
        });
        let wanted = visits.iter().map(|session| session.id().clone()).collect();
        self.add_sessions(machine, base, &wanted, &mut there)?;
        let mut decided = decide(&visits, base, selection, next, &there, false);
        if decided.iter().any(|one| one.push == Push::LookAgain) {
            // A tree has a snapshot that the ledger does not describe. Either the ledger was read too early, or somebody
            // pushed a transcript without its record.
            let looked = Transport::new(machine, self.layout)
                .look(self.remote, &[Ask::Ref(RemoteRef::ledger())]);
            let seen = looked
                .map_err(|error| Ended::Stop(Published::Unreachable, self.of_transport(error)))?;
            // In a dry run the ledger was not written.
            let expected = if self.asked.is_dry {
                &base.commit
            } else {
                &commit
            };
            if seen.at(&RemoteRef::ledger()) != expected.as_ref() {
                return Err(Ended::Moved);
            }
            for one in decided.iter().filter(|one| one.push == Push::LookAgain) {
                done.notes.push(format!(
                    "the remote had a transcript of {} that no record describes.",
                    one.session.as_str()
                ));
            }
            decided = decide(&visits, base, selection, next, &there, true);
        }
        for one in &decided {
            note(one, done);
        }
        decided.retain(|one| matches!(one.push, Push::Write { .. } | Push::Delete));
        if self.asked.is_dry {
            for one in &decided {
                done.sent.add(sent_by(one, selection));
            }
            return Ok(());
        }
        let mut has_moved = false;
        let rests = Rests::Consent(basis);
        for some in decided.chunks(REFS_AT_ONCE) {
            has_moved |=
                self.push_sessions(machine, rests, some, base, selection, &there, own, done)?;
        }
        match has_moved {
            true => Err(Ended::Moved),
            false => Ok(()),
        }
    }

    /// Changes the refs of some sessions on the remote. True when one of them had moved.
    #[allow(clippy::too_many_arguments)] // allow: each is a result of a step before
    pub(super) fn push_sessions<M: Machine>(
        &self,
        machine: &mut M,
        rests: Rests<'_>,
        decided: &[Decided],
        base: &Base,
        selection: &Selection,
        there: &There,
        own: &Own,
        done: &mut Synced,
    ) -> Result<bool, Ended> {
        let here = Ended::here;
        let mut draft = Draft::sessions(self.now(machine).map_err(here)?);
        let mut with_content = Vec::new();
        for one in decided {
            let Push::Write { snapshots, .. } = &one.push else {
                continue;
            };
            let id = one.session.id();
            let held = match there.trees.get(id) {
                Some(Tree::Holds(held)) => Some(held),
                _ => None,
            };
            let content = snapshots.iter().map(|snapshot| {
                // What the remote holds stays as it is there.
                let place = match held.is_some_and(|held| held.contains(snapshot)) {
                    true => &there.manifests,
                    false => &own.manifests,
                };
                place.get(id)?.kept(snapshot)
            });
            let content: Option<Vec<_>> = content.collect();
            let content = content.ok_or_else(|| here(self.not_made()))?;
            draft
                .add_session(&one.session, content)
                .map_err(|error| here(Stop::for_now(Outcome::Incomplete, error.to_string())))?;
            with_content.push(id.clone());
        }
        let known = base.head.as_ref();
        let made = self.make(machine, &draft, known, &with_content)?.sessions;
        done.made(made.values());
        let mut changes = Vec::new();
        for one in decided {
            let id = one.session.id();
            let old = base.sessions.get(id).cloned();
            let name = RemoteRef::session(id).ok_or_else(|| here(self.not_made()))?;
            let change = match (&one.push, old) {
                (Push::Write { .. }, old) => {
                    let commit = made.get(id).ok_or_else(|| here(self.not_made()))?;
                    Some(Change::write(name.clone(), commit.clone(), old))
                }
                (_, Some(old)) => Change::delete(name.clone(), old),
                (_, None) => None,
            };
            let Some(change) = change else {
                continue;
            };
            changes.push(change);
        }
        if changes.is_empty() {
            return Ok(false);
        }
        let ends = match self.push(machine, &changes, rests) {
            Ok(ends) => ends,
            Err(not_pushed) => {
                return Err(self.after_no_end(machine, known, &changes, not_pushed, done));
            }
        };
        let (mut now, mut taken) = (BTreeMap::new(), Vec::new());
        let (mut has_moved, mut is_unclear) = (false, false);
        let mut refused: Option<(RemoteRef, &Decided)> = None;
        for one in decided {
            let id = one.session.id();
            let Some(name) = RemoteRef::session(id) else {
                continue;
            };
            match ends.ends.get(&name) {
                Some(End::Taken) => {
                    now.insert(id.clone(), made.get(id).cloned());
                    taken.push(name);
                    done.sent.add(sent_by(one, selection));
                }
                Some(End::Moved) => has_moved = true,
                Some(End::Refused) => refused = refused.or(Some((name, one))),
                Some(End::NotKnown) => is_unclear = true,
                None => {}
            }
        }
        let sent = brought(&changes, |name| ends.can_have(name));
        let kept = self.keep_sessions(machine, known, &now, &sent, &taken);
        let kept = kept.map_err(here)?;
        // The next try finds the purge that came between, and deletes what this one sent.
        has_moved |= kept.was_purged;
        if !kept.notes.is_empty() {
            done.notes.extend(kept.notes);
            return Ok(true);
        }
        if let Some((name, one)) = refused {
            let what = match &one.push {
                Push::Delete => "the deletion of the transcripts of",
                _ => "the transcripts of",
            };
            let what = format!("{what} {}", one.session.as_str());
            let refused = Refused {
                name: &name,
                what,
                has_branch_like: false,
            };
            return Err(self.refused(refused, ends));
        }
        if is_unclear {
            return Err(self.no_answer(ends));
        }
        Ok(has_moved)
    }
}

pub(super) fn decide(
    visits: &[SessionKey],
    base: &Base,
    selection: &Selection,
    next: &Ledger,
    there: &There,
    not_moved: bool,
) -> Vec<Decided> {
    let mut selected: BTreeMap<&SessionKey, BTreeSet<SnapshotId>> = BTreeMap::new();
    for one in &selection.snapshots {
        let of_session = selected.entry(&one.session).or_default();
        of_session.insert(one.snapshot.clone());
    }
    let nothing = BTreeSet::new();
    let decide = |session: &SessionKey| Decided {
        session: session.clone(),
        push: session_push(&SessionPush {
            session,
            ledger: next,
            known: &base.merged,
            tree: there.trees.get(session.id()).unwrap_or(&Tree::Absent),
            selected: selected.get(session).unwrap_or(&nothing),
            not_moved,
        }),
    };
    visits.iter().map(decide).collect()
}

/// What the remote gets when it takes the change of a session.
fn sent_by(one: &Decided, selection: &Selection) -> Sent {
    let mut sent = Sent::default();
    match &one.push {
        Push::Write { new, .. } if !new.is_empty() => {
            let of_session = selection.snapshots.iter();
            let of_session = of_session.filter(|sending| sending.session == one.session);
            let is_new = |sending: &&Sending| new.contains(&sending.snapshot);
            sent.transcripts.extend(of_session.filter(is_new).cloned());
        }
        Push::Write { .. } => drop(sent.refs.insert(one.session.clone(), Action::Rewritten)),
        Push::Delete => drop(sent.refs.insert(one.session.clone(), Action::Deleted)),
        Push::Nothing | Push::LookAgain | Push::Leave(_) => {}
    }
    sent
}

/// Says what a person should know about the decision for a session.
fn note(one: &Decided, done: &mut Synced) {
    let session = &one.session;
    match &one.push {
        Push::Write {
            over_invalid: true, ..
        } => done.notes.push(format!(
            "what the remote had as the transcripts of {} was not valid, and is replaced.",
            session.as_str()
        )),
        Push::Leave(left) => {
            let is_of_session = |held: &Held| match &held.what {
                Item::Record(_) => false,
                Item::Session(held) | Item::Snapshot(held, _) | Item::Ref(held) => held == session,
            };
            // Each thing has one item, and nearly always the selection has it already.
            if !done.held.iter().any(is_of_session) {
                done.held.push(Held {
                    what: Item::Ref(session.clone()),
                    why: match left {
                        Left::UnknownFormat => Why::UnknownFormat,
                        Left::NewerTree => Why::NewerTree,
                        Left::InvalidTree => Why::InvalidTree,
                        Left::Conflict => Why::Conflict,
                    },
                });
            }
        }
        _ => {}
    }
}
