//! The current snapshots of linked sessions, checked by the same content reader as `verify`.

use std::collections::BTreeMap;

use register_core::check::{Range, SnapshotState, Transcript, linked_sessions};
use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::ledger::{Content, MODE_FILE};
use register_core::query::{Standing, session_facts};
use register_core::record::Body;
use register_core::sync::demand::places;
use register_core::verify::{Contents, Structure};
use register_host::{Heads, Host, Layout, OfRemote, Store, StoreError};
use register_kernel::names::FORMAT_PATH;

use super::range;
use crate::advice;
use crate::machine::Machine;
use crate::place::open;
use crate::transcript;

/// A fetch can add or withdraw links, replace snapshots, and bring tombstones. Re-read at the new head before judging.
/// A remote that changes at every look cannot keep us asking for new links forever.
const MAX_ROUNDS: usize = 4;

pub(super) fn collect(
    machine: &mut impl Machine,
    layout: &Layout,
    range: &mut Range,
    fetch: bool,
    notes: &mut Vec<String>,
    program: &str,
) -> Result<Vec<Transcript>, String> {
    let problem = |error| advice::of_store(&error, program);
    let mut asked = BTreeMap::<(SessionKey, SnapshotId), SnapshotState>::new();
    for _ in 0..MAX_ROUNDS {
        let mut store = open(machine, layout);
        let head = super::head(&mut store, program)?;
        range::links(&mut store, &head, range).map_err(problem)?;
        let keys = linked_sessions(range);
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let copies = Copies::read(&mut store).map_err(problem)?;
        let mut sessions = Vec::with_capacity(keys.len());
        let mut wanted = BTreeMap::<&SessionKey, Vec<SnapshotId>>::new();
        for key in keys {
            let mut session = copies.check(&mut store, &head, key).map_err(problem)?;
            if fetch && !session.facts.newer_format {
                for (id, state) in &mut session.snapshots {
                    if *state == SnapshotState::NotHere {
                        match asked.get(&(key.clone(), id.clone())) {
                            Some(last) => *state = *last,
                            None => wanted.entry(key).or_default().push(id.clone()),
                        }
                    }
                }
            }
            sessions.push(session);
        }
        if wanted.is_empty() {
            return Ok(sessions);
        }
        for (session, ids) in wanted {
            let fetched = transcript::for_policy(machine, layout, session, program, |machine| {
                let mut store = open(machine, layout);
                let head = super::head(&mut store, program)?;
                let copies = Copies::read(&mut store).map_err(problem)?;
                let after = copies.check(&mut store, &head, session).map_err(problem)?;
                let still = after
                    .snapshots
                    .values()
                    .any(|state| *state == SnapshotState::NotHere);
                Ok((!still).then_some(()))
            })?;
            let (if_missing, words) = fetched;
            notes.extend(words);
            for id in ids {
                asked.insert((session.clone(), id), if_missing);
            }
        }
    }
    Err(format!(
        "The ledger kept changing during fetch. Run '{program} check' again."
    ))
}

/// The refs that can supply a snapshot, read once for the range.
struct Copies {
    own: Heads,
    kept: BTreeMap<String, OfRemote>,
}

impl Copies {
    fn read(store: &mut Store<'_, impl Host>) -> Result<Self, StoreError> {
        Ok(Self {
            own: store.heads()?,
            kept: store.remotes()?,
        })
    }

    fn check(
        &self,
        store: &mut Store<'_, impl Host>,
        head: &CommitId,
        key: &SessionKey,
    ) -> Result<Transcript, StoreError> {
        let id = key.id();
        let part = store.read_ledger_part(head, &[], std::slice::from_ref(id))?;
        let facts = session_facts(&part.ledger, key);
        let mut snapshots = BTreeMap::new();
        if let Standing::Current(current) = &facts.standing {
            // An incremental verify looks at exactly the snapshots named by its new entries. Give it just the entries
            // of one current snapshot so that damage to a sibling cannot be charged to this one.
            let mut entries: BTreeMap<_, _> = std::iter::once(&current.shown)
                .chain(&current.others)
                .map(|id| (id, Structure::since()))
                .collect();
            for (path, stored) in part.ledger.records_under("sessions/") {
                if let Some(Body::Session(entry)) = stored.known().map(|record| record.body())
                    && let Some(report) = entries.get_mut(entry.snapshot())
                {
                    report.file(
                        path.as_bytes(),
                        MODE_FILE,
                        Some(Content::Bytes(stored.bytes())),
                    );
                }
            }
            let kept = self
                .kept
                .iter()
                .filter_map(|(name, remote)| Some((name.as_str(), remote.sessions.get(id)?)));
            let copies = places(self.own.sessions.get(id), kept);
            let broken = self.own.broken.contains(id);
            for (snapshot, mut entries) in entries {
                // The ledger reader has already checked the format of this tree.
                entries.unchanged(FORMAT_PATH.as_bytes());
                entries.finish();
                let state = if entries.has_entries() && entries.problems().count() == 0 {
                    check_snapshot(store, key, &entries, &copies, broken)?
                } else {
                    SnapshotState::Damaged
                };
                snapshots.insert(snapshot.clone(), state);
            }
        }
        Ok(Transcript { facts, snapshots })
    }
}

/// Like `transcript`, take the first whole copy, or the first problem if none is whole.
fn check_snapshot(
    store: &mut Store<'_, impl Host>,
    key: &SessionKey,
    entries: &Structure,
    copies: &[&CommitId],
    broken: bool,
) -> Result<SnapshotState, StoreError> {
    let mut first = broken.then_some(SnapshotState::Damaged);
    for &commit in copies {
        let heads = Heads {
            ledger: Ok(None),
            sessions: BTreeMap::from([(key.id().clone(), commit.clone())]),
            broken: Vec::new(),
        };
        let mut report = Contents::new(entries);
        store.check_sessions(&heads, &mut report)?;
        if report.problems().count() > 0 {
            first.get_or_insert(SnapshotState::Damaged);
        } else if report.newer() > 0 {
            first.get_or_insert(SnapshotState::NewerFormat);
        } else if report.transcripts() > 0 {
            return Ok(SnapshotState::Here);
        }
    }
    Ok(first.unwrap_or(SnapshotState::NotHere))
}
