//! Whether a transcript is something new, and what to write (ARCHITECTURE section 5.3, steps 1 and 5 to 8).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use super::{Captured, Prepared, prefix};
use crate::ids::{CommitId, SnapshotId, Time};
use crate::ledger::SessionState;
use crate::plan::{PlanError, Snapshot, StorePlan, Transcript, Word};
use crate::record::{
    Body, Manifest, Record, RecordError, Scope, SessionBody, SessionEntry, TranscriptInfo,
};

/// The most snapshots that one capture replaces (FORMATS section 3.3).
pub const MAX_REPLACED: usize = 16;

/// What is known about the session of a capture.
#[derive(Clone, Copy)]
pub struct Known<'a> {
    /// What the ledger says about the session, if anything.
    pub state: Option<&'a SessionState>,
    /// The manifests of the current snapshots whose content the store has: `Judged::used` and `Judged::mismatched` of its
    /// session tree. What a false entry says of a snapshot does not make its content less worth keeping.
    pub local: &'a [Manifest],
    /// What this clone captured last, when it still knows.
    pub captured: Option<&'a Captured>,
}

impl<'a> Known<'a> {
    /// The manifest of a current snapshot whose content the store has.
    pub fn local(&self, snapshot: &SnapshotId) -> Option<&'a Manifest> {
        let mut local = self.local.iter();
        local.find(|manifest| manifest.snapshot_id() == snapshot)
    }

    fn current(&self) -> &'a [SnapshotId] {
        self.state.map_or(&[], SessionState::current)
    }

    fn entries(&self, snapshot: &SnapshotId) -> &'a [SessionEntry] {
        self.state.map_or(&[], |state| state.entries(snapshot))
    }
}

/// The transcript of a snapshot, read from the store.
#[derive(Clone, Copy)]
pub struct Stored<'a> {
    pub snapshot: &'a SnapshotId,
    pub transcript: &'a [u8],
}

/// What to do with a transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// The session was purged. Nothing of it is written, ever.
    Purged,
    /// The store has every byte of it in this current snapshot. The state is what `captured/` has to say from now on, if
    /// that changes.
    Unchanged {
        snapshot: SnapshotId,
        captured: Option<Captured>,
    },
    /// This exact capture was made before, and then replaced or scrubbed.
    Known { snapshot: SnapshotId },
    /// There is something to write.
    Write(Box<Writing>),
}

/// What a capture writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Writing {
    /// The snapshot that the transcript becomes.
    pub manifest: Manifest,
    /// The ledger record of the snapshot. None when the ledger has it, and only the content is missing in the store.
    pub record: Option<Record>,
    /// The snapshots that the session holds beside it, sorted. The store has all of them.
    pub kept: Vec<SnapshotId>,
    /// What `captured/` says afterwards.
    pub captured: Captured,
}

impl Writing {
    /// The plan that writes it: to the ledger `base` at the time `at`, and to the ref of the session, which is at `old`.
    /// `kept` are the snapshots of the same name, as the store has them.
    pub fn plan<'p>(
        &self,
        prepared: &'p Prepared<'_>,
        base: Option<CommitId>,
        at: Time,
        old: Option<CommitId>,
        kept: Vec<Snapshot<'p>>,
    ) -> Result<StorePlan<'p>, PlanError> {
        let mut plan = StorePlan::records(base, at, Word::Records, self.record.clone());
        let mut snapshots = kept;
        snapshots.push(Snapshot {
            manifest: self.manifest.clone(),
            transcript: Transcript::New(&prepared.transcript),
        });
        plan.replace_session(prepared.session(), old, snapshots)?;
        Ok(plan)
    }
}

/// Whether a current snapshot of the session says that it stayed in the repository, and a hook has said otherwise
/// ([`Source::is_outside`](super::Source)). Then the transcript is captured once more, also when nothing in it has changed.
pub fn is_to_be_mixed(is_outside: bool, state: Option<&SessionState>) -> bool {
    let current = state.map_or(&[][..], SessionState::current).iter();
    let mut entries = current.flat_map(|id| state.map_or(&[][..], |state| state.entries(id)));
    is_outside && entries.any(says_repo)
}

fn says_repo(entry: &SessionEntry) -> bool {
    entry.body().scope() == Scope::Repo
}

