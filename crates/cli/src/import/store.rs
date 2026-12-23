//! Reading what the store knows of a session, and writing what the decision says.

use std::collections::BTreeMap;
use std::slice::from_ref;
use std::time::Duration;

use register_core::capture::{
    Captured, Decision, Known, Prepared, Stored as StoredTranscript, Writing, decide, to_compare,
};
use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId, Time};
use register_core::ledger::{Ledger, SessionState};
use register_core::plan::PlanError;
use register_core::record::Manifest;
use register_core::session_tree::{MAX_SNAPSHOTS, SessionTreeProblem};
use register_host::{
    Applied, Host, Layout, LedgerPart, Limits, Locked, SessionManifests, Store, StoreError,
};

use super::{Asked, Content, Outcome, Report};
use crate::advice;
use crate::machine::Machine;

/// How often the lock is asked for, and how long to wait between two times: ten seconds in all.
const LOCK_TRIES: usize = 200;
const LOCK_PAUSE: Duration = Duration::from_millis(50);

/// How often the store is read and the capture decided, when other writers without a lock move it meanwhile.
const TRIES: usize = 3;

/// What was done.
pub struct Stored {
    pub report: Report,
    /// The new state file.
    pub captured: Option<Captured>,
}

/// Takes the lock of the store, or gives up after a while.
pub fn take_lock(machine: &mut impl Machine, path: &str, program: &str) -> Result<Locked, String> {
    for attempt in 0..LOCK_TRIES {
        if attempt > 0 {
            machine.pause(LOCK_PAUSE);
        }
        match machine.try_lock(path) {
            Ok(Locked::Busy) => {}
            Ok(lock) => return Ok(lock),
            Err(error) => return Err(advice::of_host(&error, program)),
        }
    }
    Err("another gitregister command is running; try again.".to_string())
}

/// What the ledger and the store know of a session.
struct Seen {
    head: Option<CommitId>,
    part: LedgerPart,
    state: Option<SessionState>,
    /// The commit of the session ref, which can be one that is not valid.
    old: Option<CommitId>,
    /// The manifests, when the tree is valid.
    manifests: Option<SessionManifests>,
    /// Those of the current snapshots.
    local: Vec<Manifest>,
}

/// `key` is that of the session, unless only the ledger can say it.
fn see<H: Host>(
    store: &mut Store<'_, H>,
    session: &SessionId,
    key: Option<&SessionKey>,
) -> Result<Seen, StoreError> {
    let head = store.ledger_head()?;
    let part = match &head {
        Some(head) => store.read_ledger_part(head, &[], from_ref(session))?,
        None => LedgerPart {
            ledger: Ledger::new(),
            has_unknown_classes: false,
        },
    };
    let mut states = part.ledger.sessions().into_iter();
    let state = states.find(|state| state.session().id() == session);
    let mut seen = Seen {
        head,
        part,
        state,
        old: None,
        manifests: None,
        local: Vec::new(),
    };
    if seen.state.as_ref().is_some_and(SessionState::purged) {
        return Ok(seen);
    }
    let Some(key) = key.or(seen.state.as_ref().map(SessionState::session)) else {
        return Ok(seen);
    };
    match store.read_session(key) {
        Ok(Some(manifests)) => {
            let judged = manifests.judge(&seen.part.ledger);
            let current = judged.used.iter().chain(&judged.mismatched);
            let local = current.filter_map(|id| manifests.manifest(id));
            seen.local = local.cloned().collect();
            seen.old = Some(manifests.commit().clone());
            seen.manifests = Some(manifests);
        }
        Ok(None) => {}
        Err(error) => seen.old = Some(replaceable(error)?),
    }
    Ok(seen)
}

/// The commit of a session tree that holds nothing of use and is replaced by a tree that is written (FORMATS section 4,
/// "Invalid trees").
fn replaceable(error: StoreError) -> Result<CommitId, StoreError> {
    match error {
        StoreError::Session { commit, error } if error.problem != SessionTreeProblem::Newer => {
            Ok(commit)
        }
        StoreError::SessionCommit { commit } => Ok(commit),
        error => Err(error),
    }
}

