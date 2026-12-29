//! `transcript --fetch`: a session that only others captured is asked for at the remotes, one after the other (ARCHITECTURE
//! section 5.5, "A transcript that is not here"). The clone is looked at first, so this runs only when something is missing.

use register_core::check::SnapshotState;
use register_core::event::RemoteName;
use register_core::ids::SessionKey;
use register_core::sync::demand::{Refused, order};
use register_host::{Layout, LedgerPart, Locked};

use super::bring::{Bringing, Reply};
use super::missing::{elsewhere, nobody_asked, not_got, without_locks};
use super::told::Told;
use super::{Asked, Lacks, find};
use crate::machine::Machine;
use crate::output::{Answer, Status};
use crate::place::{open, still_there, take_lock};
use crate::sync::left;
use crate::sync::settings::Settings;
use crate::{advice, config};

/// A remote that is enabled for `fetch`, and whether its ledger, as this clone has it, names the session.
type Known = (RemoteName, bool);

/// The answer without the option, when the transcript is not here: who may have it. None when there is nobody to ask.
pub(super) fn who_has_it(
    machine: &mut impl Machine,
    layout: &Layout,
    lacks: &Lacks,
    asked: &Asked<'_>,
    program: &str,
) -> Result<Option<Answer>, String> {
    let remotes = remotes(machine, layout, &lacks.session, program)?;
    if remotes.is_empty() {
        return Ok(None);
    }
    let missing = elsewhere(&lacks.session, &remotes, asked.snapshot, program);
    Ok(Some(missing.answer(&lacks.session)))
}

fn remotes(
    machine: &mut impl Machine,
    layout: &Layout,
    session: &SessionKey,
    program: &str,
) -> Result<Vec<Known>, String> {
    let settings = Settings::read(machine).map_err(|error| advice::of_host(&error, program))?;
    let fetched = settings.fetched();
    if fetched.is_empty() {
        return Ok(Vec::new());
    }
    let mut store = open(machine, layout);
    let kept = store.remotes();
    let kept = kept.map_err(|error| advice::of_store(&error, program))?;
    let ids = [session.id().clone()];
    let known = fetched.into_iter().map(|remote| {
        let ledger = kept
            .get(remote.as_str())
            .and_then(|kept| kept.ledger.as_ref());
        // It only decides whom to ask first. When it cannot be read, the look at that remote says why.
        let part = ledger.and_then(|head| store.read_ledger_part(head, &[], &ids).ok());
        // Only the records about this session were read.
        let names = |part: LedgerPart| part.ledger.records_under("sessions/").next().is_some();
        let knows = part.is_some_and(names);
        (remote, knows)
    });
    Ok(known.collect())
}

/// Asks the remotes until one has what `lacks` names, and gives the answer of `transcript` then.
pub(super) fn fetch(
    machine: &mut impl Machine,
    layout: &Layout,
    asked: &Asked<'_>,
    lacks: Lacks,
    program: &str,
) -> Result<Answer, String> {
    let mut told = Told::default();
    let answer = ask(machine, layout, asked, lacks, &mut told, program);
    finish(machine, layout, told, answer, program)
}

/// The diagnostics of the fetch, including any removal it has to finish.
fn finish(
    machine: &mut impl Machine,
    layout: &Layout,
    told: Told,
    answer: Result<Answer, String>,
    program: &str,
) -> Result<Answer, String> {
    // Nothing more is said of a register that went meanwhile.
    still_there(machine, program)?;
    let mut answer = answer.unwrap_or_else(Answer::failed);
    // What the command could not do beside that. It is said whatever came of the transcript, and the command did not end well.
    let mut undone: Vec<String> = answer.problem.take().into_iter().chain(told.left).collect();
    if told.has_tombstones {
        // A purge that came with the ledger of a remote is this clone's to finish too.
        let mut of_purges = Answer::done(Vec::new());
        let looked = left::tell(machine, layout, Vec::new(), &mut of_purges, program);
        undone.extend(of_purges.notes);
        undone.extend(looked.err());
    }
    if !undone.is_empty() {
        answer.status = Status::Failed;
        answer.problem = Some(undone.join(" "));
    }
    answer.notes = [told.said, told.notes, answer.notes].concat();
    answer.git = told.git;
    Ok(answer)
}

