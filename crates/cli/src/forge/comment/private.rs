//! Which sessions this clone holds back from every remote. Of these the comment shows the digits alone.

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::Ledger;
use register_core::record::Body;
use register_core::sync::effective;
use register_host::Layout;

use crate::advice;
use crate::machine::Machine;
use crate::marks::states;
use crate::place::open;

/// How many times a part of the ledger is read for the sessions above those of the request. After that the whole ledger is
/// read once, so that a long line of sessions costs no Git command for each.
const MAX_PARTS: usize = 16;

/// Those of `keys` that `sync` would hold back, by the rules of `sync`: they are private or of mixed scope, or a session
/// above them is.
pub fn held(
    machine: &mut impl Machine,
    layout: &Layout,
    head: Option<&CommitId>,
    keys: &BTreeSet<SessionKey>,
    program: &str,
) -> Result<BTreeSet<SessionId>, String> {
    let states = states(machine, layout).map_err(|error| advice::of_host(&error, program))?;
    let ledger = family(machine, layout, head, keys, program)?;
    let held = keys
        .iter()
        .filter(|key| effective(key, &ledger, &states).is_held());
    Ok(held.map(|key| key.id().clone()).collect())
}

/// What the ledger has of the sessions and of all those above them.
fn family(
    machine: &mut impl Machine,
    layout: &Layout,
    head: Option<&CommitId>,
    keys: &BTreeSet<SessionKey>,
    program: &str,
) -> Result<Ledger, String> {
    let Some(head) = head else {
        return Ok(Ledger::new());
    };
    let of_store = |error| advice::of_store(&error, program);
    let mut store = open(machine, layout);
    let mut wanted: BTreeSet<SessionId> = keys.iter().map(|key| key.id().clone()).collect();
    for _ in 0..MAX_PARTS {
        let sessions: Vec<SessionId> = wanted.iter().cloned().collect();
        let part = store.read_ledger_part(head, &[], &sessions);
        let ledger = part.map_err(of_store)?.ledger;
        let entries = ledger.records_under("sessions/");
        let parents = entries.filter_map(|(_, stored)| match stored.known()?.body() {
            Body::Session(entry) => entry.body().parent(),
            Body::Link(_) | Body::Void(_) | Body::Tombstone(_) => None,
        });
        let before = wanted.len();
        wanted.extend(parents.map(|parent| parent.id().clone()));
        if wanted.len() == before {
            return Ok(ledger);
        }
    }
    store.read_ledger(head).map_err(of_store)
}
