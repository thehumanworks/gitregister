//! `link` and `unlink`: a person says that a session worked on a commit, or that it did not (REQ-LINK-009).

use register_core::ids::{CommitId, SessionKey, Time};
use register_core::json::Json;
use register_core::ledger::Ledger;
use register_core::plan::{StorePlan, Word};
use register_core::query::{Standing, session_facts};
use register_core::record::RecordError;
use register_host::{Applied, HostError, Layout, LedgerPart, Locked};
use register_render::terminal::Safe;

use crate::advice;
use crate::code::{Code, Commit};
use crate::machine::Machine;
use crate::named::{self, Name};
use crate::output::{Answer, integer};
use crate::place::{StoreState, enter, no_register, open, store_state, take_lock};
use crate::view::{UNKNOWN_CLASSES, commit_json, commit_line, text};

/// How often the ledger is read and the record planned, when other writers without a lock move it meanwhile.
const TRIES: usize = 3;

/// What a person says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Link,
    Unlink,
}

/// What was done.
struct Done {
    /// How many records were written.
    written: usize,
    /// Whether a link counted before.
    was_linked: bool,
    /// Whether the pair was withdrawn before.
    was_withdrawn: bool,
    /// Whether the content of the session was purged.
    is_purged: bool,
    may_be_incomplete: bool,
}

/// The answer of `gitregister link` and of `gitregister unlink`.
pub fn run(
    machine: &mut impl Machine,
    wish: Wish,
    commit: &str,
    session: &str,
    program: &str,
) -> Answer {
    match record(machine, wish, commit, session, program) {
        Ok((commit, session, done)) => answer(wish, &commit, &session, &done),
        Err(problem) => Answer::failed(problem),
    }
}

fn record(
    machine: &mut impl Machine,
    wish: Wish,
    commit: &str,
    session: &str,
    program: &str,
) -> Result<(Commit, SessionKey, Done), String> {
    let of_host = |error: HostError| advice::of_host(&error, program);
    let layout = enter(machine, program)?;
    let state = store_state(machine, &layout).map_err(of_host)?;
    if state == StoreState::Broken {
        return Err(advice::of_broken_store(&layout, program));
    }
    if state == StoreState::Absent && wish == Wish::Unlink {
        // Nothing was recorded here that could be withdrawn.
        return Err(of_host(HostError::NoStore));
    }
    let commit = Code::new(machine, &layout, program)?.one(commit)?;
    let session = named::parse(session, program)?;
    if state == StoreState::Absent {
        // Digits are those of a session that is recorded, and here is none.
        session.among(&Ledger::new(), program)?;
        // Only now, when there is something to write (ARCHITECTURE section 4.1).
        machine.ensure_store().map_err(of_host)?;
    }
    let lock = take_lock(machine, &layout, program)?;
    let written = write(machine, &layout, wish, &commit.id, &session, lock, program);
    // The system releases it when this program ends, if this fails.
    let _ = machine.unlock(&layout.lock());
    // `place::with_register` does not know of a register that this has made.
    if let Some(problem) = no_register(machine, program) {
        return Err(problem);
    }
    let (session, done) = written?;
    Ok((commit, session, done))
}

