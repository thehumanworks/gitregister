//! One round: the steps of `core::drain::round`, each with what it asks for.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::{Directory, Ended, Found, Opening, States, Written, begin};
use register_core::drain::{
    Carried, Fault, File, Parsed, SessionState, Standing, StateError, Tried,
};
use register_core::event::AbsolutePath;
use register_core::ids::{CommitId, SessionId, Time};
use register_core::ledger::Ledger;
use register_host::{Applied, Host, HostError, Layout, Locked};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use super::Stopped;
use super::arena::Arena;
use super::history::histories;
use super::look::Looker;
use super::standing::standings;
use crate::config::Config;
use crate::machine::Machine;
use crate::place::{list, open};
use crate::real_paths::RealPaths;

/// The most bytes of `state/sessions/<session id>` (FORMATS section 6).
const MAX_SESSION_STATE: u64 = MAX_CANONICAL_BYTES as u64 * 66;

/// What stays the same through a drain.
pub struct Around<'l> {
    pub layout: &'l Layout,
    pub config: Config,
    pub worktrees: Vec<String>,
    pub paths: RealPaths,
}

/// What a round begins with.
pub struct Given {
    pub files: Vec<File>,
    pub carried: Carried,
    pub tried: Result<Parsed<Tried>, StateError>,
    pub is_paused: bool,
    /// The commit of the ledger, or why it is not known.
    pub head: Result<Option<CommitId>, Fault>,
    pub lock: Locked,
}

/// What a round did beside what it says itself.
pub struct Did {
    /// The most bytes of transcripts that it held.
    pub held: usize,
    pub has_written: bool,
}

/// Runs a round as far as the state files. The events are left to the caller.
pub fn run(
    machine: &mut impl Machine,
    around: &mut Around<'_>,
    given: Given,
) -> Result<(Ended, Did), Stopped> {
    let layout = around.layout;
    let worktrees = around.worktrees.iter();
    let begun = begin(Opening {
        files: given.files,
        carried: given.carried,
        tried: given.tried,
        now: Time::new(machine.now() / 1_000_000_000).ok_or(Stopped::Clock)?,
        is_paused: given.is_paused,
        worktrees: worktrees
            .filter_map(|path| AbsolutePath::new(path))
            .collect(),
    });
    let states = states(machine, layout, begun.states());
    let folded = begun.answer(states);

    // What is read of the transcripts lives as long as the plan that borrows it.
    let (taken, prepared) = (Arena::new(), Arena::new());
    let base = given.head.clone().ok().flatten();
    let mut looker = Looker::new(
        machine,
        around,
        given.head,
        given.is_paused,
        &taken,
        &prepared,
    );
    let families = looker.families(&folded.sessions());
    let captured = folded.answer(families);

    let none = Ledger::new();
    // The step names every commit. For one that waits without news nothing is asked, and the next step knows which do.
    let due: BTreeSet<CommitId> = match captured.commits().is_empty() {
        true => BTreeSet::new(),
        false => {
            let sorted = captured.clone().answer(&none);
            let commits = sorted.commits();
            commits.map(|(_, commit)| commit.commit.clone()).collect()
        }
    };
    let links = match due.is_empty() {
        true => Ok(Ledger::new()),
        false => looker.links(&due.into_iter().collect::<Vec<_>>()),
    };
    let sorted = captured.answer(links.as_ref().unwrap_or(&none));
    let standings = match &links {
        Ok(_) => standings(looker.machine, layout, sorted.commits()),
        Err(fault) => {
            let commits = sorted.commits();
            commits
                .map(|(name, _)| (name, Standing::Failed(*fault)))
                .collect()
        }
    };
    let matched = sorted.answer(&standings);
    let (families, searched) = looker.candidates(&matched.sessions(), &matched.searches());
    let weighed = matched.answer(families, searched);
    let histories = histories(looker.machine, &weighed.commits());
    let drafted = weighed.answer(&histories);

    let Looker {
        stock,
        newer_facts,
        held,
        ..
    } = looker;
    let (planned, plan) = drafted.plan(base, &stock);
    let written = match plan.is_empty() {
        true => Written::Whole,
        false => match open(machine, layout).apply(&plan, given.lock) {
            Ok(Applied::Done(_)) => Written::Whole,
            // Without locks another writer can come between. The next drain works from what is there then.
            Ok(Applied::Moved) | Err(_) => Written::Failed(Fault::Git),
        },
    };
    let has_written = !plan.is_empty() && written == Written::Whole;
    let applied = planned.answer(written);

    let mut unwritten = BTreeSet::new();
    for file in applied.files() {
        if file.directory == Directory::Facts && newer_facts.contains(&file.session) {
            continue;
        }
        let (directory, id) = (file.directory.as_str(), file.session.as_str());
        let path = format!("{}/state/{directory}/{id}", layout.register());
        let result = machine.write_unsynced(&path, &file.bytes);
        if result.is_err() && file.directory == Directory::Sessions {
            unwritten.insert(file.session);
        }
    }
    let ended = applied.answer(&unwritten);
    let did = Did { held, has_written };
    Ok((ended, did))
}

/// The state files that a round asks for. Those that are not there are not named.
fn states(host: &mut impl Host, layout: &Layout, asked: States) -> BTreeMap<SessionId, Found> {
    let directory = format!("{}/state/sessions", layout.register());
    let ids: Vec<SessionId> = match asked {
        States::Of(ids) => ids.into_iter().collect(),
        States::All => {
            let listing = list(host, &directory).ok().flatten();
            let entries = listing.map_or(Vec::new(), |listing| listing.entries);
            let ids = entries
                .iter()
                .filter_map(|entry| SessionId::new(&entry.name));
            ids.collect()
        }
    };
    let mut states = BTreeMap::new();
    for id in ids {
        let read = host.read_file(&format!("{directory}/{}", id.as_str()), MAX_SESSION_STATE);
        let found = match read {
            Ok(bytes) => Found::Bytes(SessionState::parse(&bytes)),
            Err(error) if error.is_not_found() => continue,
            // It is damaged.
            Err(HostError::FileTooLarge { .. }) => Found::Bytes(SessionState::parse(b"")),
            Err(_) => Found::Unreadable,
        };
        states.insert(id, found);
    }
    states
}
