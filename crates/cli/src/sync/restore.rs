//! `sync --restore`: puts back what a remote lost, as far as this clone knows it (ARCHITECTURE section 5.5, step 3). What it
//! sends was on that remote before, and still nothing goes without a consent that stands now, and nothing that a plain run
//! would hold back: the selection of the core decides here too.

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId};
use register_core::ledger::Ledger;
use register_core::sync::commits::commits_to_ask;
use register_core::sync::receive::Last;
use register_core::sync::transport::{Ask, Change, RemoteRef, Seen};
use register_core::sync::{
    Arrived, Barred, Input, Level, Tree, Trees, arrived, barred, select, whole,
};
use register_host::transport::{End, Transport};

use super::gate::{Answer, Basis, Rests};
use super::late::brought;
use super::publish::TRIES;
use super::published::{self, Standings};
use super::pushed::Refused;
use super::receive::{Merge, Outcome, Run};
use super::sent::Sent;
use super::sessions::REFS_AT_ONCE;
use super::stop::Stop;
use super::synced::{Base, Ended, Published, Synced};
use super::trees::{Read, read};
use crate::machine::Machine;
use crate::place::open;
use crate::words::things;

/// The most sessions that a sentence names.
const MOST_NAMED: usize = 5;

/// The ref of a session that goes back.
struct Lost {
    id: SessionId,
    name: RemoteRef,
    commit: CommitId,
    sent: Sent,
}

