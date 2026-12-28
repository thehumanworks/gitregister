//! What a scan writes of the transcripts that it captures in one hold of the lock (ARCHITECTURE section 5.10).

use std::collections::BTreeMap;

use crate::capture::{Captured, Decision, Writing};
use crate::drain::round::Stock;
use crate::drain::{Looked, SessionFacts};
use crate::ids::{CommitId, SessionKey, Time};
use crate::plan::{Snapshot, StorePlan, Transcript, Word};

/// The plan that stores these captures in the ledger `base` at the time `at`, and those of them that are in it. One that has no
/// stock, or that the store would not take, is left out and keeps none of the others back.
pub fn plan_captures<'w, 'p>(
    base: Option<CommitId>,
    at: Time,
    mut captures: BTreeMap<&'w SessionKey, &'w Writing>,
    stock: &BTreeMap<SessionKey, Stock<'p>>,
) -> (StorePlan<'p>, BTreeMap<&'w SessionKey, &'w Writing>) {
    // Each turn but the last takes one away.
    loop {
        match try_plan(base.clone(), at, &captures, stock) {
            Ok(plan) => return (plan, captures),
            Err(session) => captures.remove(session),
        };
    }
}

fn try_plan<'w, 'p>(
    base: Option<CommitId>,
    at: Time,
    captures: &BTreeMap<&'w SessionKey, &'w Writing>,
    stock: &BTreeMap<SessionKey, Stock<'p>>,
) -> Result<StorePlan<'p>, &'w SessionKey> {
    let records = captures.values();
    let records = records.filter_map(|writing| writing.record.clone());
    let mut plan = StorePlan::records(base, at, Word::Records, records);
    for (session, writing) in captures {
        let stock = stock.get(*session);
        let stock = stock.filter(|stock| stock.prepared.session() == *session);
        let stock = stock.ok_or(*session)?;
        let mut snapshots = stock.kept.clone();
        snapshots.push(Snapshot {
            manifest: writing.manifest.clone(),
            transcript: Transcript::New(stock.prepared.transcript()),
        });
        let replaced = plan.replace_session(session, stock.old.clone(), snapshots);
        replaced.map_err(|_| *session)?;
    }
    Ok(plan)
}

/// What the files `captured/` and `facts/` of a session have to say after a look at its transcript, when the store has what the look
/// found.
#[derive(Debug, Clone, Copy)]
pub struct Notes<'l> {
    /// None when the file is right as it is.
    pub captured: Option<&'l Captured>,
    pub facts: &'l SessionFacts,
    /// Whether `captured/` named another snapshot before, or none: no drain has told the commits that wait of this one.
    pub is_news: bool,
}

impl<'l> Notes<'l> {
    /// None for a look that leaves nothing to say.
    pub fn of(looked: &'l Looked) -> Option<Notes<'l>> {
        let Looked::Read {
            decision,
            facts,
            before,
        } = looked
        else {
            return None;
        };
        let captured = match decision {
            Decision::Unchanged { captured, .. } => captured.as_ref(),
            Decision::Write(writing) => Some(&writing.captured),
            Decision::Known { .. } | Decision::Purged => return None,
        };
        let is_news = captured.is_some_and(|captured| before.as_ref() != Some(&captured.snapshot));
        Some(Notes {
            captured,
            facts,
            is_news,
        })
    }
}