/// The store with room for every transcript that Git can hand over. The limit of the user is for new ones: an old one
/// that is over it has to be read and not taken for damage.
fn open<'h, H: Host>(host: &'h mut H, layout: &Layout) -> Store<'h, H> {
    let limits = Limits {
        transcript_bytes: u64::MAX,
        ..Limits::default()
    };
    Store::new(host, layout, limits)
}

/// The report about an unchanged file, when the snapshot that it gave is still current, its content is here and it is
/// what was asked for. It takes no lock. Whatever is wrong is left to the whole way.
pub fn still_there(
    machine: &mut impl Machine,
    layout: &Layout,
    session: &SessionId,
    captured: &Captured,
    asked: &Asked<'_>,
) -> Option<Report> {
    let seen = see(&mut open(machine, layout), session, None).ok()?;
    let manifest = known(&seen, None).local(&captured.snapshot)?;
    let body = manifest.body();
    let is_as_asked = |asked: Option<&str>, stated| asked.is_none_or(|asked| asked == stated);
    if !is_as_asked(asked.provider, body.session().provider())
        || !is_as_asked(asked.format, body.transcript().format())
    {
        return None;
    }
    let content = Content::of(manifest);
    Some(report(
        &seen,
        body.session(),
        Outcome::Unchanged,
        Some(content),
    ))
}

fn known<'s>(seen: &'s Seen, captured: Option<&'s Captured>) -> Known<'s> {
    Known {
        state: seen.state.as_ref(),
        local: &seen.local,
        captured,
    }
}

/// Decides what to do with a capture and does it. `lock` is held from before this reads the store.
pub fn store(
    machine: &mut impl Machine,
    layout: &Layout,
    prepared: &Prepared<'_>,
    captured: Option<&Captured>,
    lock: Locked,
    program: &str,
) -> Result<Stored, String> {
    for _ in 0..TRIES {
        if let Some(stored) = try_once(machine, layout, prepared, captured, lock, program)? {
            return Ok(stored);
        }
    }
    Err(format!(
        "the register was changed {TRIES} times by others while the transcript was stored, and it is not stored. Run the command again."
    ))
}

/// None when somebody else changed the store meanwhile.
fn try_once(
    machine: &mut impl Machine,
    layout: &Layout,
    prepared: &Prepared<'_>,
    captured: Option<&Captured>,
    lock: Locked,
    program: &str,
) -> Result<Option<Stored>, String> {
    let session = prepared.session();
    let now = machine.now() / 1_000_000_000;
    let at = Time::new(now)
        .ok_or("the clock of this machine is wrong, and a record needs the time. Set it right.")?;
    let mut store = open(machine, layout);
    let failed = |error: StoreError| of_store(&error, session, program);
    let mut seen = see(&mut store, session.id(), Some(session)).map_err(failed)?;

    let mut longer = None;
    for snapshot in to_compare(prepared, &known(&seen, captured)) {
        match store.read_session_content(session, Some(&snapshot)) {
            Ok(Some(content)) => {
                let transcript = content.transcript().unwrap_or_default();
                if transcript.starts_with(prepared.transcript().as_bytes()) {
                    longer = Some((snapshot, transcript.to_vec()));
                    break;
                }
            }
            Ok(None) => return Ok(None),
            // A transcript is not the one that its manifest describes, so the whole tree is of no use.
            Err(error) => {
                seen.old = Some(replaceable(error).map_err(failed)?);
                seen.manifests = None;
                seen.local.clear();
                break;
            }
        }
    }
    let longer = longer
        .as_ref()
        .map(|(snapshot, transcript)| StoredTranscript {
            snapshot,
            transcript,
        });

    let known = known(&seen, captured);
    let decision = decide(prepared, &known, longer.as_slice()).map_err(|error| {
        format!(
            "the capture of {} cannot be recorded, and nothing was stored: {error}.",
            session.as_str()
        )
    })?;
    let without_writing = |outcome, content, captured| {
        let report = report(&seen, session, outcome, content);
        Ok(Some(Stored { report, captured }))
    };
    match decision {
        Decision::Purged => without_writing(Outcome::Purged, None, None),
        Decision::Unchanged {
            snapshot,
            captured: state,
        } => {
            let outcome = match longer {
                Some(_) => Outcome::Shorter,
                None => Outcome::Unchanged,
            };
            let content = known.local(&snapshot).map(Content::of);
            without_writing(outcome, content, state)
        }
        Decision::Known { snapshot } => {
            let content = Content::new(prepared, snapshot);
            without_writing(Outcome::Known, Some(content), None)
        }
        Decision::Write(writing) => {
            let kept = writing.kept.iter().map(|id| {
                let manifests = seen.manifests.as_ref();
                manifests.and_then(|manifests| manifests.kept(id))
            });
            // The decision keeps only what it was given, and that came from the same manifests.
            let kept = kept.collect::<Option<Vec<_>>>().ok_or_else(|| {
                format!(
                    "a snapshot of {} has gone while it was read. Run the command again.",
                    session.as_str()
                )
            })?;
            let plan = writing
                .plan(prepared, seen.head.clone(), at, seen.old.clone(), kept)
                .map_err(|error| refused(&error, session))?;
            match store.apply(&plan, lock).map_err(failed)? {
                Applied::Moved => Ok(None),
                Applied::Done(_) => Ok(Some(written(&seen, prepared, *writing))),
            }
        }
    }
}

