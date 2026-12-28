//! The sessions that `export` leaves out, because this clone keeps them private (REQ-PRIV-004, DECISIONS D97).

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::SessionKey;
use register_core::ledger::{Ledger, Stored};
use register_core::record::{Body, Record};
use register_core::sync::{Sharing, State, effective};
use register_host::{Layout, StoreError};

use crate::machine::Machine;
use crate::marks::states;
use crate::why::sessions::Register;

/// How many sessions are looked at above one, and how far away. No session has so many, so one with more counts as private.
const MOST_ABOVE: usize = 100;

/// Those of these sessions that are private here: by their own mark, or by that of a session above them, as `sync` has it.
pub fn private_of(
    machine: &mut impl Machine,
    layout: &Layout,
    register: &Register,
    sessions: &BTreeSet<SessionKey>,
) -> Result<BTreeSet<SessionKey>, StoreError> {
    let states = states(machine, layout)?;
    if !states.values().any(|state| *state == State::Never) {
        return Ok(BTreeSet::new());
    }
    let entries = entries_above(machine, layout, register, sessions)?;
    let is_private = |session: &&SessionKey| {
        // The answer is about one session, and takes as long as the ledger is large that it is given.
        let mut own = Ledger::new();
        // With the session itself.
        let mut above = BTreeSet::from([*session]);
        let mut waiting = vec![*session];
        while let Some(one) = waiting.pop() {
            let Some(records) = entries.get(one) else {
                return true;
            };
            for record in records {
                if let Some(parent) = parent_of(record)
                    && above.insert(parent)
                {
                    waiting.push(parent);
                }
                own.insert(record.clone());
            }
            if above.len() > MOST_ABOVE + 1 {
                return true;
            }
        }
        effective(session, &own, &states) == Sharing::Never
    };
    Ok(sessions.iter().filter(is_private).cloned().collect())
}

/// The entries of these sessions and of every session that one of them states above it, as far as they are looked at.
fn entries_above(
    machine: &mut impl Machine,
    layout: &Layout,
    register: &Register,
    sessions: &BTreeSet<SessionKey>,
) -> Result<BTreeMap<SessionKey, Vec<Record>>, StoreError> {
    let mut found: BTreeMap<SessionKey, Vec<Record>> = BTreeMap::new();
    let mut wanted = sessions.clone();
    for _ in 0..=MOST_ABOVE {
        if wanted.is_empty() {
            break;
        }
        let ledger = register.about(machine, layout, &wanted)?;
        let mut above = BTreeSet::new();
        for session in wanted {
            let id = session.id().as_str();
            let directory = format!("sessions/{}/{id}/", id.get(..2).unwrap_or_default());
            let records = ledger.records_under(&directory);
            let records: Vec<Record> = records
                .filter_map(|(_, stored)| Stored::known(stored).cloned())
                .collect();
            above.extend(records.iter().filter_map(parent_of).cloned());
            found.insert(session, records);
        }
        above.retain(|session| !found.contains_key(session));
        wanted = above;
    }
    Ok(found)
}

/// The session that an entry says started its own.
fn parent_of(record: &Record) -> Option<&SessionKey> {
    match record.body() {
        Body::Session(entry) => entry.body().parent(),
        _ => None,
    }
}
