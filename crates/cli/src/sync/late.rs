//! What a `sync` finds after its push: a purge that ran in this clone while the remote took a transcript (ARCHITECTURE section
//! 5.6, "the sender asks afterwards").

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::sync::purge::{Kind, Waiting, purged_at};
use register_core::sync::transport::{Change, RemoteRef};

use super::copies::Copies;
use super::leaving::{Leaving, purged_in};
use super::purging::{self, Note};
use super::pushed::NotPushed;
use super::receive::Run;
use super::stop::Stop;
use super::synced::{Ended, Synced};
use crate::machine::Machine;
use crate::place::open;

/// The commits of sessions that these changes bring, of those refs that the remote has or can have by now.
pub(super) fn brought(
    changes: &[Change],
    is_there: impl Fn(&RemoteRef) -> bool,
) -> BTreeMap<SessionId, CommitId> {
    let changes = changes.iter().filter(|change| is_there(change.name()));
    let brought = changes.filter_map(|change| {
        let commit = change.new_value()?.clone();
        Some((change.name().session_id()?, commit))
    });
    brought.collect()
}

impl Run<'_> {
    /// The end of a try whose push of transcripts did not come to an end. The remote can have taken them, so it is asked here
    /// whether one of the sessions was purged meanwhile, as after any other push.
    pub(super) fn after_no_end(
        &self,
        machine: &mut impl Machine,
        known: Option<&CommitId>,
        changes: &[Change],
        not_pushed: NotPushed,
        done: &mut Synced,
    ) -> Ended {
        if !not_pushed.can_be_there {
            return not_pushed.ended;
        }
        let sent = brought(changes, |_| true);
        match self.keep_sessions(machine, known, &BTreeMap::new(), &sent, false) {
            Ok(kept) if kept.notes.is_empty() => not_pushed.ended,
            Ok(kept) => {
                done.notes.extend(kept.notes);
                Ended::Moved
            }
            Err(stop) => Ended::here(stop),
        }
    }

    /// Those of the sessions that were purged since the ledger of this clone was at `known`, where none of them was. The caller
    /// has the lock, and `head` is where the ledger is now.
    pub(super) fn purged_since(
        &self,
        machine: &mut impl Machine,
        known: Option<&CommitId>,
        head: Option<&CommitId>,
        sessions: &[SessionId],
    ) -> Result<BTreeMap<SessionId, SessionKey>, Stop> {
        if head == known {
            return Ok(BTreeMap::new());
        }
        purged_in(machine, self.layout, head, sessions).map_err(|error| self.of_store(error))
    }

    /// Notes that the remote has this commit of a purged session, which a `sync` of this clone sent, and that the removal here is
    /// to be done again. The caller has the lock. The error says why it cannot be noted.
    pub(super) fn note_late(
        &self,
        machine: &mut impl Machine,
        session: &SessionKey,
        commit: &CommitId,
        head: Option<&CommitId>,
    ) -> Result<Leaving, String> {
        let (layout, program) = (self.layout, self.asked.program);
        let of_store = |error| self.of_store(error).problem;
        let note = purging::read(machine, layout, session.id());
        let note = note.map_err(|error| self.of_host(error).problem)?;
        let is_damaged = note == Some(Note::Damaged);
        let earlier = Note::earlier(note, layout, session.id())
            .map_err(|path| format!("{path:?} is of a newer gitregister."))?;
        let stamp = purging::stamp(machine);
        let leaving = match earlier {
            Some(mut note) if note.kind() == Kind::Purge => {
                note.name(session);
                note.sent(self.remote, commit.clone(), stamp);
                Leaving {
                    session: session.clone(),
                    note,
                }
            }
            // The purge had finished with its file.
            earlier => {
                let mut remotes = Vec::new();
                if is_damaged {
                    let overview = open(machine, layout).overview().map_err(of_store)?;
                    let copies = Copies::read(&mut open(machine, layout), &overview.remotes);
                    remotes = copies.may_hold(session, stamp);
                }
                remotes.push(Waiting::new(self.remote, Some(commit.clone()), stamp));
                let mut at = None;
                if let Some(head) = head {
                    let ids = std::slice::from_ref(session.id());
                    let part = open(machine, layout).read_ledger_part(head, &[], ids);
                    at = purged_at(session, &part.map_err(of_store)?.ledger);
                }
                let at = match at {
                    Some(at) => at,
                    None => self.now(machine).map_err(|stop| stop.problem)?,
                };
                Leaving::new(session, at, remotes, earlier)
            }
        };
        leaving.write(machine, layout, program)?;
        Ok(leaving)
    }

    /// What is said when that cannot be noted. The run goes on, and its next try deletes the ref: nobody else would know of it.
    pub(super) fn not_noted(&self, session: &SessionKey, problem: &str) -> String {
        let session = session.as_str();
        format!(
            "{session} was purged here while its transcript was on the way there, and that cannot be noted: {problem} So this run deletes the transcript there again. If it does not come to that, 'purge {session}' of the gitregister that can write the file does."
        )
    }
}

impl Run<'_> {
    /// A scrub can finish while a sender is in flight. If the ledger moved, do not put an earlier tree back under a ref.
    /// Note a possible delivery before releasing the lock and try the remote again, including after a lost answer.
    pub(super) fn scrubbed_since(
        &self,
        machine: &mut impl Machine,
        known: Option<&CommitId>,
        head: Option<&CommitId>,
        sessions: &[SessionId],
        sent: &BTreeMap<SessionId, CommitId>,
    ) -> Result<std::collections::BTreeSet<SessionId>, Stop> {
        let mut changed = std::collections::BTreeSet::new();
        if known == head || sessions.is_empty() {
            return Ok(changed);
        }
        let Some(head) = head else { return Ok(changed) };
        let mut store = open(machine, self.layout);
        let part = store
            .read_ledger_part(head, &[], sessions)
            .map_err(|e| self.of_store(e))?;
        for state in part.ledger.sessions() {
            if state.purged() || state.scrubbed().is_empty() {
                continue;
            }
            let session = state.session();
            let id = session.id();
            changed.insert(id.clone());
            let Some(commit) = sent.get(id) else { continue };
            let here = |problem| Stop::for_now(super::receive::Outcome::Incomplete, problem);
            let note = purging::read(machine, self.layout, id).map_err(|e| self.of_host(e))?;
            let earlier = Note::earlier(note, self.layout, id).map_err(here)?;
            let Some(at) = register_core::sync::scrub::latest(session, &part.ledger) else {
                continue;
            };
            let at = earlier.as_ref().map_or(at, |note| note.at());
            if let Some(mut note) = register_core::sync::purge::Purging::scrub(
                session,
                at,
                vec![],
                earlier,
                Default::default(),
            ) {
                note.sent(self.remote, commit.clone(), purging::stamp(machine));
                purging::write(machine, self.layout, id, &note, self.asked.program)
                    .map_err(here)?;
            }
        }
        Ok(changed)
    }
}
