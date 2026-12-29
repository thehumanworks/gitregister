//! What a purge does in this clone, under the lock of the store.

use std::collections::{BTreeMap, BTreeSet};

use register_core::capture::Captured;
use register_core::drain::{Parsed, SessionState};
use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionKey, SnapshotId, Time};
use register_core::ledger::Ledger;
use register_core::sync::purge::{Ending, Kind, Purging, knows, purged_at};
use register_host::{EntryKind, Layout, Locked, StoreError};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use crate::advice;
use crate::link::now;
use crate::machine::Machine;
use crate::named::{self, Name};
use crate::place::open;
use crate::sync::copies::Copies;
use crate::sync::leaving::{Leaving, refs, remove, state_file};
use crate::sync::left::kept_by;
use crate::sync::purging::{self, Note};

/// What this clone had of the session.
#[derive(Default)]
pub struct Here {
    /// Whether any record named it.
    pub was_known: bool,
    /// Whether it was purged before.
    pub was_purged: bool,
    pub snapshots: u64,
    /// The size of their transcripts.
    pub bytes: u64,
    /// The agent's own file, when it is known and there.
    pub source: Option<String>,
    /// What is left of it. In a dry run it says what an earlier run came to.
    pub left: Left,
}

/// What a removal left of a session in this clone, as far as that is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Left {
    #[default]
    Nothing,
    /// The removal is not known to be finished. Something of it may be there.
    Unknown,
}

/// Which session is meant, and what is here of it.
pub struct Found {
    pub session: SessionKey,
    pub here: Here,
    /// The time of its tombstone, when it is purged.
    purged_at: Option<Time>,
}

/// What the user wants of the remotes beside a plain run.
pub type GivenUp<'a> = Option<&'a RemoteName>;

/// What the part of the command in this clone came to. The tombstone is written.
pub struct Cleared {
    pub session: SessionKey,
    pub here: Here,
    /// The remotes to visit.
    pub waiting: Purging,
    /// What went wrong after the tombstone, a sentence each.
    pub problems: Vec<String>,
}

/// Finds that out.
pub fn look(
    machine: &mut impl Machine,
    layout: &Layout,
    name: &Name,
    program: &str,
) -> Result<Found, String> {
    let of_store = |error| advice::of_store(&error, program);
    let mut store = open(machine, layout);
    let head = store.ledger_head().map_err(of_store)?;
    let whole = match &head {
        Some(head) => named::whole_ledger(&mut store, head).map_err(of_store)?,
        None => Some(Ledger::new()),
    };
    let (session, ledger) = match (whole, &head) {
        (Some(ledger), _) => (name.among(&ledger, program)?, ledger),
        (None, None) => (name.among(&Ledger::new(), program)?, Ledger::new()),
        (None, Some(head)) => {
            // Too large for its links to be read.
            let session = name.among_captured(machine, layout, head, program)?;
            let ids = std::slice::from_ref(session.id());
            let part = open(machine, layout).read_ledger_part(head, &[], ids);
            let ledger = part.map_err(of_store)?.ledger;
            (session, ledger)
        }
    };
    let state = ledger.session(&session);
    let mut here = Here {
        was_known: knows(&session, &ledger),
        was_purged: state.is_some_and(|state| state.purged()),
        source: source(machine, layout, &session),
        ..Here::default()
    };
    let held = held(machine, layout, &session).map_err(of_store)?;
    here.snapshots = held.len() as u64;
    here.bytes = held.values().fold(0, |sum, size| sum.saturating_add(*size));
    Ok(Found {
        here,
        purged_at: purged_at(&session, &ledger),
        session,
    })
}

/// The size of the transcript of each snapshot that is here. A tree that cannot be read has none that could be counted.
fn held(
    machine: &mut impl Machine,
    layout: &Layout,
    session: &SessionKey,
) -> Result<BTreeMap<SnapshotId, u64>, StoreError> {
    let refs = refs(machine, layout, session.id())?;
    let commits: BTreeSet<CommitId> = refs.into_iter().map(|(_, commit)| commit).collect();
    let mut sizes = BTreeMap::new();
    for commit in commits {
        let read = open(machine, layout).read_sessions(&[(session.id().clone(), commit)]);
        // Whatever is wrong with it, it goes.
        for manifests in read.into_iter().flatten().flatten() {
            for snapshot in manifests.snapshots() {
                let size = manifests.transcript(snapshot).map_or(0, |found| found.size);
                sizes.insert(snapshot.clone(), size);
            }
        }
    }
    Ok(sizes)
}

