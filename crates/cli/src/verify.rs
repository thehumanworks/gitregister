//! `verify`: whether what is recorded can be believed (ARCHITECTURE section 5.8). It changes nothing but the note about
//! the commit up to which everything was good, after which the next check begins, and the published commits whose
//! signatures were accepted.

mod show;
mod signatures;

use register_core::ids::CommitId;
use register_core::verify::{
    Contents, History, Outcome, Reason, StateFile, Structure, Verified, is_verified,
};
use register_host::{Earlier, Host, Layout, Limits, Store, StoreError};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::LEDGER_REF;

use crate::advice;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::enter_store;
use signatures::Looked;
pub(crate) use signatures::histories;

/// What the person asks for.
pub struct Asked {
    /// Everything is looked at, also what an earlier check found good.
    pub is_full: bool,
    /// The signatures are looked at, whatever the configuration says.
    pub needs_signatures: bool,
}

/// Where the check began.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Since {
    /// After this commit, up to which everything was good before.
    Last(CommitId),
    /// At the first commit.
    Start(Why),
}

/// Why everything was checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    Asked,
    /// There is no note about an earlier check that found nothing wrong.
    First,
    /// The note cannot be read.
    Damaged,
    /// The note is one of a newer version.
    Newer,
    /// The store does not have the commit in the note.
    Absent,
    /// The commit in the note is not one of the history.
    Elsewhere,
    /// The files of the commit in the note cannot be read.
    Unreadable,
}

/// Everything that `verify` says.
struct Report<'r> {
    structure: &'r Structure,
    history: &'r History,
    since: &'r Since,
    /// Whether it could be noted up to where everything was good.
    is_noted: bool,
    signatures: &'r Looked,
    content: &'r Contents<'r>,
    layout: &'r Layout,
    /// What could not be found out, and what to do about it.
    problem: Option<String>,
}

/// The answer of `gitregister verify`.
pub fn run(machine: &mut impl Machine, asked: &Asked, program: &str) -> Answer {
    match verify(machine, asked, program) {
        Ok(answer) => answer,
        Err(problem) => Answer::failed(problem),
    }
}

fn verify(machine: &mut impl Machine, asked: &Asked, program: &str) -> Result<Answer, String> {
    let layout = enter_store(machine, program)?;
    let of_store = |error: StoreError| advice::of_unreadable_store(&error, &layout, program);
    let path = state_path(&layout);
    let read = machine.read_file(&path, MAX_CANONICAL_BYTES as u64);
    let note = match &read {
        Ok(bytes) => Some(Verified::parse(bytes)),
        Err(error) if error.is_not_found() => None,
        Err(_) => Some(StateFile::Damaged),
    };
    let known = match &note {
        Some(StateFile::Known(known)) => Some(known),
        _ => None,
    };
    let of_signatures = match asked.needs_signatures {
        true => signatures::asked_for(machine, program),
        false => signatures::asked(machine, program),
    };

    let mut store = Store::new(machine, &layout, Limits::default());
    // From here on only commits are read, and they do not change.
    let heads = store.heads().map_err(of_store)?;
    let mut since = Since::Start(Why::Asked);
    let structure = match &heads.ledger {
        Err(lost) => Structure::unreadable(LEDGER_REF, *lost),
        Ok(None) => Structure::without_ledger(),
        Ok(Some(head)) => {
            if !asked.is_full {
                since = begin(&mut store, note.as_ref(), head).map_err(of_store)?;
            }
            let structure = store.check_ledger(head, since.commit()).map_err(of_store)?;
            if since.commit().is_some() && !structure.is_since() {
                since = Since::Start(Why::Unreadable);
            }
            structure
        }
    };
    let mut content = Contents::new(&structure);
    let checked = store.check_sessions(&heads, &mut content);
    checked.map_err(of_store)?;
    let head = heads.ledger.as_ref().ok().and_then(Option::as_ref);
    let history = match (head, structure.without()) {
        (Some(head), None) => {
            let checked = store.check_history(head, since.commit());
            checked.map_err(of_store)?
        }
        (_, reason) => History::without_ledger(reason.unwrap_or(Reason::NothingRecorded)),
    };

    let earlier = known.filter(|_| !asked.is_full);
    let looked = signatures::look(&mut store, of_signatures, earlier, program);
    let looked = looked.map_err(of_store)?;
    let problem = looked.problem(&layout, program);

    let is_ours = note.as_ref().is_some_and(|note| *note != StateFile::Newer);
    let outcomes = [structure.outcome(), history.outcome(), content.outcome()];
    // What was good is damaged now, so the next check begins at the start again and does not pass over it.
    let is_lost = since.commit().is_none() && outcomes.contains(&Outcome::Fail);
    if is_lost && is_ours {
        let _ = machine.remove_file(&path);
    }
    let is_good = is_verified(structure.outcome(), history.outcome(), content.outcome());
    let commit = match is_good {
        true => head,
        // Without the ledger nothing is noted, and what is noted of it stays with the signatures of today.
        false => known.filter(|_| !is_lost).map(|known| &known.commit),
    };
    let (signed, signed_from) = match looked.found.outcome() {
        // Only what this check began from, so that the note does not grow and a remote that is gone leaves it.
        Outcome::Pass | Outcome::NotChecked(Reason::NothingPublished) => {
            (looked.published.clone(), looked.from.clone())
        }
        // The next check says it again: a plain one because it begins where this one did, a full one because it begins at
        // the start.
        Outcome::Fail if asked.is_full => Default::default(),
        // The two belong together, whatever is left out now.
        Outcome::Fail | Outcome::NotChecked(_) => known
            .map(|known| (known.signed.clone(), known.signed_from.clone()))
            .unwrap_or_default(),
    };
    // What a newer version wrote is not replaced.
    let commit = commit.filter(|_| note != Some(StateFile::Newer)).cloned();
    let new = commit.map(|commit| Verified {
        commit,
        signed,
        signed_from,
    });
    let new = new.and_then(|new| new.encode());
    let is_noted = match new.filter(|new| read.as_ref().ok() != Some(new)) {
        // Without the lock: two runs at once can only note commits that were checked.
        Some(bytes) => machine.write_file_atomic(&path, &bytes).is_ok(),
        None => true,
    };
    Ok(show::answer(&Report {
        structure: &structure,
        history: &history,
        since: &since,
        is_noted,
        signatures: &looked,
        content: &content,
        layout: &layout,
        problem,
    }))
}

impl Since {
    fn commit(&self) -> Option<&CommitId> {
        match self {
            Since::Last(last) => Some(last),
            Since::Start(_) => None,
        }
    }
}

/// Where a check begins that is not asked to be a full one. `head` is the commit of the ledger.
fn begin<H: Host>(
    store: &mut Store<'_, H>,
    note: Option<&StateFile<Verified>>,
    head: &CommitId,
) -> Result<Since, StoreError> {
    Ok(match note {
        None => Since::Start(Why::First),
        Some(StateFile::Damaged) => Since::Start(Why::Damaged),
        Some(StateFile::Newer) => Since::Start(Why::Newer),
        Some(StateFile::Known(last)) => match store.earlier(&last.commit, head)? {
            Earlier::Ancestor => Since::Last(last.commit.clone()),
            Earlier::Elsewhere => Since::Start(Why::Elsewhere),
            Earlier::Absent => Since::Start(Why::Absent),
        },
    })
}

/// The path of the note about the commit up to which everything was good.
pub fn state_path(layout: &Layout) -> String {
    format!("{}/state/verified", layout.register())
}
