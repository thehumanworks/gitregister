//! What this store holds of the sessions that a query shows, and what the ledger lets a query say of them. No transcript is
//! opened.

use std::collections::BTreeSet;

use register_adapters::{Entries, Format, Known, Limits, entries_known};
use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::ledger::{Ledger, Stored};
use register_core::query::{Current, SessionFacts, Standing};
use register_core::record::{EnvelopeKey, Manifest};
use register_host::{HeldSnapshot, Host, Layout, StoreError};

use crate::place::open;

/// What the store holds of the snapshot that a reader shows.
#[derive(Clone)]
pub enum Content {
    /// The manifest is here, and so is the transcript.
    Here(Box<Held>),
    /// The snapshot is not in this clone.
    NotHere,
    /// A newer version wrote the session tree, and this version cannot read it.
    Newer,
    /// What is there is not what the ledger or its own manifest describes.
    Damaged,
}

/// A snapshot whose content is here. Its transcript has the size that the manifest states; its bytes were not read.
#[derive(Clone)]
pub struct Held {
    pub manifest: Manifest,
}

/// Looks for the snapshots that are shown of these sessions, and gives an answer for each. A session of which nothing is
/// shown has no content here.
pub fn contents<H: Host>(
    machine: &mut H,
    layout: &Layout,
    sessions: &[&SessionFacts],
) -> Result<Vec<Content>, StoreError> {
    let mut found = vec![Content::NotHere; sessions.len()];
    let current = sessions.iter().enumerate();
    let current: Vec<(usize, &SessionFacts, &Current)> = current
        .filter_map(|(place, facts)| match &facts.standing {
            Standing::Current(current) => Some((place, *facts, current)),
            _ => None,
        })
        .collect();
    if current.is_empty() {
        return Ok(found);
    }
    let asked = current.iter();
    let asked: Vec<(&SessionKey, &SnapshotId)> = asked
        .map(|(_, facts, current)| (&facts.key, &current.shown))
        .collect();
    let held = open(machine, layout).held(&asked)?;
    for ((place, _, current), held) in current.into_iter().zip(held) {
        found[place] = match held {
            HeldSnapshot::Here(manifest) if current.is_described_by(&manifest) => {
                let manifest = *manifest;
                Content::Here(Box::new(Held { manifest }))
            }
            HeldSnapshot::Here(_) | HeldSnapshot::Damaged => Content::Damaged,
            HeldSnapshot::NotHere => Content::NotHere,
            HeldSnapshot::Newer => Content::Newer,
        };
    }
    Ok(found)
}

/// Whether the store has to be read again: something is not here, and the ledger is not at `head` any more, where it was
/// read. A capture that replaced a snapshot meanwhile makes the old one look as if it had never been here.
pub fn has_moved<H: Host>(
    machine: &mut H,
    layout: &Layout,
    head: &CommitId,
    contents: &[Content],
) -> Result<bool, StoreError> {
    let is_missing = |one: &Content| !matches!(one, Content::Here(_));
    if !contents.iter().any(is_missing) {
        return Ok(false);
    }
    Ok(open(machine, layout).ledger_head()?.as_ref() != Some(head))
}

/// Whether the ledger has a record of a newer format that can be about any session. One of a class that this version does
/// not know has no key that it can read, and a link or a withdrawal says only which commit it is about.
pub fn has_records_of_any_session(ledger: &Ledger) -> bool {
    let mut records = ledger.records_under("");
    records.any(|(_, stored)| match stored {
        Stored::Known(_) => false,
        Stored::Unknown { key, .. } => !matches!(key, Some(EnvelopeKey::Session(_))),
    })
}

/// The sessions with a link to or a withdrawal from one of these commits, or from any, about which there is also a link or a
/// withdrawal of a newer format. It can add, withdraw or bring back a link of theirs.
pub fn touched_sessions(
    ledger: &Ledger,
    commits: Option<&BTreeSet<CommitId>>,
) -> BTreeSet<SessionKey> {
    let pairs = ledger.pairs().into_iter().filter(|pair| {
        commits.is_none_or(|commits| commits.contains(pair.commit()))
            && ledger.has_unknown_format_of_commit(pair.commit())
    });
    pairs.map(|pair| pair.session().clone()).collect()
}

/// The entries of a stored transcript. Its manifest names the session, because not every format does.
pub fn read<'t>(
    manifest: &Manifest,
    transcript: &'t [u8],
) -> Result<Entries<'t>, register_adapters::AdapterError> {
    let format = Format::parse(manifest.body().transcript().format())?;
    let known = Known {
        session: Some(manifest.body().session().native()),
        ..Known::default()
    };
    entries_known(format, transcript, Limits::TRANSCRIPT, known)
}