/// Records what the person says of the session that `name` names, unless the ledger says it already. `lock` is held from
/// before this reads the store.
fn write(
    machine: &mut impl Machine,
    layout: &Layout,
    wish: Wish,
    commit: &CommitId,
    name: &Name,
    lock: Locked,
    program: &str,
) -> Result<(SessionKey, Done), String> {
    let now = Time::new(machine.now() / 1_000_000_000)
        .ok_or("the clock of this machine is wrong, and a record needs the time. Set it right.")?;
    let of_store = |error| advice::of_store(&error, program);
    for _ in 0..TRIES {
        let head = open(machine, layout).ledger_head().map_err(of_store)?;
        let session = &named(machine, layout, head.as_ref(), name, program)?;
        let mut store = open(machine, layout);
        let part = match &head {
            Some(head) => store
                .read_ledger_part(head, std::slice::from_ref(commit), &[session.id().clone()])
                .map_err(of_store)?,
            None => LedgerPart {
                ledger: Ledger::new(),
                has_unknown_classes: false,
            },
        };
        let ledger = &part.ledger;
        let records = match wish {
            Wish::Link => ledger.plan_link(commit, session, now),
            Wish::Unlink => {
                let void = ledger.plan_unlink(commit, session, now);
                void.map(|record| record.into_iter().collect())
            }
        };
        let records = records.map_err(|error| refused(error, program))?;
        let before = ledger.pair(commit, session);
        let facts = session_facts(ledger, session);
        let done = Done {
            written: records.len(),
            was_linked: !before.links().is_empty(),
            was_withdrawn: before.withdrawn(),
            is_purged: matches!(facts.standing, Standing::Purged { .. }),
            may_be_incomplete: part.has_unknown_classes || ledger.unknown_format() > 0,
        };
        if records.is_empty() {
            return Ok((session.clone(), done));
        }
        let plan = StorePlan::records(head, now, Word::Records, records);
        match store.apply(&plan, lock).map_err(of_store)? {
            Applied::Done(_) => return Ok((session.clone(), done)),
            Applied::Moved => {}
        }
    }
    Err(format!(
        "the register was changed {TRIES} times by others meanwhile, and nothing was recorded. Run the command again."
    ))
}

/// The session that is meant, by the ledger at `head`. Only digits need a look at it.
fn named(
    machine: &mut impl Machine,
    layout: &Layout,
    head: Option<&CommitId>,
    name: &Name,
    program: &str,
) -> Result<SessionKey, String> {
    let (Name::Digits(_), Some(head)) = (name, head) else {
        return name.among(&Ledger::new(), program);
    };
    let ledger = named::whole_ledger(&mut open(machine, layout), head);
    match ledger.map_err(|error| advice::of_store(&error, program))? {
        Some(ledger) => name.among(&ledger, program),
        None => name.among_captured(machine, layout, head, program),
    }
}

fn refused(error: RecordError, program: &str) -> String {
    format!(
        "the record cannot be made, and nothing was written: {error}. Check the clock of this machine and the records of the pair with '{program} show --all'."
    )
}

fn answer(wish: Wish, commit: &Commit, session: &SessionKey, done: &Done) -> Answer {
    let is_new = done.written > 0;
    let (result, to) = match (wish, is_new) {
        (Wish::Link, true) if done.was_withdrawn => ("linked again", "to"),
        (Wish::Link, true) => ("linked", "to"),
        (Wish::Link, false) => ("already linked", "to"),
        (Wish::Unlink, true) => ("withdrawn", "from"),
        (Wish::Unlink, false) => ("already withdrawn", "from"),
    };
    let mut line = format!(
        "{result}  {}  {to} {}",
        session.as_str(),
        commit_line(commit)
    );
    if wish == Wish::Unlink && is_new && !done.was_linked {
        line.push_str(
            "  (they were not linked, and nothing that is observed later will link them)",
        );
    }
    if done.is_purged {
        line.push_str("  (the content of the session was purged)");
    }
    let mut lines = vec![line];
    if done.may_be_incomplete {
        lines.push(UNKNOWN_CLASSES.to_string());
    }
    let session = vec![
        ("key".to_string(), text(session.as_str())),
        ("id".to_string(), text(session.id().as_str())),
    ];
    let json = [
        ("result", text(result)),
        ("commit", Json::Object(commit_json(commit))),
        ("session", Json::Object(session)),
        ("wasLinked", Json::Bool(done.was_linked)),
        ("recordsWritten", integer(done.written as u64)),
        ("sessionPurged", Json::Bool(done.is_purged)),
        ("mayBeIncomplete", Json::Bool(done.may_be_incomplete)),
    ];
    Answer {
        json: json.map(|(name, value)| (name.to_string(), value)).into(),
        ..Answer::done(lines.iter().map(|line| Safe::escape(line)).collect())
    }
}
