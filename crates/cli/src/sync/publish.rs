//! The sending half of `sync`, steps 5 to 7 of ARCHITECTURE section 5.5, around the receiving half: what the remote lacks and
//! may have is selected, the ledger is pushed, and after it the transcripts.
//!
//! What to send, what to hold back and what to do with each ref is decided in the core. Nothing is pushed without a look at
//! the consent just before it ([`Run::still_open`]).

use std::collections::BTreeSet;

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionId};
use register_core::ledger::Ledger;
use register_core::plan::Draft;
use register_core::sync::commits::commits_to_ask;
use register_core::sync::transport::{Ask, Change, RemoteRef};
use register_core::sync::{Input, Selection, after, arrived, select};
use register_host::Layout;
use register_host::transport::{End, Transport};

use super::gate::{Answer, Basis, Gate, Rests};
use super::published;
use super::pushed::Refused;
use super::receive::{Asked, Outcome, Received, Run, receive};
use super::restore::{HAS_ALL, Remains};
use super::sent::Sent;
use super::state::{Files, Name};
use super::stop::Stop;
use super::synced::{Asking, Base, Ended, Published, Signatures, Synced, Wish};
use crate::advice;
use crate::machine::Machine;
use crate::place::open;

/// How often steps 1 to 6 run for a remote that moves meanwhile.
pub(super) const TRIES: usize = 5;

/// Synchronises with one remote, as far as sharing goes. The store is there. What went wrong is in the answer, so that the
/// other remotes go on. `signatures` is what the key answered for this remote before.
pub fn publish(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
    signatures: Signatures,
    released: BTreeSet<SessionId>,
    asking: &Asking<'_>,
) -> Synced {
    let mut done = Synced {
        signatures,
        released,
        ..Synced::new(remote)
    };
    let files = match Files::find(machine, layout, remote) {
        Ok(files) => files,
        Err(error) => {
            let problem = advice::of_host(&error, asking.program);
            let stop = Stop::for_now(Outcome::Incomplete, problem);
            done.stop(Published::NotTried, stop);
            return done;
        }
    };
    let asked = Asked {
        accept: false,
        with_heads: false,
        with_sessions: true,
        is_dry: asking.is_dry,
        limits: asking.limits,
        program: asking.program,
        before: asking.before,
    };
    let run = Run {
        layout,
        remote,
        files,
        asked: &asked,
    };
    let ended = run.tries(machine, asking.wish, &mut done);
    if !done.sent.transcripts.is_empty() {
        // One that the remote had lost goes like any other when this clone captured it.
        done.notes.retain(|note| note != HAS_ALL);
    }
    let stop = match ended {
        Ok(published) => {
            done.published = published;
            // The marker is over with a run that finished, whatever it is of (ARCHITECTURE section 4.5), and so is what another
            // run of this clone remembered while this one was at work.
            let is_open = done.is_done() && !asking.is_dry;
            let ended = match is_open && run.files.of_other().is_none() {
                true => {
                    let removed = run.files.remove(machine, Name::Pushed);
                    let removed = removed.map_err(|error| run.of_host(error));
                    removed.and_then(|_| run.forget_error(machine))
                }
                false => Ok(()),
            };
            match ended {
                Ok(()) => return done,
                Err(stop) => (published, stop),
            }
        }
        Err(stop) => stop,
    };
    let (published, stop) = stop;
    if !asking.is_dry {
        run.remember(machine, &stop);
    }
    done.stop(published, stop);
    done
}

