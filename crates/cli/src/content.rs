//! What this store holds of the sessions that a query shows, and what the ledger lets a query say of them. No transcript is
//! opened.

use std::collections::BTreeSet;

use register_adapters::{Entries, Format, Known, Limits, entries_known};
use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId};
use register_core::ledger::{Ledger, Stored};
use register_core::query::{Current, SessionFacts, Standing};
use register_core::record::{EnvelopeKey, Manifest};
use register_core::sync::demand::{older, places};
use register_host::{HeldSnapshot, Host, Layout, SessionManifests, Store, StoreError};
use register_render::shown;

use crate::place::open;

/// What the store holds of the snapshot that a reader shows. The transcript of one that is here has the size that its manifest
/// states; its bytes were not read.
pub type Content = shown::Content<Box<Manifest>>;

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
    let mut missing = Vec::new();
    for ((place, facts, current), held) in current.into_iter().zip(held) {
        found[place] = content_of(current, held);
        if !matches!(found[place], Content::Here(_)) {
            missing.push((place, facts, current));
        }
    }
    // Nearly always this clone captured what it shows itself, and then nothing more is asked.
    if !missing.is_empty() {
        look_elsewhere(machine, layout, &missing, &mut found)?;
    }
    Ok(found)
}

fn content_of(current: &Current, held: HeldSnapshot) -> Content {
    match held {
        HeldSnapshot::Here(manifest) if current.is_described_by(&manifest) => {
            Content::Here(manifest)
        }
        HeldSnapshot::Here(_) | HeldSnapshot::Damaged => Content::Damaged,
        HeldSnapshot::NotHere => Content::NotHere,
        HeldSnapshot::Newer => Content::Newer,
    }
}

/// Looks for snapshots that the refs of this clone's own sessions do not have: first where transcripts of remotes are kept, and
/// then for an older state of its own (ARCHITECTURE section 5.5, FORMATS section 3.3). `found` has the place of each.
fn look_elsewhere<H: Host>(
    machine: &mut H,
    layout: &Layout,
    missing: &[(usize, &SessionFacts, &Current)],
    found: &mut [Content],
) -> Result<(), StoreError> {
    let mut store = open(machine, layout);
    let refs = store.overview()?;
    let mut asked = Vec::new();
    for (place, facts, current) in missing {
        let id = facts.key.id();
        let kept = refs
            .remotes
            .iter()
            .filter_map(|(name, of_remote)| Some((name.as_str(), of_remote.sessions.get(id)?)));
        for commit in places(None, kept) {
            asked.push((*place, *current, (&facts.key, &current.shown, commit)));
        }
    }
    let held = match asked.is_empty() {
        true => Vec::new(),
        false => store.held_at(&asked.iter().map(|(.., one)| *one).collect::<Vec<_>>())?,
    };
    for ((place, current, _), held) in asked.into_iter().zip(held) {
        // The first place that has it whole decides, and without one the first that has something else.
        let content = content_of(current, held);
        let is_better = match found[place] {
            Content::Here(_) => false,
            Content::NotHere => true,
            _ => matches!(content, Content::Here(_)),
        };
        if is_better {
            found[place] = content;
        }
    }
    let lacking = missing.iter();
    let lacking = lacking.filter(|(place, ..)| matches!(found[*place], Content::NotHere));
    let (lacking, sessions): (Vec<usize>, Vec<(&SessionId, &CommitId)>) = lacking
        .filter_map(|(place, facts, _)| {
            let id = facts.key.id();
            Some((*place, (id, refs.sessions.get(id)?)))
        })
        .unzip();
    let older = older_states(&mut store, refs.ledger.as_ref(), &sessions)?;
    for (place, older) in lacking.into_iter().zip(older) {
        if let Some(manifest) = older {
            found[place] = Content::Older(manifest);
        }
    }
    Ok(())
}

/// The older state that this clone has of each of these sessions, given the ledger and the commit of the session's own ref.
pub fn older_states<H: Host>(
    store: &mut Store<'_, H>,
    head: Option<&CommitId>,
    sessions: &[(&SessionId, &CommitId)],
) -> Result<Vec<Option<Box<Manifest>>>, StoreError> {
    let Some(head) = head.filter(|_| !sessions.is_empty()) else {
        return Ok(vec![None; sessions.len()]);
    };
    let refs = sessions.iter();
    let refs: Vec<(SessionId, CommitId)> = refs
        .map(|(id, commit)| ((*id).clone(), (*commit).clone()))
        .collect();
    let mut found = Vec::new();
    while found.len() < refs.len() {
        // As many as go together, and at least one.
        let read = store.read_sessions(&refs[found.len()..])?;
        let some = &sessions[found.len()..][..read.len()];
        let ids: Vec<SessionId> = some.iter().map(|(id, _)| (*id).clone()).collect();
        let ledger = match store.read_ledger_part(head, &[], &ids) {
            Ok(part) => part.ledger,
            // Fewer at once are smaller.
            Err(StoreError::TooLarge { .. }) if some.len() > 1 => {
                let (one, other) = some.split_at(some.len() / 2);
                found.extend(older_states(store, Some(head), one)?);
                found.extend(older_states(store, Some(head), other)?);
                continue;
            }
            Err(error) => return Err(error),
        };
        // What is wrong with a tree is not said here: it has no state that can be shown.
        found.extend(read.into_iter().map(|held| older_in(&ledger, &held.ok()?)));
    }
    Ok(found)
}

/// The older state among what this clone's own ref of a session holds, whose transcript has the size that its manifest states.
pub fn older_in(ledger: &Ledger, held: &SessionManifests) -> Option<Box<Manifest>> {
    let first = held.manifest(held.snapshots().first()?)?;
    let key = first.body().session();
    let manifests = held.snapshots().into_iter();
    let manifests = manifests.filter_map(|id| {
        let manifest = held.manifest(id)?;
        let bytes = manifest.body().transcript().bytes();
        held.check_size(id, bytes).is_ok().then_some(manifest)
    });
    older(ledger, key, manifests).map(|manifest| Box::new(manifest.clone()))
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
    // No pair can be affected when the index of unknown record keys is empty.
    if !ledger.has_unknown_keys() {
        return BTreeSet::new();
    }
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
