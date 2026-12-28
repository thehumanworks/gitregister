//! `transcript --fetch`: a session that only others captured is asked for at the remotes, one after the other (ARCHITECTURE
//! section 5.5, "A transcript that is not here"). The clone is looked at first, so this runs only when something is missing.

use register_core::event::RemoteName;
use register_core::ids::SessionKey;
use register_core::sync::demand::order;
use register_host::{Layout, LedgerPart, Locked};

use super::bring::Bringing;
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
    let remotes = order(remotes(machine, layout, &session, program)?);
    if remotes.is_empty() {
        return Ok(nobody_asked(&lacks, program).answer(&session));
    }
    let lock = take_lock(machine, layout, program)?;
    // The system releases it when this program ends, if this fails.
    let _ = machine.unlock(&layout.lock());
    if lock == Locked::Unsupported {
        return Ok(without_locks(&lacks, program).answer(&session));
    }
    let config = config::read(machine).map_err(|error| advice::of_config(&error, program))?;
    // A ledger that comes can have another session with the digits that were given.
    let asked = Asked {
        session: session.as_str(),
        ..*asked
    };
    for remote in &remotes {
        let bringing = Bringing {
            layout,
            remote,
            session: &session,
            max_bytes: config.max_bytes as u64,
            program,
        };
        let brought = bringing.bring(machine, told);
        // Nothing more is asked for a register that went meanwhile.
        still_there(machine, program)?;
        let Some(words) = brought? else {
            return Ok(without_locks(&lacks, program).answer(&session));
        };
        let found = find(machine, layout, &asked, program)?;
        match found.lacks {
            Some(still) => lacks = still,
            None => return Ok(found.answer),
        }
        told.said.push(format!("{}: {words}", remote.as_str()));
    }
    // They are a part of the answer then.
    let said = std::mem::take(&mut told.said);
    Ok(not_got(&lacks, &said, program).answer(&session))
}
