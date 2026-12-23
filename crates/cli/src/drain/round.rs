//! One round: the steps of `core::drain::round`, each with what it asks for.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::{Directory, Ended, Found, Opening, States, Written, begin};
use register_core::drain::{Carried, Fault, File, Parsed, SessionState, StateError, Tried};
use register_core::event::AbsolutePath;
use register_core::ids::{SessionId, Time};
use register_core::ledger::Ledger;
use register_host::{Applied, Host, HostError, Layout, Locked};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use super::Stopped;
use super::arena::Arena;
use super::family::Relatives;
use super::look::Looker;
use super::view::View;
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
    pub lock: Locked,
}

/// What a round did beside what it says itself.
pub struct Did {
    /// The most bytes of transcripts that it held.
    pub held: usize,
    pub has_written: bool,
    /// The sessions that were not captured because their tree in the store is of a newer version.
    pub newer_trees: BTreeSet<SessionId>,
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
    let asked = folded.sessions();
    let view = match asked.is_empty() {
        true => None,
        false => View::new(machine, layout).ok(),
    };
    let mut looker = Looker::new(machine, around, view, &taken, &prepared);
    let relatives: Vec<Relatives> = asked.iter().map(|ask| looker.relatives(ask)).collect();
    looker.prepare(relatives.iter().flat_map(Relatives::sessions));
    let families = asked
        .iter()
        .zip(&relatives)
        .map(|(ask, relatives)| (ask.session.clone(), looker.family(ask, relatives)))
        .collect();
    let Looker {
        view,
        stock,
        newer_trees,
        newer_facts,
        held,
        ..
    } = looker;
    let captured = folded.answer(families);

    // The steps about commits have nothing to ask: the queue keeps those events back (packet M3-5c).
    let ledger = Ledger::new();
    let sorted = captured.answer(&ledger);
    let matched = sorted.answer(&BTreeMap::new());
    let weighed = matched.answer(BTreeMap::new(), BTreeMap::new());
    let drafted = weighed.answer(&BTreeMap::new());

    let base = view.and_then(|view| view.head);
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
    let did = Did {
        held,
        has_written,
        newer_trees,
    };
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