fn written(seen: &Seen, prepared: &Prepared<'_>, writing: Writing) -> Stored {
    let Writing {
        manifest,
        record,
        captured,
        ..
    } = writing;
    let is_new = record.is_some();
    let content = Content::new(prepared, manifest.snapshot_id().clone());
    let outcome = match is_new {
        true => Outcome::Captured,
        false => Outcome::Completed,
    };
    let mut report = report(seen, prepared.session(), outcome, Some(content));
    if is_new {
        report.replaces = manifest.body().replaces().to_vec();
        report.current = (report.current + 1).saturating_sub(report.replaces.len());
    }
    Stored {
        report,
        captured: Some(captured),
    }
}

fn report(seen: &Seen, session: &SessionKey, outcome: Outcome, content: Option<Content>) -> Report {
    let state = seen.state.as_ref();
    Report {
        outcome,
        session: session.as_str().to_string(),
        content,
        replaces: Vec::new(),
        current: state.map_or(0, |state| state.current().len()),
        may_be_incomplete: seen.part.has_unknown_classes || seen.part.ledger.unknown_format() > 0,
        skipped_env: Vec::new(),
        problem: None,
    }
}

impl Content {
    /// What a stored snapshot is about.
    fn of(manifest: &Manifest) -> Content {
        let body = manifest.body();
        Content {
            snapshot: manifest.snapshot_id().clone(),
            bytes: body.transcript().bytes(),
            redactions: body.stats().redactions(),
            kinds: None,
            scope: body.scope(),
        }
    }

    /// What a capture is about, which is or would be `snapshot`.
    fn new(prepared: &Prepared<'_>, snapshot: SnapshotId) -> Content {
        let mut kinds: BTreeMap<&'static str, u64> = BTreeMap::new();
        for one in prepared.found() {
            *kinds.entry(one.kind).or_default() += 1;
        }
        Content {
            snapshot,
            bytes: prepared.bytes(),
            redactions: prepared.found().len() as u64,
            kinds: Some(kinds.into_iter().collect()),
            scope: prepared.scope(),
        }
    }
}

/// The words for a failure of the store while a session is captured.
fn of_store(error: &StoreError, session: &SessionKey, program: &str) -> String {
    match error {
        StoreError::Session { error, .. } if error.problem == SessionTreeProblem::Newer => format!(
            "a newer version of gitregister wrote {} in this register, and this version cannot add to it. Nothing was stored; update gitregister.",
            session.as_str()
        ),
        error => advice::of_store(error, program),
    }
}

/// The words for a plan that cannot be made.
fn refused(error: &PlanError, session: &SessionKey) -> String {
    let next = match error {
        PlanError::TooManySnapshots => {
            return format!(
                "{} has {MAX_SNAPSHOTS} captures that stand beside each other, the most that a session can have, and this one is not stored. Import it as a new session, or remove captures that are not needed with `scrub`, which a later version of gitregister has.",
                session.as_str()
            );
        }
        PlanError::Session(_) => "This is a bug of gitregister; please report it.",
        PlanError::NoSnapshot => "This is a bug of gitregister; please report it.",
        PlanError::SessionTwice => "This is a bug of gitregister; please report it.",
        PlanError::NoName => "This is a bug of gitregister; please report it.",
    };
    format!(
        "the capture of {} was refused, and nothing was stored: {error}. {next}",
        session.as_str()
    )
}
