//! What this clone knows of the ledger of a remote, and the end of a merge that was cut short (ARCHITECTURE section 5.5, step 4).
//!
//! A merge moves the store's copy of the ledger of the remote before the ledger of this clone, so a run that ends between the two
//! leaves a copy with records that the ledger lacks. The next one ends that before anything else that is done with the remote, from
//! the store alone.

use register_core::ids::CommitId;
use register_core::ledger::Ledger;
use register_core::sync::receive::{Last, is_cut_short};
use register_core::sync::transport::{Ask, Seen};
use register_core::sync::{FileError, Parsed, Trusted};
use register_host::transport::Transport;
use register_host::{Earlier, Locked};

use super::letters;
use super::receive::{Merge, Outcome, Run};
use super::state::Name;
use super::stop::Stop;
use crate::machine::Machine;
use crate::place::open;

/// What a person is told when a run did what another one had left.
const WAS_CUT_SHORT: &str =
    "an earlier run was cut short while it merged its ledger, and that merge was finished first.";

/// What this clone knows of the ledger of a remote.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Known {
    /// The bytes of the state file `trusted`.
    pub file: Option<Vec<u8>>,
    /// The commit that the store keeps.
    pub kept: Option<CommitId>,
    /// Whether that one goes on from the commit in the file.
    pub continues: bool,
}

impl Known {
    pub(super) fn trusted(&self) -> Option<Result<Parsed<Trusted>, FileError>> {
        self.file.as_deref().map(Trusted::parse)
    }

    /// The commit in the file.
    pub(super) fn noted(&self) -> Option<CommitId> {
        let trusted = self.trusted()?.ok().and_then(Parsed::known);
        trusted.map(|trusted| trusted.commit)
    }

    /// Which commit was accepted last, as far as that can be told.
    pub(super) fn last(&self) -> Last {
        Last::find(self.trusted(), self.kept.as_ref(), self.continues)
    }

    /// Whether a run that merged this commit was killed before it noted that.
    pub(super) fn is_unfinished(&self, commit: &CommitId) -> bool {
        self.kept.as_ref() == Some(commit) && self.noted().as_ref() != Some(commit)
    }
}

/// Adds to what earlier tries of a run ended, or starts with it.
fn add_left(left: &mut Option<Merge>, more: Option<Merge>) {
    *left = match (left.take(), more) {
        (Some(first), Some(second)) => Some(first.then(second)),
        (first, second) => first.or(second),
    };
}

