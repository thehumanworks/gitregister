//! The selection for one scrubbed session. A deletion ordered here does not need consent. Every addition uses the
//! very same consent checks, at selection and again before the push, as a regular sync.

use super::{Came, May, unfinished};
use crate::machine::Machine;
use crate::place::open;
use crate::sync::gate::{Answer, Basis, Ordered, Rests};
use crate::sync::published;
use crate::sync::receive::{Outcome, Run};
use crate::sync::sent::Sent;
use crate::sync::sessions::decide;
use crate::sync::stop::Stop;
use crate::sync::synced::{Base, Ended, Published, Synced};
use crate::sync::there::{Own, There};
use register_core::ids::SessionKey;
use register_core::sync::commits::commits_to_ask;
use register_core::sync::{
    Input, Push, Selection, after, arrived,
    purge::{self, Ending},
    scrub,
};
use std::collections::BTreeSet;

impl Run<'_> {
    /// A look without consent can still find a scrub finished. Fetch sends nothing, and does not ask for a transcript.
    fn scrub_over(
        &self,
        machine: &mut impl Machine,
        session: &SessionKey,
        base: &Base,
        may: May,
    ) -> Result<bool, Ended> {
        if !purge::selection(session, &base.merged, &base.theirs)
            .records
            .is_empty()
        {
            return Ok(false);
        }
        let id = session.id();
        let Some(commit) = base.sessions.get(id) else {
            return Ok(true);
        };
        let of_store = |e| Ended::here(self.of_store(e));
        let mut store = open(machine, self.layout);
        let refs = store.remotes().map_err(of_store)?;
        let kept = refs
            .get(self.remote.as_str())
            .and_then(|one| one.sessions.get(id));
        let Some(state) = base.merged.session(session) else {
            return Ok(false);
        };
        if kept != Some(commit) {
            return match may {
                May::Look => Ok(false),
                _ => self.check_scrubbed(machine, base, &state, commit),
            };
        }
        let tree = store.read_session_at(session, commit).map_err(of_store)?;
        Ok(!tree
            .snapshots()
            .iter()
            .any(|id| state.scrubbed().contains(*id)))
    }

    fn replacements(
        &self,
        machine: &mut impl Machine,
        session: &SessionKey,
        base: &Base,
        basis: &Basis,
    ) -> Result<(Selection, Own), Ended> {
        let of = basis.commits.as_ref().unwrap_or(self.remote);
        let heads = self.heads_of(machine, of)?;
        let asked = commits_to_ask(&base.merged, &base.theirs, &basis.states);
        let found = published::find(
            machine,
            self.layout,
            &asked,
            (of, &heads),
            self.asked.program,
        )
        .map_err(|problem| Ended::here(Stop::for_now(Outcome::Incomplete, problem)))?;
        let there = There::default();
        let own = self
            .own_sessions(machine, basis.level, base, &there)
            .map_err(Ended::here)?;
        let input = Input {
            local: &base.merged,
            remote: &base.theirs,
            level: basis.level,
            states: &basis.states,
            commits: &found.commits,
            here: &own.used,
            there: &there.trees,
        };
        Ok((scrub::selection(session, &input), own))
    }

    /// Add only permitted replacements to the ledger, then fetch the one ref, remove the scrubbed snapshots and
    /// add only the selected ones. A failed signature prevents additions, but the old content still goes (D57).
    pub(super) fn rewrite(
        &self,
        machine: &mut impl Machine,
        session: &SessionKey,
        base: &Base,
        (may, ordered): (May, Option<&Ordered>),
        done: &mut Synced,
    ) -> Result<Came, Ended> {
        let gate = if may == May::Look {
            None
        } else {
            Some(self.consent(machine).map_err(Ended::here)?)
        };
        let basis = match gate.map(|gate| gate.answer) {
            Some(Answer::Open(mut basis)) => {
                if basis.ledger != base.head {
                    return Err(Ended::Moved);
                }
                basis.ledger.clone_from(&base.head);
                Some(basis)
            }
            _ => None,
        };
        let (rests, mut selection, own) = match (basis.as_deref(), ordered) {
            (Some(basis), _) => {
                let (selection, own) = self.replacements(machine, session, base, basis)?;
                (Rests::Consent(basis), selection, own)
            }
            (None, Some(ordered)) => (
                Rests::Removal(ordered),
                purge::selection(session, &base.merged, &base.theirs),
                Own::default(),
            ),
            (None, None) => {
                return Ok(if self.scrub_over(machine, session, base, may)? {
                    Came::Over(Ending::Done, base.commit.clone())
                } else {
                    Came::Held
                });
            }
        };
        let next = after(&base.theirs, &base.merged, &selection).map_err(|error| {
            Ended::here(Stop::for_now(
                Outcome::Incomplete,
                format!("{error}. Run '{} verify'.", self.asked.program),
            ))
        })?;
        let mut copy = Ok(base.commit.clone());
        if !selection.records.is_empty() {
            let paths = selection
                .records
                .iter()
                .map(|path| path.as_str().to_string());
            let sent = Sent::of_records(paths, arrived(&base.theirs, &next));
            copy = self
                .publish_ledger(machine, rests, base, &selection, &next, sent, done)
                .map(Some);
            if let Err(why) = &copy {
                if !matches!(why,Ended::Stop(published,stop) if purge::deletes_content(Err(unfinished(*published,stop.outcome))))
                {
                    return copy.map(|commit| Came::Over(Ending::Done, commit));
                }
                selection.snapshots.clear();
            }
        }
        let mut there = There::default();
        let wanted = BTreeSet::from([session.id().clone()]);
        let own_refs = open(machine, self.layout)
            .session_refs()
            .map_err(|e| Ended::here(self.of_store(e)))?;
        self.add_sessions(
            machine,
            base,
            &base.merged.sessions(),
            &own_refs,
            &wanted,
            &mut there,
        )?;
        let decided = decide(
            std::slice::from_ref(session),
            base,
            &selection,
            &next,
            &there,
            false,
        );
        match decided.first().map(|one| one.push()) {
            Some(Push::Write { .. } | Push::Delete) => {
                if self.push_sessions(
                    machine, rests, &decided, base, &selection, &there, &own, done,
                )? {
                    return Err(Ended::Moved);
                }
            }
            Some(Push::LookAgain) => return Err(Ended::Moved),
            Some(Push::Leave(_)) | None => {
                let stop=Stop::for_now(Outcome::Unfit,"The session ref cannot be rewritten safely. Check it with a current gitregister.".to_string());
                return Err(Ended::Stop(Published::Unfit, stop));
            }
            // After a change to the ledger alone, another sender can have reached the ref. Ask once more.
            Some(Push::Nothing) if copy.is_ok() && !selection.records.is_empty() => {
                return Err(Ended::Moved);
            }
            Some(Push::Nothing) => {}
        }
        copy.map(|commit| Came::Over(Ending::Done, commit))
    }
}
