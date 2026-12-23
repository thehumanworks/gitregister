//! `import`: records the session of a transcript file (ARCHITECTURE section 5.3).
//!
//! What to do is decided by `core::capture`. This module gets it what it asks for, and writes what it says.

mod read;
mod show;
mod store;

use register_core::capture::{Captured, Prepared, Settings, Source, prepare, settled};
use register_core::ids::{SessionId, SnapshotId};
use register_core::record::Scope;
use register_host::{HostError, Layout};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use crate::config;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{StoreState, store_state};
use crate::redact::limits;
use crate::{advice, source, worktrees};
use store::Stored;

/// The most state files that are searched for that of a file. Reading the transcript takes no longer than reading more.
const MAX_STATES: usize = 1000;

/// The arguments.
pub struct Asked<'a> {
    pub file: &'a str,
    pub provider: Option<&'a str>,
    pub format: Option<&'a str>,
}

/// What became of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The session has a new snapshot.
    Captured,
    /// The ledger had the snapshot and the store lacked its content. Now it has it.
    Completed,
    /// The store has every byte of it.
    Unchanged,
    /// The store has every byte of it in a longer transcript.
    Shorter,
    /// This snapshot was made before, and then replaced or scrubbed.
    Known,
    Purged,
    Excluded,
}

/// What a snapshot is about, as far as it is told.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Content {
    snapshot: SnapshotId,
    bytes: u64,
    redactions: u64,
    /// The redactions by kind, when this run made them.
    kinds: Option<Vec<(&'static str, u64)>>,
    scope: Scope,
}

/// Everything that `import` says. Nothing in it is text of the transcript but the session key.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Report {
    outcome: Outcome,
    session: String,
    content: Option<Content>,
    replaces: Vec<SnapshotId>,
    /// How many snapshots of the session are current now.
    current: usize,
    /// Whether the ledger has records that this version cannot read and that may be about the session.
    may_be_incomplete: bool,
    /// The variables whose values were not looked for.
    skipped_env: Vec<String>,
    /// What went wrong after the capture was stored.
    problem: Option<String>,
}

/// The answer of `gitregister import`.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    match import(machine, asked, program) {
        Ok(report) => show::answer(&report),
        Err(problem) => Answer::failed(problem),
    }
}

fn import(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Result<Report, String> {
    let of_host = |error: HostError| advice::of_host(&error, program);
    let layout = machine.discover().map_err(of_host)?;
    if layout.is_bare {
        return Err(
            "a bare repository takes no captures. Run the command in a repository with a worktree."
                .to_string(),
        );
    }
    match store_state(machine, &layout).map_err(of_host)? {
        StoreState::Present => {}
        StoreState::Absent => return Err(of_host(HostError::NoStore)),
        StoreState::Broken => {
            return Err(format!(
                "the register of this repository is damaged. Run '{program} doctor'."
            ));
        }
    }
    let config = config::read(machine).map_err(|error| advice::of_config(&error, program))?;
    let path = machine.absolute(asked.file).map_err(of_host)?;
    // The clock comes first, so that every change after the reading is later than that.
    let read_at = machine.now();
    let look = source::look(machine, asked.file);
    let is_same = |captured: &Captured, look: &source::Look| {
        captured.is_of(&path, look.bytes, look.modified, &config.rules)
    };
    let states = format!("{}/state/captured", layout.register());
    // Which files the session changed is not known without reading it.
    if config.exclude.is_empty()
        && let Some(look) = &look
        && let Some((session, captured)) = find(machine, &states, |one| is_same(one, look))
        && let Some(report) = store::still_there(machine, &layout, &session, &captured, asked)
    {
        return Ok(report);
    }

    let file = source::read_with_time(machine, asked.file, config.max_bytes)?;
    let look = look.filter(|look| file.is(look));
    let (format, session) = read::header(&file.bytes, asked.format)?;
    let worktrees = worktrees::all(machine, &layout, &config).map_err(of_host)?;
    let is_excluded = read::is_excluded(&file.bytes, format, &config.exclude, &worktrees);

    let state = format!("{states}/{}", session.id().as_str());
    let captured = captured(machine, &state);
    if !is_excluded
        && let Some(look) = &look
        && let Some(captured) = captured.as_ref().filter(|one| is_same(one, look))
        && let Some(report) = store::still_there(machine, &layout, session.id(), captured, asked)
    {
        return Ok(report);
    }

    let source = Source {
        path: &path,
        bytes: &file.bytes,
        modified: file.modified,
        settled: look.and_then(|look| settled(look.modified, read_at)),
        format: format.as_str(),
        session: &session,
    };
    let settings = Settings {
        rules: &config.rules,
        limits: limits(&config),
        worktrees: &worktrees,
    };
    let prepared =
        prepare(source, &settings, read::facts).map_err(|refusal| advice::of_refusal(&refusal))?;
    read::check_provider(asked.provider, prepared.session().provider())?;
    let mut report = if is_excluded {
        Report {
            outcome: Outcome::Excluded,
            session: prepared.session().as_str().to_string(),
            content: None,
            replaces: Vec::new(),
            current: 0,
            may_be_incomplete: false,
            skipped_env: Vec::new(),
            problem: None,
        }
    } else {
        locked(
            machine,
            &layout,
            &prepared,
            captured.as_ref(),
            &state,
            program,
        )?
    };
    report.skipped_env = config.skipped_env;
    Ok(report)
}

/// The session whose last capture is `wanted`. The name of a state file is that of the session, which only the
/// transcript says, so each is looked at.
fn find(
    machine: &mut impl Machine,
    states: &str,
    wanted: impl Fn(&Captured) -> bool,
) -> Option<(SessionId, Captured)> {
    let entries = machine.list_dir(states).ok()?.entries;
    if entries.len() > MAX_STATES {
        return None;
    }
    entries.iter().find_map(|entry| {
        let session = SessionId::new(&entry.name)?;
        let captured = captured(machine, &format!("{states}/{}", entry.name))?;
        wanted(&captured).then_some((session, captured))
    })
}

/// What this clone captured last of the session. It only saves work, so whatever is wrong with it, it counts as none.
fn captured(machine: &mut impl Machine, path: &str) -> Option<Captured> {
    let bytes = machine.read_file(path, MAX_CANONICAL_BYTES as u64).ok()?;
    Captured::parse(&bytes)
}

/// Stores a capture and updates the state file, under the lock of the store.
fn locked(
    machine: &mut impl Machine,
    layout: &Layout,
    prepared: &Prepared<'_>,
    captured: Option<&Captured>,
    state: &str,
    program: &str,
) -> Result<Report, String> {
    let path = format!("{}/lock", layout.register());
    let lock = store::take_lock(machine, &path, program)?;
    let stored = store::store(machine, layout, prepared, captured, lock, program);
    let written = match &stored {
        Ok(Stored {
            captured: Some(captured),
            ..
        }) => write_state(machine, state, captured),
        _ => Ok(()),
    };
    // The system releases it when this program ends, if this fails.
    let _ = machine.unlock(&path);
    let mut report = stored?.report;
    report.problem = written.err().map(|error| {
        let error = advice::of_host(&error, program);
        format!("the transcript is stored, but not the note about the file that makes the next import fast: {error}")
    });
    Ok(report)
}

fn write_state(
    machine: &mut impl Machine,
    path: &str,
    captured: &Captured,
) -> Result<(), HostError> {
    match captured.encode() {
        Some(bytes) => machine.write_file_atomic(path, &bytes),
        // No path of a file has a NUL, which is all that a canonical text refuses.
        None => Ok(()),
    }
}