impl Run<'_> {
    /// Runs the steps until nothing is left to do or something stops them.
    fn tries<M: Machine>(
        &self,
        machine: &mut M,
        wish: Wish,
        done: &mut Synced,
    ) -> Result<Published, (Published, Stop)> {
        let ended = |ended| match ended {
            Ended::Stop(published, stop) => (published, stop),
            Ended::Busy => (Published::NotTried, Stop::busy()),
            Ended::Moved => (Published::KeptMoving, self.kept_moving()),
            Ended::NotWhole(stop) => (Published::NotTried, stop),
        };
        if !self.asked.is_dry && self.files.of_other().is_none() {
            // A person runs this, so what was refused before is tried again.
            let link = self.files.link(machine);
            if link.is_ok_and(|link| link.is_none()) {
                self.forget_error(machine)
                    .map_err(|stop| ended(Ended::here(stop)))?;
            }
        }
        let mut restored = None;
        if wish == Wish::Restore {
            restored = self.restore(machine, done).map_err(ended)?;
        }
        let mut last = Ended::Moved;
        while done.tries < TRIES {
            done.tries = done.tries.saturating_add(1);
            let accept = wish == Wish::Accept && done.tries == 1;
            let now = match wish {
                Wish::Accept if !accept => Wish::Plain,
                wish => wish,
            };
            let ended = self.once(machine, now, restored.take(), done);
            match self.or_moved(machine, ended, done) {
                Ok(published) => {
                    if accept && done.is_done() && !done.received.is_accepted {
                        done.notes.push(
                            "nothing to accept: its history goes on from what was accepted before."
                                .to_string(),
                        );
                    }
                    return Ok(published);
                }
                Err(Ended::Stop(published, stop)) => return Err((published, stop)),
                Err(again) => last = again,
            }
        }
        Err(ended(last))
    }

    pub(super) fn kept_moving(&self) -> Stop {
        Stop::for_now(
            Outcome::Incomplete,
            format!(
                "others changed it at each of {TRIES} tries, so not everything was sent. Run '{} sync {}' again.",
                self.asked.program,
                self.remote.as_str()
            ),
        )
    }

    /// One run of the steps. `restored` is what a dry run takes for what the remote has.
    fn once<M: Machine>(
        &self,
        machine: &mut M,
        wish: Wish,
        restored: Option<Base>,
        done: &mut Synced,
    ) -> Result<Published, Ended> {
        done.held.clear();
        let Gate {
            level,
            place,
            answer,
        } = self.gate(machine).map_err(Ended::here)?;
        done.level = level;
        done.place = place;
        done.commits = match &answer {
            Answer::Open(basis) => basis.commits.clone(),
            Answer::NotShared | Answer::Closed(..) => None,
        };
        done.commits.take_if(|commits| commits == self.remote);
        let base = match restored {
            Some(base) => base,
            None => {
                let is_open = matches!(answer, Answer::Open(_));
                let asked = Asked {
                    accept: wish == Wish::Accept,
                    with_heads: is_open && done.commits.is_none(),
                    with_sessions: true,
                    ..*self.asked
                };
                let received = receive(machine, self.layout, self.remote, &asked);
                let is_done = received.is_done();
                done.received = done.received.clone().then(received);
                if !is_done {
                    return Ok(Published::NotTried);
                }
                self.base(machine, &done.received).map_err(Ended::here)?
            }
        };
        self.stand(&base, done);
        let basis = match answer {
            Answer::Open(basis) => Basis {
                ledger: base.head.clone(),
                ..*basis
            },
            Answer::NotShared => return Ok(Published::NotShared),
            Answer::Closed(published, problem) => {
                let stop = Stop::for_now(done.received.outcome, problem);
                return Err(Ended::Stop(published, stop));
            }
        };
        let heads = match &done.commits {
            None => done.received.seen.heads().to_vec(),
            Some(commits) => self.heads_of(machine, commits)?,
        };
        self.publish(machine, wish, &basis, &heads, base, done)
    }

    /// What the remote and this clone have after a step 4 that finished.
    pub(super) fn base(
        &self,
        machine: &mut impl Machine,
        received: &Received,
    ) -> Result<Base, Stop> {
        let seen = &received.seen;
        let sessions = seen.refs().iter();
        let sessions = sessions.filter_map(|(name, id)| Some((name.session_id()?, id.clone())));
        let (theirs, merged, head) = match &received.merge {
            Some(merge) if received.outcome != Outcome::NoLedger => (
                merge.theirs.clone(),
                merge.merged.clone(),
                merge.head.clone(),
            ),
            // What was merged then is what an earlier run had left, and the ledger can have moved since.
            _ => {
                let (head, own) = self.own_ledger(machine)?;
                (Ledger::new(), own, head)
            }
        };
        Ok(Base {
            commit: received.ledger().cloned(),
            theirs,
            merged,
            head,
            sessions: sessions.collect(),
            has_branch_like: seen.has_branch_like(&RemoteRef::ledger()),
        })
    }

    /// The ledger of this clone, and the commit that it is in.
    pub(super) fn own_ledger(
        &self,
        machine: &mut impl Machine,
    ) -> Result<(Option<CommitId>, Ledger), Stop> {
        let mut store = open(machine, self.layout);
        let head = store.ledger_head().map_err(|error| self.of_store(error))?;
        let ledger = match &head {
            Some(head) => store.read_ledger(head),
            None => Ok(Ledger::new()),
        };
        let ledger = ledger.map_err(|error| self.of_store(error))?;
        Ok((head, self.with_left(machine, ledger)?))
    }

    /// The heads of the remote that says which commits are published.
    pub(super) fn heads_of(
        &self,
        machine: &mut impl Machine,
        commits: &RemoteName,
    ) -> Result<Vec<CommitId>, Ended> {
        let looked = Transport::new(machine, self.layout).look(commits, &[Ask::Heads]);
        let seen = looked.map_err(|error| {
            let stop = Run {
                remote: commits,
                files: self.files.clone(),
                ..*self
            }
            .of_transport(error);
            let published = match stop.outcome {
                Outcome::Unfit => Published::Unfit,
                Outcome::Unreachable => Published::Unreachable,
                _ => Published::NotTried,
            };
            let problem = format!(
                "the branches of '{}' say which commits are published, and they could not be read, so what waits for that did not go. {}",
                commits.as_str(),
                stop.problem
            );
            Ended::Stop(
                published,
                Stop {
                    problem,
                    reason: None,
                    ..stop
                },
            )
        })?;
        Ok(seen.heads().to_vec())
    }

    /// Steps 5 to 7, and the end of a `--restore`.
    fn publish<M: Machine>(
        &self,
        machine: &mut M,
        wish: Wish,
        basis: &Basis,
        heads: &[CommitId],
        base: Base,
        done: &mut Synced,
    ) -> Result<Published, Ended> {
        let here = Ended::here;
        let Asked {
            program, is_dry, ..
        } = *self.asked;
        let (level, states) = (basis.level, &basis.states);
        let asked = commits_to_ask(&base.merged, &base.theirs, states);
        let of = basis.commits.as_ref().unwrap_or(self.remote);
        let found = published::find(machine, self.layout, &asked, (of, heads), program);
        let found = found.map_err(|problem| here(Stop::for_now(Outcome::Incomplete, problem)))?;
        done.heads_not_here = found.heads_not_here;
        done.is_shallow = found.is_shallow;

        let there = self.look_at_sessions(machine, level, &base, &done.released)?;
        let own = self
            .own_sessions(machine, level, &base, &there)
            .map_err(here)?;
        let mut selection = select(&Input {
            local: &base.merged,
            remote: &base.theirs,
            level,
            states,
            commits: &found.commits,
            here: &own.used,
            there: &there.trees,
        });
        there.hold_unread(&mut selection);
        let next = after(&base.theirs, &base.merged, &selection).map_err(|error| {
            let stop = Stop::for_now(
                Outcome::Incomplete,
                format!("{error}. Run '{program} verify'."),
            );
            here(stop)
        })?;
        done.held.clone_from(&selection.held);
        // The names are only shown. What is held back is decided, so a Git that does not give them stops nothing.
        let named = found.away.branches(machine, &selection.elsewhere, program);
        done.elsewhere = named.unwrap_or_default();

        let mut current = base.commit.clone();
        if !selection.records.is_empty() {
            let paths = selection
                .records
                .iter()
                .map(|path| path.as_str().to_string());
            let sent = Sent::of_records(paths, arrived(&base.theirs, &next));
            if is_dry {
                done.sent.add(sent);
            } else {
                let rests = Rests::Consent(basis);
                let commit =
                    self.publish_ledger(machine, rests, &base, &selection, &next, sent, done)?;
                current = Some(commit);
            }
        }
        self.publish_sessions(
            machine, basis, &base, &selection, &next, current, &there, &own, done,
        )?;
        if wish == Wish::Restore {
            let mut there: BTreeSet<SessionId> = base.sessions.keys().cloned().collect();
            let sent = done.sent.transcripts.iter();
            there.extend(sent.map(|one| one.session.id().clone()));
            let remote = Remains {
                basis,
                merged: &base.merged,
                ledger: &next,
                commits: &found.commits,
                there: &there,
            };
            // The run before can have been cut between the ledger and these, or somebody else put the ledger back alone.
            if self.put_sessions_back(machine, &remote, done)? {
                return Err(Ended::Moved);
            }
        }
        Ok(match (done.sent.is_empty(), is_dry) {
            (true, _) => Published::NothingToSend,
            (false, true) => Published::NotSent,
            (false, false) => Published::Done,
        })
    }

    /// Step 6. Gives the commit that the remote has now.
    #[allow(clippy::too_many_arguments)] // allow: each is a result of a step before
    pub(super) fn publish_ledger<M: Machine>(
        &self,
        machine: &mut M,
        rests: Rests<'_>,
        base: &Base,
        selection: &Selection,
        next: &Ledger,
        sent: Sent,
        done: &mut Synced,
    ) -> Result<CommitId, Ended> {
        let here = Ended::here;
        let records = selection.records.iter();
        let records = records.filter_map(|path| base.merged.get(path.as_str())?.known().cloned());
        let at = self.now(machine).map_err(here)?;
        // No content of a session is in it.
        let draft = Draft::ledger(base.commit.clone(), at, records);
        let commit = self.make_ledger(machine, &draft, rests.key(), &mut done.signatures)?;
        done.made([&commit]);
        let name = RemoteRef::ledger();
        let change = Change::write(name.clone(), commit.clone(), base.commit.clone());
        let pushed = self.push(machine, &[change], rests)?;
        match pushed.ends.get(&name) {
            Some(End::Taken) => {}
            Some(End::Moved) => return Err(Ended::Moved),
            Some(End::NotKnown) | None => return Err(self.no_answer(pushed)),
            Some(End::Refused) => {
                let refused = Refused {
                    name: &name,
                    what: "its ledger".to_string(),
                    has_branch_like: base.has_branch_like,
                };
                return Err(self.refused(refused, pushed));
            }
        }
        done.sent.add(sent);
        done.received.pushed = Some(commit.clone());
        let taken = self.take_pushed(machine, base.commit.as_ref(), &commit, next.clone());
        taken.map_err(here)?;
        Ok(commit)
    }
}
