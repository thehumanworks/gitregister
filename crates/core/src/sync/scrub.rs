//! Redaction and selection for a scrub (ARCHITECTURE sections 5.3, 5.5 and 5.6, REQ-PRIV-003).
//! The old transcript is a floor on redaction. Even the original source cannot bring a value back.

use std::collections::BTreeSet;

use super::view::{entries, has_unknown_format};
use super::{Input, Selection, purge, select};
use crate::capture::{self, Decision, Known, Reader, Refusal, Settings, Source};
use crate::hashed::Hashed;
use crate::ids::{SessionKey, SnapshotId, Time};
use crate::ledger::{Ledger, SessionState};
use crate::record::{
    Body, Manifest, Record, RecordError, SessionBody, SessionEntry, SessionParts, Stats,
    StatsParts, Tombstone,
};

/// The outcome for one current snapshot. No clear text is part of a decision.
#[derive(Debug)]
pub enum Outcome {
    Changed(Box<Replacement>),
    Unchanged,
    Removed,
    NotHere,
}

/// The new snapshot and where it came from.
#[derive(Debug)]
pub struct Replacement {
    pub manifest: Manifest,
    pub transcript: Hashed,
}

/// What a run says of one current snapshot.
#[derive(Debug)]
pub struct Item {
    pub snapshot: SnapshotId,
    pub outcome: Outcome,
    /// None for one that could not be obtained.
    pub from: Option<&'static str>,
}

impl Item {
    /// A current snapshot that the clone could not read. Only after an answer from every candidate may it be removed.
    pub fn missing(snapshot: &SnapshotId, dry: bool) -> Self {
        Self {
            snapshot: snapshot.clone(),
            outcome: if dry {
                Outcome::NotHere
            } else {
                Outcome::Removed
            },
            from: None,
        }
    }

    /// The replacement, if this capture changed.
    pub fn replacement(&self) -> Option<&Replacement> {
        match &self.outcome {
            Outcome::Changed(new) => Some(new),
            _ => None,
        }
    }
}

/// Only the old part of a file is ever considered. Appended work is not a capture that the user asked to share.
/// A stored line and its source line have the same boundary even after JSON normalization and redaction.
fn beginning<'a>(source: &'a [u8], stored: &[u8]) -> Option<&'a [u8]> {
    let mut rest = source;
    for line in stored.split_inclusive(|byte| *byte == b'\n') {
        let length = match rest.iter().position(|byte| *byte == b'\n') {
            Some(last) => last.checked_add(1)?,
            None if !line.ends_with(b"\n") => rest.len(),
            None => return None,
        };
        rest = rest.get(length..)?;
    }
    source.get(..source.len().checked_sub(rest.len())?)
}

/// A plain prefix is verifiable even when the store has lost the transcript (section 5.3, step 6).
pub fn plain_prefix<'a>(entry: &SessionEntry, source: &'a [u8]) -> Option<&'a [u8]> {
    let info = entry.body().transcript();
    let bytes = source.get(..usize::try_from(info.bytes()).ok()?)?;
    (register_kernel::sha256::hex_digest(bytes) == info.sha256()).then_some(bytes)
}

/// Redacts one transcript using capture's reader and rule set. A source that continues the capture gives the same bytes
/// as applying the new rules to the stored prefix. Otherwise it may be a rewrite, or have lost a redaction rule.
pub fn redact(
    old: &SessionEntry,
    stored: &[u8],
    source: Option<(&str, &[u8])>,
    settings: &Settings<'_>,
    read: Reader,
) -> Result<Item, Refusal> {
    let body = old.body();
    let prepare = |bytes, path| {
        let input = Source {
            path,
            bytes,
            size: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            parts: &[],
            modified: body.ended(),
            settled: None,
            format: body.transcript().format(),
            session: body.session(),
            directory: None,
            is_outside: false,
        };
        capture::prepare(input, settings, read)
    };
    let old_text = prepare(stored, "")?;
    let source_text = source.and_then(|(path, bytes)| {
        let prefix = plain_prefix(old, bytes).or_else(|| beginning(bytes, stored))?;
        let new = prepare(prefix, path).ok()?;
        (new.hashed().as_bytes() == old_text.hashed().as_bytes()).then_some(new)
    });
    let mut item = Item {
        snapshot: old.snapshot().clone(),
        outcome: Outcome::Unchanged,
        from: Some(if source_text.is_some() {
            "source file"
        } else {
            "stored transcript"
        }),
    };
    if old_text.hashed().as_bytes() == stored {
        return Ok(item);
    }
    let count = u64::try_from(old_text.found().len()).unwrap_or(u64::MAX);
    let total = body.stats().redactions().saturating_add(count);
    let prepared = source_text.as_ref().unwrap_or(&old_text);
    // As for a first capture, rebuild the title and the prompt from redacted bytes. Neither is safe to copy.
    let empty = Known {
        state: None,
        local: &[],
        captured: None,
    };
    let decision = capture::decide(prepared, &empty, &[]).map_err(Refusal::Record)?;
    let Decision::Write(writing) = decision else {
        return Err(Refusal::NameRedacted);
    };
    let manifest = replacement(old, &writing.manifest, total).map_err(Refusal::Record)?;
    item.outcome = Outcome::Changed(Box::new(Replacement {
        manifest,
        transcript: prepared.hashed().clone(),
    }));
    Ok(item)
}