/// The agent's own file of the session, as the last capture or a hook named it.
fn source(machine: &mut impl Machine, layout: &Layout, session: &SessionKey) -> Option<String> {
    let mut read = |directory: &str| {
        let path = state_file(layout, directory, session);
        machine.read_file(&path, MAX_CANONICAL_BYTES as u64).ok()
    };
    let captured = read("captured").and_then(|bytes| Captured::parse(&bytes));
    let captured = match captured {
        Some(Parsed::Known(captured)) => Some(captured.path),
        Some(Parsed::Newer) | None => None,
    };
    let of_hook = read("sessions").and_then(|bytes| match SessionState::parse(&bytes) {
        Ok(Parsed::Known(state)) if state.session() == session => {
            Some(state.transcript().as_str().to_string())
        }
        _ => None,
    });
    let mut paths = [captured, of_hook].into_iter().flatten();
    paths.find(|path| {
        let found = machine.target_metadata(path);
        found.is_ok_and(|found| found.kind == EntryKind::File)
    })
}

/// What is to be noted before anything goes: the remotes that the command goes to, which are those that may hold something and
/// those where a deletion waits already. A person named the session, so all of them are ordered. A remote that is given up has
/// to be among those that wait. The error is that nothing is purged.
pub fn waiting(
    machine: &mut impl Machine,
    layout: &Layout,
    found: &Found,
    given_up: GivenUp<'_>,
    program: &str,
) -> Result<Leaving, String> {
    let of_store = |error| advice::of_store(&error, program);
    let session = &found.session;
    let at = match found.purged_at {
        Some(at) => at,
        None => now(machine)?,
    };
    let note = purging::read(machine, layout, session.id());
    let note = note.map_err(|error| advice::of_host(&error, program))?;
    if let Some(remote) = given_up {
        let is_waiting = matches!(&note, Some(Note::Known(note)) if note.kind() == Kind::Purge && note.at_remote(remote).is_some());
        if !is_waiting {
            return Err(not_waiting(session, remote, note.as_ref(), program));
        }
    }
    let earlier = Note::earlier(note, layout, session.id()).map_err(|path| {
        format!(
            "what waits of an earlier deletion of this session was written by a newer gitregister: {path:?}. Nothing was purged by this command. Use that gitregister."
        )
    })?;
    let overview = open(machine, layout).overview().map_err(of_store)?;
    let copies = Copies::read(&mut open(machine, layout), &overview.remotes);
    let remotes = copies.may_hold(session, purging::stamp(machine));
    let mut leaving = Leaving::new(session, at, remotes, earlier);
    if let Some(remote) = given_up {
        leaving.note.end(remote, Ending::GivenUp);
    }
    leaving.note.order();
    Ok(leaving)
}

/// Why a remote cannot be given up.
fn not_waiting(
    session: &SessionKey,
    remote: &RemoteName,
    note: Option<&Note>,
    program: &str,
) -> String {
    let (session, remote) = (session.as_str(), remote.as_str());
    let why = match note {
        Some(Note::Damaged | Note::Newer) => "what waits of its deletion cannot be read",
        _ => "no deletion of it waits for that remote",
    };
    format!(
        "'{remote}' cannot be given up for {session}: {why}. Nothing was changed. '{program} purge {session}' goes to every remote that may hold something of it, and says how each ended."
    )
}

/// Purges the session here: its file, the tombstone, and the removal. The error says how far it came; before the file is there
/// nothing is purged.
///
/// Which session is meant is found out once. From then on it is named by its key, also when another session with the same digits
/// comes meanwhile.
pub fn clear(
    machine: &mut impl Machine,
    layout: &Layout,
    name: &Name,
    given_up: GivenUp<'_>,
    lock: Locked,
    program: &str,
) -> Result<Cleared, String> {
    let found = look(machine, layout, name, program)?;
    let mut leaving = waiting(machine, layout, &found, given_up, program)?;
    let written = leaving.write(machine, layout, program);
    written.map_err(|problem| {
        format!("nothing was purged, because it cannot be noted what is to be deleted. {problem}")
    })?;
    if !found.here.was_purged {
        leaving.bury(machine, layout, lock, program)?;
    }
    let removed = remove(
        machine,
        layout,
        std::slice::from_mut(&mut leaving),
        lock,
        program,
    );
    let mut problems = removed.problems;
    problems.extend(removed.deferred);
    problems.extend(
        removed
            .unreached
            .map(|unreached| kept_by(layout, &unreached)),
    );
    Ok(Cleared {
        here: Here {
            left: left(&leaving),
            ..found.here
        },
        session: found.session,
        waiting: leaving.note,
        problems,
    })
}

/// What its file says of the removal in this clone.
pub fn left(leaving: &Leaving) -> Left {
    match leaving.note.is_open_here() {
        true => Left::Unknown,
        false => Left::Nothing,
    }
}