/// The snapshots whose transcripts `decide` has to see, those with the most bytes first: the current ones that are
/// longer than the new transcript, so that it can be the beginning of one. There is none when the file is unchanged or
/// has grown.
pub fn to_compare(prepared: &Prepared<'_>, known: &Known<'_>) -> Vec<SnapshotId> {
    let is_here = known.local.iter().any(|one| is_same(prepared, one.body()));
    if is_here || replaces_repo(prepared, known) || missing_content(prepared, known).is_some() {
        return Vec::new();
    }
    let bytes = |manifest: &&Manifest| manifest.body().transcript().bytes();
    let mut longer: Vec<&Manifest> = known.local.iter().collect();
    longer.retain(|manifest| bytes(manifest) > prepared.bytes());
    longer.sort_by_key(|manifest| Reverse(bytes(manifest)));
    let ids = longer.into_iter().map(Manifest::snapshot_id);
    ids.cloned().collect()
}

/// Decides. `longer` are the transcripts of `to_compare`. Those that do not start with the new transcript may be left
/// out, because they make no difference.
pub fn decide(
    prepared: &Prepared<'_>,
    known: &Known<'_>,
    longer: &[Stored<'_>],
) -> Result<Decision, RecordError> {
    // Step 1.
    if known.state.is_some_and(SessionState::purged) {
        return Ok(Decision::Purged);
    }
    // Step 3: no more is needed for a new snapshot than that the scope is another one.
    if replaces_repo(prepared, known) {
        return write(prepared, known);
    }
    // Step 5a.
    let mut local = known.local.iter();
    if let Some(manifest) = local.find(|one| is_same(prepared, one.body())) {
        let snapshot = manifest.snapshot_id().clone();
        let captured = captured(prepared, &snapshot);
        return Ok(Decision::Unchanged {
            snapshot,
            captured: (known.captured != Some(&captured)).then_some(captured),
        });
    }
    if let Some(manifest) = missing_content(prepared, known) {
        let captured = captured(prepared, manifest.snapshot_id());
        return Ok(Decision::Write(Box::new(Writing {
            manifest,
            record: None,
            kept: kept(known, &[]),
            captured,
        })));
    }
    // Step 5b.
    let new = prepared.transcript.as_bytes();
    if let Some(stored) = longer.iter().find(|one| one.transcript.starts_with(new)) {
        return Ok(Decision::Unchanged {
            snapshot: stored.snapshot.clone(),
            captured: None,
        });
    }
    write(prepared, known)
}

/// The scope of a new snapshot: `Mixed` when a current snapshot of the session says so, whether the capture continues it or
/// stands beside it, and whatever the state and the places say by now. The new one can have the same text about another place.
pub fn scope_after(prepared: &Prepared<'_>, known: &Known<'_>) -> Scope {
    let mut entries = known.current().iter().flat_map(|id| known.entries(id));
    match entries.any(|entry| entry.body().scope() == Scope::Mixed) {
        true => Scope::Mixed,
        false => prepared.scope(),
    }
}

/// Steps 6 to 8: a new snapshot.
fn write(prepared: &Prepared<'_>, known: &Known<'_>) -> Result<Decision, RecordError> {
    let mut parts = prepared.parts.clone();
    parts.scope = scope_after(prepared, known);
    let replaced = replaced(prepared, known).into_iter();
    parts.replaces = replaced.take(MAX_REPLACED).collect();
    let manifest = manifest(prepared, SessionBody::new(parts)?)?;
    let snapshot = manifest.snapshot_id();
    let is_known = known.state.is_some_and(|state| {
        !state.entries(snapshot).is_empty() || state.scrubbed().contains(snapshot)
    });
    if is_known {
        let snapshot = snapshot.clone();
        return Ok(Decision::Known { snapshot });
    }
    // Step 8.
    Ok(Decision::Write(Box::new(Writing {
        record: Some(Record::new(Body::Session(manifest.entry().clone()))?),
        kept: kept(known, manifest.body().replaces()),
        captured: captured(prepared, snapshot),
        manifest,
    })))
}

/// True when a snapshot has the transcript of the capture.
fn is_same(prepared: &Prepared<'_>, body: &SessionBody) -> bool {
    let (new, stated) = (&prepared.parts.transcript, body.transcript());
    (new.bytes(), new.sha256()) == (stated.bytes(), stated.sha256())
}

/// The manifest with this body, and with the title and the prompt of the stored transcript.
fn manifest(prepared: &Prepared<'_>, body: SessionBody) -> Result<Manifest, RecordError> {
    Manifest::with_prompt(body, prepared.title.clone(), prepared.prompt.clone())
}

/// The manifest of a current snapshot that has the transcript of the capture and whose content the store lacks. The
/// ledger has all of it but the title and the prompt, which follow from the transcript. Where that does not give the ID of
/// the snapshot, the entry is false or they were made in another way, and nothing can be written under that ID.
fn missing_content(prepared: &Prepared<'_>, known: &Known<'_>) -> Option<Manifest> {
    let entries = known.current().iter().flat_map(|id| known.entries(id));
    entries
        .filter(|entry| is_same(prepared, entry.body()))
        .find_map(|entry| {
            let manifest = manifest(prepared, entry.body().clone()).ok()?;
            (manifest.snapshot_id() == entry.snapshot()).then_some(manifest)
        })
}

/// Whether the capture continues a snapshot that says `repo` of a session that was outside. When there are more than one
/// capture replaces, the next one goes on.
fn replaces_repo(prepared: &Prepared<'_>, known: &Known<'_>) -> bool {
    let is_repo = |id: &SnapshotId| known.entries(id).iter().any(says_repo);
    is_to_be_mixed(prepared.source.is_outside, known.state)
        && replaced(prepared, known).iter().any(is_repo)
}

/// The current snapshots that the capture continues (step 6).
fn replaced(prepared: &Prepared<'_>, known: &Known<'_>) -> BTreeSet<SnapshotId> {
    let stated: Vec<(&SnapshotId, Vec<&TranscriptInfo>)> = known
        .current()
        .iter()
        .map(|id| (id, transcripts(known, id)))
        .collect();
    let lengths = stated
        .iter()
        .flat_map(|(_, of_one)| of_one.iter().map(|info| info.bytes()));
    let digests = prefix::digests(prepared.transcript.as_bytes(), &lengths.collect());
    let by_content = stated
        .iter()
        .filter(|(_, of_one)| of_one.iter().all(|info| is_beginning(info, &digests)))
        .map(|(id, _)| SnapshotId::clone(id));
    let mut replaced: BTreeSet<SnapshotId> = by_content.collect();

    let is_current = |captured: &&Captured| known.current().contains(&captured.snapshot);
    // When the snapshot is the source as it was, what is stated about the one is true of the other.
    if let Some(captured) = known.captured.filter(is_current)
        && captured.plain
        && captured.path == prepared.source.path
        && !replaced.contains(&captured.snapshot)
    {
        let stated = transcripts(known, &captured.snapshot);
        let lengths = stated.iter().map(|info| info.bytes()).collect();
        let digests = prefix::digests(prepared.source.bytes, &lengths);
        if stated.iter().all(|info| is_beginning(info, &digests)) {
            replaced.insert(captured.snapshot.clone());
        }
    }
    replaced
}

/// True when the text whose beginnings have these digests, by their lengths, starts with that transcript.
fn is_beginning(info: &TranscriptInfo, digests: &BTreeMap<u64, String>) -> bool {
    digests.get(&info.bytes()).map(String::as_str) == Some(info.sha256())
}

/// What is stated about the transcript of a current snapshot: by its manifest, which cannot be wrong about it, or else
/// by its entries. When there are several at least one is false, and nobody can say which.
fn transcripts<'k>(known: &Known<'k>, snapshot: &SnapshotId) -> Vec<&'k TranscriptInfo> {
    if let Some(manifest) = known.local(snapshot) {
        return vec![manifest.body().transcript()];
    }
    let entries = known.entries(snapshot).iter();
    entries.map(|entry| entry.body().transcript()).collect()
}

/// The snapshots with content in the store that stay beside a capture which replaces some, sorted.
fn kept(known: &Known<'_>, replaced: &[SnapshotId]) -> Vec<SnapshotId> {
    let ids = known.local.iter().map(Manifest::snapshot_id);
    let mut kept: Vec<SnapshotId> = ids.filter(|id| !replaced.contains(id)).cloned().collect();
    kept.sort();
    kept
}

/// What `captured/` says when the capture gave `snapshot`.
fn captured(prepared: &Prepared<'_>, snapshot: &SnapshotId) -> Captured {
    Captured {
        path: prepared.source.path.to_string(),
        bytes: prepared.source.size,
        modified: prepared.source.settled,
        parts: prepared.source.parts.to_vec(),
        rules: prepared.rules.clone(),
        snapshot: snapshot.clone(),
        plain: prepared.transcript.as_bytes() == prepared.source.bytes,
    }
}
