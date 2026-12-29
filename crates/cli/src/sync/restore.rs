//! `sync --restore`: puts back what a remote lost, as far as this clone knows it (ARCHITECTURE section 5.5). Where somebody made a
//! new start there, it joins the two histories, so that no other clone has to give one up (DECISIONS D78). What it sends was on
//! that remote before, and still nothing goes without a consent that stands now, and nothing that a plain run
//! would hold back: the selection of the core decides here too.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, SessionId};
use register_core::ledger::Ledger;
use register_core::plan::Draft;
use register_core::sync::commits::{Standing, commits_to_ask};
use register_core::sync::receive::Last;
use register_core::sync::transport::{Ask, Change, RemoteRef, Seen};
use register_core::sync::{
    Back, Barred, Input, Level, Tree, Trees, arrived, barred, put_back, select, whole,
};
use register_host::Earlier;
use register_host::transport::End;

use super::gate::{Answer, Basis, Rests};
use super::late::brought;
use super::publish::TRIES;
use super::published;
use super::pushed::Refused;
use super::receive::{Merge, Outcome, Run};
use super::sent::Sent;
use super::sessions::REFS_AT_ONCE;
use super::stop::{Stop, invalid};
use super::synced::{Base, Ended, Published, StandsOn, Synced};
use super::trees::{Read, read};
use super::unfinished::Known;
use crate::machine::Machine;
use crate::place::open;
use crate::words::things;

/// What a person is told when neither the ledger nor a transcript has to go back.
pub(super) const HAS_ALL: &str = "nothing to restore: it has a ledger.";

/// The most sessions that a sentence names.
const MOST_NAMED: usize = 5;

/// The ref of a session that goes back.
struct Lost {
    id: SessionId,
    name: RemoteRef,
    commit: CommitId,
    sent: Sent,
}

/// What a remote has, and what decides which refs of sessions go back to it.
#[derive(Clone, Copy)]
pub(super) struct Remains<'a> {
    pub basis: &'a Basis,
    /// The ledger of this clone, with what the remote has.
    pub merged: &'a Ledger,
    /// The ledger that the remote has now.
    pub ledger: &'a Ledger,
    pub commits: &'a BTreeMap<CommitId, Standing>,
    /// The sessions of which it has a ref.
    pub there: &'a BTreeSet<SessionId>,
}

/// The ledger that goes to a remote.
struct Going {
    /// The commit that was accepted last, and the ledger in it.
    last: CommitId,
    ledger: Ledger,
    /// What somebody else made the ledger of the remote since.
    theirs: Option<(CommitId, Ledger)>,
}

impl Going {
    /// What the remote has when it took it.
    fn both(&self, program: &str) -> Result<Ledger, Ended> {
        match &self.theirs {
            Some((_, theirs)) => both(theirs, &self.ledger, program),
            None => Ok(self.ledger.clone()),
        }
    }

    /// What the remote had before.
    fn there(&self) -> Option<&CommitId> {
        self.theirs.as_ref().map(|(commit, _)| commit)
    }
}

fn both(one: &Ledger, other: &Ledger, program: &str) -> Result<Ledger, Ended> {
    let both = one.merge(other);
    both.map_err(|error| {
        Ended::here(Stop::for_now(
            Outcome::Incomplete,
            error.for_program(program).to_string(),
        ))
    })
}