fn ask(
    machine: &mut impl Machine,
    layout: &Layout,
    asked: &Asked<'_>,
    mut lacks: Lacks,
    told: &mut Told,
    program: &str,
) -> Result<Answer, String> {
    let session = lacks.session.clone();
    // A ledger that comes can have another session with the digits that were given.
    let asked = Asked {
        session: session.as_str(),
        ..*asked
    };
    let done = ask_until(machine, layout, &session, told, program, |machine| {
        let found = find(machine, layout, &asked, program)?;
        match found.lacks {
            Some(still) => {
                lacks = still;
                Ok(None)
            }
            None => Ok(Some(found.answer)),
        }
    })?;
    let missing = match done {
        End::Found(answer) => return Ok(answer),
        End::NoLock => without_locks(&lacks, program),
        End::Nobody => nobody_asked(&lacks, program),
        End::Exhausted(_) => not_got(&lacks, &std::mem::take(&mut told.said), program),
    };
    Ok(missing.answer(&session))
}

/// Asks until the session has all the current snapshots that the policy needs. All are checked again afterwards.
pub(crate) fn for_policy<M: Machine>(
    machine: &mut M,
    layout: &Layout,
    session: &SessionKey,
    program: &str,
    complete: impl FnMut(&mut M) -> Result<Option<()>, String>,
) -> Result<(SnapshotState, Vec<String>), String> {
    let mut told = Told::default();
    let result = ask_until(machine, layout, session, &mut told, program, complete);
    let mut diagnostics = finish(machine, layout, told, Ok(Answer::done(Vec::new())), program)?;
    if let Some(problem) = diagnostics.problem {
        return Err(problem);
    }
    let state = match result? {
        End::Exhausted(state) => state,
        End::Found(()) => SnapshotState::NotHere,
        End::Nobody => {
            diagnostics.notes.push(format!(
                "No remote is enabled for fetch. Run '{program} fetch <remote>' first."
            ));
            SnapshotState::RemoteNotReached
        }
        End::NoLock => {
            diagnostics.notes.push(
                "This file system has no locks, so no transcript can be fetched.".to_string(),
            );
            SnapshotState::RemoteNotReached
        }
    };
    Ok((state, diagnostics.notes))
}

enum End<T> {
    Found(T),
    NoLock,
    Nobody,
    Exhausted(SnapshotState),
}

/// The two commands ask the same remotes with the same limits and lock, and differ in what is enough to stop.
fn ask_until<M: Machine, T>(
    machine: &mut M,
    layout: &Layout,
    session: &SessionKey,
    told: &mut Told,
    program: &str,
    mut found: impl FnMut(&mut M) -> Result<Option<T>, String>,
) -> Result<End<T>, String> {
    let remotes = order(remotes(machine, layout, session, program)?);
    if remotes.is_empty() {
        return Ok(End::Nobody);
    }
    let lock = take_lock(machine, layout, program)?;
    // The system releases it when this program ends, if this fails.
    let _ = machine.unlock(&layout.lock());
    if lock == Locked::Unsupported {
        return Ok(End::NoLock);
    }
    let config = config::read(machine).map_err(|error| advice::of_config(&error, program))?;
    let mut missing = SnapshotState::NoRemoteHasIt;
    for remote in &remotes {
        let bringing = Bringing {
            layout,
            remote,
            session,
            max_bytes: config.max_bytes as u64,
            program,
        };
        let brought = bringing.bring(machine, told);
        // Nothing more is asked for a register that went meanwhile.
        still_there(machine, program)?;
        let Some(reply) = brought? else {
            return Ok(End::NoLock);
        };
        if let Some(answer) = found(machine)? {
            return Ok(End::Found(answer));
        }
        // A remote that could not be reached might have it. A transcript found damaged is a certain failure.
        missing = match (&reply, missing) {
            (_, SnapshotState::Damaged)
            | (
                Reply::Refused(
                    Refused::WrongTranscript | Refused::WrongManifest | Refused::NotASession,
                ),
                _,
            ) => SnapshotState::Damaged,
            (Reply::Refused(Refused::NewerFormat), _) => SnapshotState::NewerFormat,
            (Reply::Refused(_) | Reply::Failed(_), _) => SnapshotState::RemoteNotReached,
            _ => missing,
        };
        told.said
            .push(format!("{}: {}", remote.as_str(), reply.words()));
    }
    Ok(End::Exhausted(missing))
}