impl Run<'_> {
    /// Publishes the ledger that was accepted last to a remote that has none, and with the level `all` the transcripts that
    /// it had. A dry run gives what the remote would have then. When the user decides something else meanwhile, it starts
    /// again from that.
    pub(super) fn restore<M: Machine>(
        &self,
        machine: &mut M,
        done: &mut Synced,
    ) -> Result<Option<Base>, Ended> {
        let mut back = None;
        let mut last = Ended::Moved;
        for _ in 0..TRIES {
            match self.restore_once(machine, &mut back, done) {
                Err(again @ (Ended::Moved | Ended::Busy)) => last = again,
                ended => return ended,
            }
        }
        Err(last)
    }

    /// One try of it. `back` is the ledger that a try before put back.
    fn restore_once<M: Machine>(
        &self,
        machine: &mut M,
        back: &mut Option<CommitId>,
        done: &mut Synced,
    ) -> Result<Option<Base>, Ended> {
        let here = Ended::here;
        let gate = self.gate(machine).map_err(here)?;
        done.level = gate.level;
        done.place = gate.place;
        let asks = [Ask::Ref(RemoteRef::ledger()), Ask::Heads, Ask::Sessions];
        let looked = Transport::new(machine, self.layout).look(self.remote, &asks);
        let seen = looked.map_err(|error| here(self.of_transport(error)))?;
        let there = seen.at(&RemoteRef::ledger());
        if back.is_none() && there.is_some() {
            done.notes
                .push("nothing to restore: it has a ledger.".to_string());
            return Ok(None);
        }
        // Somebody went on from the ledger that is back. The plain run takes it from there.
        if back.is_some() && there != back.as_ref() {
            return Ok(None);
        }
        let last = self.last_known(machine).map_err(here)?;
        done.received.outcome = match last {
            Last::Nothing => Outcome::NoLedger,
            Last::Commit(_) | Last::Unreadable => Outcome::Missing,
        };
        let (program, remote) = (self.asked.program, self.remote.as_str());
        let mut basis = match gate.answer {
            Answer::Open(basis) => *basis,
            // The plain run says why nothing more goes.
            _ if back.is_some() => return Ok(None),
            Answer::Closed(published, problem) => {
                let stop = Stop::for_now(done.received.outcome, problem);
                return Err(Ended::Stop(published, stop));
            }
            Answer::NotShared => {
                let problem = format!(
                    "nothing is shared with it, so nothing was restored. '{program} share {remote} <level>' agrees to share, then run '{program} sync --restore {remote}' again."
                );
                let stop = Stop::for_now(done.received.outcome, problem);
                return Err(Ended::Stop(Published::NotShared, stop));
            }
        };
        if last == Last::Nothing {
            if back.is_none() {
                done.notes
                    .push("nothing to restore: no ledger was accepted from it before.".to_string());
            }
            return Ok(None);
        }
        let Some((commit, ledger)) = self.last_accepted(machine).map_err(here)? else {
            // The note about it, or the commit, can have been lost since the ledger went back. The plain run goes on from there.
            if back.is_some() {
                return Ok(None);
            }
            let problem = format!(
                "the ledger that was accepted from it last cannot be read here, so it cannot be restored, and nothing was sent. '{program} sync --accept {remote}' takes the remote as it is, and publishes what is recorded here."
            );
            return Err(here(Stop::for_now(Outcome::Missing, problem)));
        };
        let own = self.own_ledger(machine).map_err(here)?;
        basis.ledger = own.0;
        let merged = own.1.merge(&ledger);
        let merged =
            merged.map_err(|error| here(Stop::for_now(Outcome::Incomplete, error.to_string())))?;
        let barred = barred(&ledger, &merged, &basis.states);
        if back.is_none() && !barred.is_empty() {
            let problem = self.kept_back(&barred);
            return Err(here(Stop::for_now(Outcome::Missing, problem)));
        }
        // It is asked at each level: where Git cannot say what is published, nothing goes at all.
        let heads = match basis
            .commits
            .as_ref()
            .filter(|commits| *commits != self.remote)
        {
            Some(commits) => self.heads_of(machine, commits)?,
            None => seen.heads().to_vec(),
        };
        let asked = commits_to_ask(&merged, &ledger, &basis.states);
        let found = published::find(machine, self.layout, &asked, &heads, program);
        let found = found.map_err(|problem| here(Stop::for_now(done.received.outcome, problem)))?;
        let lost = self
            .lost(machine, &basis, &ledger, &merged, &found, &seen)
            .map_err(here)?;
        let sent = Sent::of_records(
            ledger.records_under("").map(|(path, _)| path.to_string()),
            arrived(&Ledger::new(), &ledger),
        );
        let is_unsigned = matches!(basis.key, Ok(Some(_))) && {
            let mut store = open(machine, self.layout);
            let is_signed = store.is_signed(&commit);
            !is_signed.map_err(|error| here(self.of_store(error)))?
        };
        if self.asked.is_dry {
            done.sent.add(sent);
            self.say_unsigned(is_unsigned, done);
            let mut sessions = sessions_of(&seen);
            for one in lost {
                sessions.insert(one.id, one.commit);
                done.sent.add(one.sent);
            }
            let has_branch_like = seen.has_branch_like(&RemoteRef::ledger());
            done.received.seen = seen;
            done.received.merge = Some(Merge {
                theirs: ledger.clone(),
                merged: merged.clone(),
                head: basis.ledger.clone(),
                arrived: Arrived::default(),
                removed_here: 0,
                kept_older: 0,
                conflicts: Vec::new(),
                notes: Vec::new(),
            });
            return Ok(Some(Base {
                commit: Some(commit),
                theirs: ledger,
                merged,
                head: basis.ledger,
                sessions,
                has_branch_like,
            }));
        }
        if back.is_none() {
            let name = RemoteRef::ledger();
            let change = Change::write(name.clone(), commit.clone(), None);
            let pushed = self.push(machine, &[change], Rests::Consent(&basis))?;
            match pushed.ends.get(&name) {
                Some(End::Taken) => {
                    done.sent.add(sent);
                    self.say_unsigned(is_unsigned, done);
                    done.received.pushed = Some(commit.clone());
                    *back = Some(commit);
                    self.is_taken(machine, &[name]).map_err(here)?;
                }
                // Somebody was faster, and the plain run takes it from there.
                Some(End::Moved) => return Ok(None),
                Some(End::NotKnown) | None => return Err(self.no_answer(pushed)),
                Some(End::Refused) => {
                    let refused = Refused {
                        name: &name,
                        what: "its ledger".to_string(),
                        has_branch_like: seen.has_branch_like(&name),
                    };
                    return Err(self.refused(refused, pushed));
                }
            }
        }
        for some in lost.chunks(REFS_AT_ONCE) {
            self.put_back(machine, &basis, some, done)?;
        }
        Ok(None)
    }

    /// Says that the ledger goes back as it was, when its commit has no signature and commits are to be signed.
    fn say_unsigned(&self, is_unsigned: bool, done: &mut Synced) {
        if is_unsigned {
            done.is_restored_unsigned = true;
            done.notes.push(format!(
                "the ledger goes back as it was accepted last, and that commit has no signature, though commits are to be signed. '{} sync' signs what it publishes after it.",
                self.asked.program
            ));
        }
    }

    /// Why the ledger stays here, and what the user can do.
    fn kept_back(&self, barred: &Barred) -> String {
        let (program, remote) = (self.asked.program, self.remote.as_str());
        let mut names: Vec<String> = barred
            .sessions
            .iter()
            .take(MOST_NAMED)
            .map(|one| one.as_str().to_string())
            .collect();
        let more = barred.sessions.len().saturating_sub(MOST_NAMED);
        if more > 0 {
            names.push(format!("{more} more"));
        }
        let mut problem = "the ledger that was accepted from it goes back whole or not at all, so nothing was sent.".to_string();
        if !names.is_empty() {
            problem += &format!(
                " It has records of sessions that are not shared now, because you keep them private or because they worked outside this repository too: {}.",
                names.join(", ")
            );
        }
        if barred.unknown > 0 {
            problem += &format!(
                " It has {} of a newer format, which can be about a session that is not shared: a newer gitregister can tell.",
                things(barred.unknown as u64, "record")
            );
        }
        format!(
            "{problem} '{program} allow <session>' shares such a session. Or run '{program} sync --accept {remote}': it starts the remote again from what may be shared now, and every other clone then has to accept that start once."
        )
    }

    /// The refs of sessions that the store knows of the remote, that it lacks, and that may go there now.
    fn lost<M: Machine>(
        &self,
        machine: &mut M,
        basis: &Basis,
        ledger: &Ledger,
        merged: &Ledger,
        found: &Standings,
        seen: &Seen,
    ) -> Result<Vec<Lost>, Stop> {
        if basis.level != Level::All {
            return Ok(Vec::new());
        }
        let of_store = |error| self.of_store(error);
        let mut store = open(machine, self.layout);
        let kept = store.remotes().map_err(of_store)?;
        let kept = kept.get(self.remote.as_str()).cloned().unwrap_or_default();
        let there = sessions_of(seen);
        let gone = kept.sessions.into_iter();
        let gone: Vec<(SessionId, CommitId)> =
            gone.filter(|(id, _)| !there.contains_key(id)).collect();
        let Read { trees, .. } = read(&mut store, &gone).map_err(of_store)?;
        let held = trees.iter().filter_map(|(id, tree)| match tree {
            Tree::Holds(held) => Some((id.clone(), held.clone())),
            Tree::Absent | Tree::Newer | Tree::Invalid => None,
        });
        let selection = select(&Input {
            local: merged,
            remote: ledger,
            level: basis.level,
            states: &basis.states,
            commits: &found.commits,
            here: &held.collect(),
            there: &Trees::new(),
        });
        let whole = whole(&trees, &selection);
        let gone = gone.into_iter().filter(|(id, _)| whole.contains(id));
        let lost = gone.filter_map(|(id, commit)| {
            let of_session = selection.snapshots.iter();
            let of_session = of_session.filter(|one| *one.session.id() == id);
            Some(Lost {
                name: RemoteRef::session(&id)?,
                sent: Sent::of_transcripts(of_session.cloned()),
                id,
                commit,
            })
        });
        Ok(lost.collect())
    }

    /// Pushes refs of sessions as they were. One that somebody made meanwhile is left to the plain run.
    fn put_back<M: Machine>(
        &self,
        machine: &mut M,
        basis: &Basis,
        lost: &[Lost],
        done: &mut Synced,
    ) -> Result<(), Ended> {
        let changes: Vec<Change> = lost
            .iter()
            .map(|one| Change::write(one.name.clone(), one.commit.clone(), None))
            .collect();
        let known = basis.ledger.as_ref();
        let ends = match self.push(machine, &changes, Rests::Consent(basis)) {
            Ok(ends) => ends,
            Err(not_pushed) => {
                return Err(self.after_no_end(machine, known, &changes, not_pushed, done));
            }
        };
        let mut refused = None;
        let mut is_unclear = false;
        let (mut now, mut taken) = (BTreeMap::new(), Vec::new());
        for one in lost {
            match ends.ends.get(&one.name) {
                Some(End::Taken) => {
                    now.insert(one.id.clone(), Some(one.commit.clone()));
                    taken.push(one.name.clone());
                    done.sent.add(one.sent.clone());
                }
                Some(End::Refused) => refused = refused.or(Some(one)),
                Some(End::NotKnown) | None => is_unclear = true,
                Some(End::Moved) => {}
            }
        }
        // A purge can have come between, as with every other push of a transcript.
        let sent = brought(&changes, |name| ends.can_have(name));
        let kept = self.keep_sessions(machine, known, &now, &sent, &taken);
        let kept = kept.map_err(Ended::here)?;
        if !kept.notes.is_empty() {
            done.notes.extend(kept.notes);
            return Err(Ended::Moved);
        }
        let was_purged = kept.was_purged;
        match refused {
            Some(one) => {
                let refused = Refused {
                    name: &one.name,
                    what: format!("the transcripts of session {}", one.id.as_str()),
                    has_branch_like: false,
                };
                Err(self.refused(refused, ends))
            }
            None if is_unclear => Err(self.no_answer(ends)),
            None if was_purged => Err(Ended::Moved),
            None => Ok(()),
        }
    }
}

fn sessions_of(seen: &Seen) -> BTreeMap<SessionId, CommitId> {
    let refs = seen.refs().iter();
    refs.filter_map(|(name, id)| Some((name.session_id()?, id.clone())))
        .collect()
}