impl Run<'_> {
    /// Puts the ledger that was accepted last back on a remote that has none, or joins it with what somebody else made the ledger
    /// there since, and with the level `all` puts back the transcripts that the remote had. A dry run gives what the remote would
    /// have then. When the user decides something else meanwhile, or somebody is faster, it starts again from that. The plain run
    /// goes on from here, and puts back what is still missing at its end.
    pub(super) fn restore<M: Machine>(
        &self,
        machine: &mut M,
        done: &mut Synced,
    ) -> Result<Option<Base>, Ended> {
        let mut last = Ended::Moved;
        for _ in 0..TRIES {
            let ended = self.restore_once(machine, done);
            match self.or_moved(machine, ended, done) {
                Err(again @ (Ended::Moved | Ended::NotWhole(_) | Ended::Busy)) => last = again,
                ended => return ended,
            }
        }
        Err(last)
    }

    fn restore_once<M: Machine>(
        &self,
        machine: &mut M,
        done: &mut Synced,
    ) -> Result<Option<Base>, Ended> {
        let here = Ended::here;
        let gate = self.gate(machine).map_err(here)?;
        done.level = gate.level;
        done.place = gate.place;
        let asks = [Ask::Ref(RemoteRef::ledger()), Ask::Heads, Ask::Sessions];
        let left = &mut done.received.merge;
        let looked = self.end_and_look(machine, &asks, left);
        let (known, seen) = looked.map_err(here)?;
        let there = seen.at(&RemoteRef::ledger());
        let last = known.last();
        done.received.outcome = match (&last, there) {
            (Last::Nothing, _) => Outcome::NoLedger,
            (Last::Commit(_) | Last::Unreadable, None) => Outcome::Missing,
            (Last::Commit(_) | Last::Unreadable, Some(_)) => Outcome::Replaced,
        };
        let (continues, theirs) = match (&last, there) {
            (Last::Commit(last), Some(there)) if last != there => {
                self.look_into(machine, &known, last, there)?
            }
            _ => (false, None),
        };
        let back = put_back(&last, there, continues);
        if there.is_some() && matches!(back, Back::Nothing | Back::IsThere) {
            // The end of the run takes this back when a transcript goes.
            done.notes.push(HAS_ALL.to_string());
            return Ok(None);
        }
        let (program, remote) = (self.asked.program, self.remote.as_str());
        let mut basis = match gate.answer {
            Answer::Open(basis) => *basis,
            // The plain run says that its ledger was replaced, and that nothing is shared. Of a setting about signing it would only
            // say the first, with the advice to run this command.
            Answer::NotShared | Answer::Closed(Published::ShareAgain(_) | Published::Unfit, _)
                if there.is_some() =>
            {
                return Ok(None);
            }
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
        let last = match back {
            Back::Nothing | Back::IsThere => {
                done.notes
                    .push("nothing to restore: no ledger was accepted from it before.".to_string());
                return Ok(None);
            }
            Back::Unknown => None,
            Back::Whole(last) | Back::Join { last, .. } => Some(last),
        };
        let ledger = match &last {
            Some(last) => self.accepted(machine, last).map_err(here)?,
            None => None,
        };
        let (Some(last), Some(ledger)) = (last, ledger) else {
            let problem = format!(
                "the ledger that was accepted from it last cannot be read here, so it cannot be restored, and nothing was sent. '{program} sync --accept {remote}' takes the remote as it is, and publishes what is recorded here."
            );
            return Err(here(Stop::for_now(done.received.outcome, problem)));
        };
        let theirs = there.cloned().zip(theirs);
        let going = Going {
            last,
            ledger,
            theirs,
        };
        let own = self.own_ledger(machine).map_err(here)?;
        basis.ledger = own.0;
        done.stands_on = (!self.asked.is_dry).then(|| StandsOn {
            head: basis.ledger.clone(),
            // No ref leads to what the remote has now, so another command can remove it, all the more while a key waits.
            made: going.there().cloned().into_iter().collect(),
        });
        let after = going.both(program)?;
        let merged = both(&own.1, &after, program)?;
        if going.theirs.is_some() {
            // Nobody could read a ledger over the limits, and the one that is there now can be read.
            self.check_size(&merged).map_err(here)?;
        }
        let barred = barred(&going.ledger, &merged, &basis.states);
        if !barred.is_empty() {
            let problem = self.kept_back(&barred);
            return Err(here(Stop::for_now(done.received.outcome, problem)));
        }
        // It is asked at each level: where Git cannot say what is published, nothing goes at all.
        let of = basis.commits.as_ref().unwrap_or(self.remote);
        let heads = match of == self.remote {
            true => seen.heads().to_vec(),
            false => self.heads_of(machine, of)?,
        };
        let asked = commits_to_ask(&merged, &after, &basis.states);
        let found = published::find(machine, self.layout, &asked, (of, &heads), program);
        let found = found.map_err(|problem| here(Stop::for_now(done.received.outcome, problem)))?;
        let is_unsigned = matches!(basis.key, Ok(Some(_))) && {
            let is_signed = open(machine, self.layout).is_signed(&going.last);
            !is_signed.map_err(|error| here(self.of_store(error)))?
        };
        if self.asked.is_dry {
            done.sent.add(of_ledger(&going, &after));
        } else {
            self.push_back(machine, &basis, &known, &seen, &going, &after, done)?;
        }
        if is_unsigned {
            self.say_unsigned(going.theirs.is_some(), done);
        }
        let there = sessions_of(&seen);
        let remains = Remains {
            basis: &basis,
            merged: &merged,
            ledger: &after,
            commits: &found.commits,
            there: &there.keys().cloned().collect(),
        };
        if !self.asked.is_dry {
            // What changed meanwhile stops only this. The ledger is back, and the plain run goes on from it.
            return match self.put_sessions_back(machine, &remains, done) {
                Ok(_) | Err(Ended::Moved | Ended::Busy) => Ok(None),
                // A ref of the store leads to what was to go, so another try finds no more.
                Err(Ended::NotWhole(stop)) => Err(here(stop)),
                Err(stopped) => Err(stopped),
            };
        }
        let mut sessions = there.clone();
        for one in self.lost(machine, &remains).map_err(here)? {
            sessions.insert(one.id, one.commit);
            done.sent.add(one.sent);
        }
        let has_branch_like = seen.has_branch_like(&RemoteRef::ledger());
        done.received.seen = seen;
        let merge = Merge {
            theirs: after.clone(),
            merged: merged.clone(),
            head: basis.ledger.clone(),
            arrived: arrived(&own.1, &merged),
            removed_here: 0,
            kept_older: 0,
            conflicts: Vec::new(),
            notes: Vec::new(),
        };
        done.received.merge = Some(merge);
        Ok(Some(Base {
            commit: going.there().cloned(),
            theirs: after,
            merged,
            head: basis.ledger,
            sessions,
            has_branch_like,
        }))
    }

    /// Fetches what is the ledger of the remote now, checks it as step 3 does, and tells whether it goes on from what was accepted
    /// last. When it does not, it gives that ledger.
    fn look_into<M: Machine>(
        &self,
        machine: &mut M,
        known: &Known,
        last: &CommitId,
        there: &CommitId,
    ) -> Result<(bool, Option<Ledger>), Ended> {
        let lock = self.lock(machine).map_err(Ended::here)?;
        let mut look = || {
            let of_store = |error| Ended::here(self.of_store(error));
            if self.known(machine).map_err(Ended::here)? != *known {
                return Err(Ended::Moved);
            }
            let fetched = self.fetch(machine, known, there, lock);
            if !fetched.map_err(Ended::here)? {
                return Err(Ended::Moved);
            }
            let mut store = open(machine, self.layout);
            let earlier = store.earlier(last, there).map_err(of_store)?;
            if earlier == Earlier::Ancestor {
                return Ok((true, None));
            }
            let read = self.read(&mut store, there, None).map_err(Ended::here)?;
            let ledger = read.map_err(|problem| Ended::here(invalid(problem)))?;
            Ok((false, Some(ledger)))
        };
        let looked = look();
        let _ = machine.unlock(&self.layout.lock());
        looked
    }

    /// Pushes the ledger that goes back: the commit as it was, or one that joins it with what the remote has.
    #[allow(clippy::too_many_arguments)] // allow: each is a result of a step before
    fn push_back<M: Machine>(
        &self,
        machine: &mut M,
        basis: &Basis,
        known: &Known,
        seen: &Seen,
        going: &Going,
        after: &Ledger,
        done: &mut Synced,
    ) -> Result<(), Ended> {
        let commit = match &going.theirs {
            None => going.last.clone(),
            Some((theirs, ledger)) => {
                let at = self.now(machine).map_err(Ended::here)?;
                let last = (going.last.clone(), going.ledger.clone());
                let draft = Draft::join((theirs.clone(), ledger), last, at);
                self.make_ledger(machine, &draft, &basis.key, &mut done.signatures)?
            }
        };
        done.made([&commit]);
        let name = RemoteRef::ledger();
        let change = Change::write(name.clone(), commit.clone(), going.there().cloned());
        let pushed = self.push(machine, &[change], Rests::Restore(basis, known))?;
        match pushed.ends.get(&name) {
            Some(End::Taken) => {}
            Some(End::Moved) => return Err(Ended::Moved),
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
        // This restore does not take the new ledger until its next look.
        if self.lock(machine).is_ok() {
            self.ledger_taken(machine);
            let _ = machine.unlock(&self.layout.lock());
        }
        done.sent.add(of_ledger(going, after));
        done.received.pushed = Some(commit);
        Ok(())
    }

    /// Says that the commit that was accepted last goes back without a signature, though commits are to be signed: by itself, or
    /// below the one that joins it with what the remote has.
    fn say_unsigned(&self, is_joined: bool, done: &mut Synced) {
        let program = self.asked.program;
        done.is_restored_unsigned = true;
        done.notes.push(match is_joined {
            false => format!(
                "the ledger goes back as it was accepted last, and that commit has no signature, though commits are to be signed. '{program} sync' signs what it publishes after it."
            ),
            true => format!(
                "the ledger that was accepted last is joined with the one that is there, and its commit has no signature, though commits are to be signed. '{program} verify --require-signed' names each such commit."
            ),
        });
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
                " It has records of sessions that are not shared now, because they are private here or also worked outside this repository: {}.",
                names.join(", ")
            );
        }
        if barred.unknown > 0 {
            problem += &format!(
                " It has {} of a newer format. Only a newer gitregister can tell whether they concern any of these sessions that are not shared here: {}.",
                things(barred.unknown as u64, "record"),
                barred.possible.join(", ")
            );
        }
        format!(
            "{problem} '{program} allow <session>' permits sharing such a session on a later sync. Or run '{program} sync --accept {remote}': it starts the remote again from what may be shared now, and every other clone then has to accept that start once."
        )
    }

    /// The refs of sessions that the store knows of the remote, that it lacks, and that may go there now.
    fn lost<M: Machine>(&self, machine: &mut M, remains: &Remains<'_>) -> Result<Vec<Lost>, Stop> {
        let basis = remains.basis;
        if basis.level != Level::All {
            return Ok(Vec::new());
        }
        let of_store = |error| self.of_store(error);
        let mut store = open(machine, self.layout);
        let kept = store.remotes().map_err(of_store)?;
        let kept = kept.get(self.remote.as_str()).cloned().unwrap_or_default();
        let gone = kept.sessions.into_iter();
        let gone: Vec<(SessionId, CommitId)> =
            gone.filter(|(id, _)| !remains.there.contains(id)).collect();
        let Read { trees, .. } = read(&mut store, &gone).map_err(of_store)?;
        let held = trees.iter().filter_map(|(id, tree)| match tree {
            Tree::Holds(held) => Some((id.clone(), held.clone())),
            Tree::Absent | Tree::Newer | Tree::Invalid | Tree::Unread => None,
        });
        let selection = select(&Input {
            local: remains.merged,
            remote: remains.ledger,
            level: basis.level,
            states: &basis.states,
            commits: remains.commits,
            here: &held.collect(),
            there: &Trees::new(),
        });
        let whole = whole(&trees, remains.ledger, &selection);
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

    /// Puts back the transcripts that the remote lacks and that may go there now. True when there were any, and then the caller looks
    /// at the remote again. A dry run notes what would go.
    pub(super) fn put_sessions_back<M: Machine>(
        &self,
        machine: &mut M,
        remains: &Remains<'_>,
        done: &mut Synced,
    ) -> Result<bool, Ended> {
        let lost = self.lost(machine, remains).map_err(Ended::here)?;
        if self.asked.is_dry {
            for one in lost {
                done.sent.add(one.sent);
            }
            return Ok(false);
        }
        for some in lost.chunks(REFS_AT_ONCE) {
            self.put_back(machine, remains.basis, some, done)?;
        }
        Ok(!lost.is_empty())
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
        let mut now = BTreeMap::new();
        for one in lost {
            match ends.ends.get(&one.name) {
                Some(End::Taken) => {
                    now.insert(one.id.clone(), Some(one.commit.clone()));
                    done.sent.add(one.sent.clone());
                }
                Some(End::Refused) => refused = refused.or(Some(one)),
                Some(End::NotKnown) | None => is_unclear = true,
                Some(End::Moved) => {}
            }
        }
        // A purge can have come between, as with every other push of a transcript.
        let sent = brought(&changes, |name| ends.can_have(name));
        let kept = self.keep_sessions(
            machine,
            known,
            &now,
            &sent,
            done.signatures.origin != super::synced::Origin::Deletion,
        );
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

/// What the remote gets with a ledger that goes back.
fn of_ledger(going: &Going, after: &Ledger) -> Sent {
    let nothing = Ledger::new();
    let there = going.theirs.as_ref().map_or(&nothing, |(_, there)| there);
    let paths = after.records_under("").map(|(path, _)| path);
    let paths = paths.filter(|path| there.get(path).is_none());
    Sent::of_records(paths.map(str::to_string), arrived(there, after))
}

fn sessions_of(seen: &Seen) -> BTreeMap<SessionId, CommitId> {
    let refs = seen.refs().iter();
    refs.filter_map(|(name, id)| Some((name.session_id()?, id.clone())))
        .collect()
}