impl Run<'_> {
    /// Step 1 for a try that ends first what an earlier run left of a merge, and adds that to `left`. The lock is taken only when there
    /// is something to end. A dry run leaves it.
    pub(super) fn end_and_look(
        &self,
        machine: &mut impl Machine,
        asks: &[Ask],
        left: &mut Option<Merge>,
    ) -> Result<(Known, Seen), Stop> {
        let mut before = self.before_look(machine)?;
        while !self.asked.is_dry && self.left_by_a_merge(machine, &before)?.is_some() {
            let lock = self.lock(machine)?;
            let ended = self.end_locked(machine, lock);
            let _ = machine.unlock(&self.layout.lock());
            if let Err(stop) = &ended {
                self.remember(machine, stop);
            }
            add_left(left, ended?);
            before = self.known(machine)?;
        }
        let looked = Transport::new(machine, self.layout).look(self.remote, asks);
        let seen = looked.map_err(|error| self.of_transport(error))?;
        Ok((before, seen))
    }

    pub(super) fn before_look(&self, machine: &mut impl Machine) -> Result<Known, Stop> {
        let kept = self
            .asked
            .before
            .and_then(|before| before.kept(self.remote));
        match kept {
            Some(kept) => {
                let file = self.trusted(machine)?;
                self.knowing(machine, file, kept)
            }
            None => self.known(machine),
        }
    }

    /// Whether the store's copy of the ledger of the remote has a record that the ledger of this clone lacks: the copy moves first,
    /// so a merge was cut short then. Gives that commit. One that the store cannot read any more has nothing to give.
    fn left_by_a_merge(
        &self,
        machine: &mut impl Machine,
        known: &Known,
    ) -> Result<Option<CommitId>, Stop> {
        let Some(kept) = &known.kept else {
            return Ok(None);
        };
        let of_store = |error| self.of_store(error);
        let mut store = open(machine, self.layout);
        let head = store.ledger_head().map_err(of_store)?;
        if head.as_ref() == Some(kept) {
            return Ok(None);
        }
        let Ok(copy) = store.ledger_paths(kept) else {
            return Ok(None);
        };
        let own = match &head {
            Some(head) => store.ledger_paths(head).map_err(of_store)?,
            None => Vec::new(),
        };
        let is_cut = is_cut_short(
            copy.iter().map(String::as_str),
            own.iter().map(String::as_str),
        );
        Ok(is_cut.then(|| kept.clone()))
    }

    pub(super) fn end_locked<M: Machine>(
        &self,
        machine: &mut M,
        lock: Locked,
    ) -> Result<Option<Merge>, Stop> {
        let known = self.known(machine)?;
        let Some(copy) = self.left_by_a_merge(machine, &known)? else {
            return Ok(None);
        };
        let theirs = open(machine, self.layout).read_ledger(&copy);
        let theirs = theirs.map_err(|error| self.of_store(error))?;
        let at = (&copy, &Seen::default(), false);
        let (mut merge, _) = self.merge(machine, &known, at, theirs, lock, None)?;
        merge.notes.insert(0, WAS_CUT_SHORT.to_string());
        Ok(Some(merge))
    }

    /// The bytes of the state file `trusted`.
    fn trusted(&self, machine: &mut impl Machine) -> Result<Option<Vec<u8>>, Stop> {
        let file = self.files.read(machine, Name::Trusted);
        file.map_err(|error| self.of_host(error))
    }

    pub(super) fn known(&self, machine: &mut impl Machine) -> Result<Known, Stop> {
        let file = self.trusted(machine)?;
        let kept = open(machine, self.layout).remote_ledger(self.remote);
        let mut kept = kept.map_err(|error| self.of_store(error))?;
        if self.asked.is_dry && kept.is_none() && file.is_some() {
            // A run would move it first.
            let others = letters::others(machine, self.layout, self.remote);
            let others = others.map_err(|error| self.of_store(error))?;
            kept = others.into_iter().find_map(|(_, kept)| kept.ledger);
        }
        self.knowing(machine, file, kept)
    }

    /// Adds how the two stand to each other. Git is asked only when they differ, which a run that was cut short leaves.
    fn knowing(
        &self,
        machine: &mut impl Machine,
        file: Option<Vec<u8>>,
        kept: Option<CommitId>,
    ) -> Result<Known, Stop> {
        let mut known = Known {
            file,
            kept,
            continues: false,
        };
        if let (Some(noted), Some(kept)) = (known.noted(), &known.kept)
            && noted != *kept
        {
            let earlier = open(machine, self.layout).earlier(&noted, kept);
            known.continues = earlier.map_err(|error| self.of_store(error))? == Earlier::Ancestor;
        }
        Ok(known)
    }

    /// The ledger of this clone as a run would have it. A dry run ends no merge that was cut short, so it reads the store's copy of
    /// the ledger of the remote with it.
    pub(super) fn with_left(
        &self,
        machine: &mut impl Machine,
        own: Ledger,
    ) -> Result<Ledger, Stop> {
        if !self.asked.is_dry {
            return Ok(own);
        }
        let known = self.known(machine)?;
        let Some(copy) = self.left_by_a_merge(machine, &known)? else {
            return Ok(own);
        };
        let copy = open(machine, self.layout).read_ledger(&copy);
        let copy = copy.map_err(|error| self.of_store(error))?;
        let both = own.merge(&copy);
        both.map_err(|error| {
            Stop::for_now(
                Outcome::Incomplete,
                error.for_program(self.asked.program).to_string(),
            )
        })
    }
}
