//! `verify`: whether what is recorded can be believed (ARCHITECTURE section 5.8). It changes nothing but the note about
//! the commit up to which everything was good, after which the next check begins.

mod show;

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
    content: &'r Contents<'r>,
}

/// The answer of `gitregister verify`.
pub fn run(machine: &mut impl Machine, is_full: bool, program: &str) -> Answer {
    match verify(machine, is_full, program) {
        Ok(answer) => answer,
        Err(problem) => Answer::failed(problem),
    }
}

fn verify(machine: &mut impl Machine, is_full: bool, program: &str) -> Result<Answer, String> {
    let layout = enter_store(machine, program)?;
    let of_store = |error: StoreError| advice::of_unreadable_store(&error, &layout, program);
    let path = state_path(&layout);
    let note = match machine.read_file(&path, MAX_CANONICAL_BYTES as u64) {
        Ok(bytes) => Some(Verified::parse(&bytes)),
        Err(error) if error.is_not_found() => None,
        Err(_) => Some(StateFile::Damaged),
    };

    let mut store = Store::new(machine, &layout, Limits::default());
    // From here on only commits are read, and they do not change.
    let heads = store.heads().map_err(of_store)?;
    let mut since = Since::Start(Why::Asked);
    let structure = match &heads.ledger {
        Err(lost) => Structure::unreadable(LEDGER_REF, *lost),
        Ok(None) => Structure::without_ledger(),
        Ok(Some(head)) => {
            if !is_full {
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

    let is_ours = note.as_ref().is_some_and(|note| *note != StateFile::Newer);
    if since.commit().is_none() && is_ours {
        let outcomes = [structure.outcome(), history.outcome(), content.outcome()];
        if outcomes.contains(&Outcome::Fail) {
            // What was good is damaged now, so the next check begins at the start again and does not pass over it.
            let _ = machine.remove_file(&path);
        }
    }
    let is_good = is_verified(structure.outcome(), history.outcome(), content.outcome());
    let new = head.filter(|_| is_good).map(|head| Verified {
        commit: head.clone(),
    });
    let is_there = |new: &Verified| note == Some(StateFile::Known(new.clone()));
    // What a newer version wrote is not replaced.
    let new = new.filter(|new| !is_there(new) && note != Some(StateFile::Newer));
    let is_noted = match new.and_then(|new| new.encode()) {
        // Without the lock: two runs at once can only note commits that were checked.
        Some(bytes) => machine.write_file_atomic(&path, &bytes).is_ok(),
        None => true,
    };
    Ok(show::answer(&Report {
        structure: &structure,
        history: &history,
        since: &since,
        is_noted,
        content: &content,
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