fn replacement(old: &SessionEntry, new: &Manifest, total: u64) -> Result<Manifest, RecordError> {
    let body = new.body();
    let stats = body.stats();
    let body = SessionBody::new(SessionParts {
        session: body.session().clone(),
        parent: old.body().parent().cloned(),
        provider: body.provider().clone(),
        started: old.body().started(),
        ended: old.body().ended(),
        stats: Stats::new(StatsParts {
            prompts: stats.prompts(),
            responses: stats.responses(),
            tools: stats.tools(),
            tokens: stats.tokens(),
            redactions: total,
        })?,
        transcript: body.transcript().clone(),
        replaces: vec![old.snapshot().clone()],
        scope: old.body().scope(),
    })?;
    Manifest::with_prompt(body, new.title().map(str::to_owned), new.prompt().cloned())
}

/// All records for one commit. A clone can still have an earlier, replaced snapshot of this session.
pub fn records(
    ledger: &Ledger,
    state: &SessionState,
    items: &[Item],
    at: Time,
) -> Result<Vec<Record>, RecordError> {
    let mut records = Vec::new();
    let mut gone = BTreeSet::new();
    for item in items {
        if let Some(new) = item.replacement() {
            records.push(Record::new(Body::Session(new.manifest.entry().clone()))?);
        }
        if matches!(item.outcome, Outcome::Changed(_) | Outcome::Removed) {
            gone.insert(item.snapshot.clone());
        }
    }
    if gone.is_empty() {
        return Ok(records);
    }
    let session = state.session();
    for entry in entries(ledger, session) {
        gone.extend(entry.body().replaces().iter().cloned());
    }
    for snapshot in gone {
        if !state.scrubbed().contains(&snapshot) {
            let tombstone = Tombstone::new(session.clone(), Some(snapshot), at);
            records.push(Record::new(Body::Tombstone(tombstone))?);
        }
    }
    Ok(records)
}

/// The time of the newest snapshot tombstone, or none before the first scrub.
pub fn latest(session: &SessionKey, ledger: &Ledger) -> Option<Time> {
    times(session, ledger).max()
}

/// Whether the ledger has reached the commit for the file. Tombstones of earlier scrubs are not enough.
pub fn written(session: &SessionKey, at: Time, ledger: &Ledger) -> bool {
    times(session, ledger).any(|time| time == at)
}

fn times<'a>(session: &'a SessionKey, ledger: &'a Ledger) -> impl Iterator<Item = Time> + 'a {
    ledger
        .records_under("tombstones/")
        .filter_map(move |(_, stored)| match stored.known()?.body() {
            Body::Tombstone(t) if t.session() == session && t.snapshot().is_some() => Some(t.at()),
            _ => None,
        })
}

/// Whether a scrub may proceed on what this version knows.
pub fn readable(ledger: &Ledger, session: &SessionKey) -> bool {
    !has_unknown_format(ledger, session)
}

/// Whether a remote has brought back an entry of a scrubbed snapshot, without that snapshot's tombstone.
pub fn brings(state: &SessionState, theirs: &Ledger, before: Option<&Ledger>) -> bool {
    let remote = theirs.session(state.session());
    let covered = remote.as_ref().map_or(&[][..], SessionState::scrubbed);
    theirs.records_under("sessions/").any(|(path, stored)| {
        let Some(Body::Session(entry)) = stored.known().map(Record::body) else {
            return false;
        };
        entry.body().session() == state.session()
            && state.scrubbed().contains(entry.snapshot())
            && !covered.contains(entry.snapshot())
            && before.is_none_or(|ledger| ledger.get(path).is_none())
    })
}

/// Of a normal selection only the replacements for this session go. Its tombstones go even without consent.
/// A later sync may send all the other records and transcripts.
pub fn selection(session: &SessionKey, input: &Input<'_>) -> Selection {
    let mut chosen = purge::selection(session, input.local, input.remote);
    let Some(state) = input.local.session(session) else {
        return chosen;
    };
    let replacements = entries(input.local, session).filter(|entry| {
        state.current().contains(entry.snapshot())
            && entry
                .body()
                .replaces()
                .iter()
                .any(|id| state.scrubbed().contains(id))
    });
    let ids: BTreeSet<_> = replacements.map(SessionEntry::snapshot).collect();
    let permitted = select(input);
    chosen.records.extend(permitted.records.into_iter().filter(|path| {
        let record=input.local.get(path.as_str()).and_then(|one|one.known());
        matches!(record.map(Record::body),Some(Body::Session(e)) if e.body().session()==session && ids.contains(e.snapshot()))
    }));
    chosen.records.sort();
    chosen.snapshots = permitted
        .snapshots
        .into_iter()
        .filter(|s| &s.session == session && ids.contains(&s.snapshot))
        .collect();
    chosen
}
