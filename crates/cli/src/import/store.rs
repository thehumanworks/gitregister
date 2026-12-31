//! Reading what the store knows of a session, and writing what the decision says.

use std::collections::BTreeMap;
use std::slice::from_ref;

use register_core::capture::{
    Captured, Decision, Prepared, Stored as StoredTranscript, Writing, decide, scope_after,
    to_compare,
};
use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId, Time};
use register_core::ledger::{Ledger, SessionState};
use register_core::plan::PlanError;
use register_core::record::{Manifest, Scope};
use register_core::session_tree::{MAX_SNAPSHOTS, SessionTreeProblem};
use register_host::{Applied, Host, Layout, LedgerPart, Locked, Store, StoreError};

use super::tree::{Compared, Tree};
use super::{Asked, Content, Outcome, Report};
use crate::advice;
use crate::drain::tell_commits;
use crate::machine::Machine;
use crate::place::open;

/// How often the store is read and the capture decided, when other writers without a lock move it meanwhile.
const TRIES: usize = 3;

/// What was done.
pub struct Stored {
    pub report: Report,
    /// The new state file.
    pub captured: Option<Captured>,
}

/// What the ledger and the store know of a session.
struct Seen {
    head: Option<CommitId>,
    part: LedgerPart,
    state: Option<SessionState>,
    tree: Tree,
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
        tree: Tree::default(),
    };
    if seen.state.as_ref().is_some_and(SessionState::purged) {
        return Ok(seen);
    }
    let Some(key) = key.or(seen.state.as_ref().map(SessionState::session)) else {
        return Ok(seen);
    };
    seen.tree = Tree::read(store, key, &seen.part.ledger)?;
    Ok(seen)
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
    let manifest = seen
        .tree
        .known(seen.state.as_ref(), None)
        .local(&captured.snapshot)?;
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

    let wanted = to_compare(prepared, &seen.tree.known(seen.state.as_ref(), captured));
    let compared = seen.tree.compare(&mut store, prepared, wanted);
    let longer = match compared.map_err(failed)? {
        Compared::Longer(snapshot, transcript) => Some((snapshot, transcript)),
        Compared::None => None,
        Compared::Gone => return Ok(None),
    };
    let longer = longer
        .as_ref()
        .map(|(snapshot, transcript)| StoredTranscript {
            snapshot,
            transcript,
        });

    let known = seen.tree.known(seen.state.as_ref(), captured);
    let decision = decide(prepared, &known, longer.as_slice()).map_err(|error| {
        format!(
            "the capture of {} cannot be recorded, and nothing was stored: {error}.",
            session.as_str()
        )
    })?;
    // `captured/` is written with the lock only, so without one nothing is hidden from a drain.
    let is_news = |new: &Captured| {
        let old = captured.map(|captured| &captured.snapshot);
        lock == Locked::Held && old != Some(&new.snapshot)
    };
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
            if state.as_ref().is_some_and(is_news) {
                tell(machine, layout, program)?;
            }
            without_writing(outcome, content, state)
        }
        Decision::Known { snapshot } => {
            let scope = scope_after(prepared, &known);
            let content = Content::new(prepared, snapshot, scope);
            without_writing(Outcome::Known, Some(content), None)
        }
        Decision::Write(writing) => {
            let kept = seen.tree.kept(&writing).ok_or_else(|| {
                format!(
                    "a snapshot of {} has gone while it was read. Run the command again.",
                    session.as_str()
                )
            })?;
            let plan = writing
                .plan(prepared, seen.head.clone(), at, seen.tree.old.clone(), kept)
                .map_err(|error| refused(&error, session, program))?;
            if is_news(&writing.captured) {
                tell(machine, layout, program)?;
            }
            match open(machine, layout).apply(&plan, lock).map_err(failed)? {
                Applied::Moved => Ok(None),
                Applied::Done(_) => Ok(Some(written(&seen, prepared, *writing))),
            }
        }
    }
}

/// Tells the commits that wait of this capture, before it is stored.
fn tell(machine: &mut impl Machine, layout: &Layout, program: &str) -> Result<(), String> {
    let told = tell_commits(machine, layout, |machine, path, bytes| {
        machine.write_file_atomic(path, bytes)
    });
    told.map_err(|error| {
        let error = advice::of_host(&error, program);
        format!("the commits that wait for this session could not be told of it, and nothing was stored: {error}")
    })
}

fn written(seen: &Seen, prepared: &Prepared<'_>, writing: Writing) -> Stored {
    let Writing {
        manifest,
        record,
        captured,
        ..
    } = writing;
    let is_new = record.is_some();
    let scope = manifest.body().scope();
    let content = Content::new(prepared, manifest.snapshot_id().clone(), scope);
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

    /// What a capture is about, which is or would be `snapshot` with this scope.
    fn new(prepared: &Prepared<'_>, snapshot: SnapshotId, scope: Scope) -> Content {
        let mut kinds: BTreeMap<&'static str, u64> = BTreeMap::new();
        for one in prepared.found() {
            *kinds.entry(one.kind).or_default() += 1;
        }
        Content {
            snapshot,
            bytes: prepared.bytes(),
            redactions: prepared.found().len() as u64,
            kinds: Some(kinds.into_iter().collect()),
            scope,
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
fn refused(error: &PlanError, session: &SessionKey, program: &str) -> String {
    let next = match error {
        PlanError::TooManySnapshots => {
            return format!(
                "{} has {MAX_SNAPSHOTS} captures that stand beside each other, the most that a session can have, and this one is not stored. Import it as a new session. To check whether redacting the existing captures again could free space, run '{program} scrub --dry-run <session>'.",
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
