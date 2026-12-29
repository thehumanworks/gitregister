//! `import`: records the session of a transcript file (ARCHITECTURE section 5.3).
//!
//! What to do is decided by `core::capture`. This module gets it what it asks for, and writes what it says.

pub mod neutral;
pub mod read;
mod show;
mod store;
pub mod tree;

use register_adapters::{Format, Known, is_compressed};
use register_core::capture::{Captured, Now, Prepared, Settings, Source, prepare, settled};
use register_core::drain::{Parsed, SessionState};
use register_core::event::AbsolutePath;
use register_core::ids::{SessionKey, SnapshotId};
use register_core::record::Scope;
use register_host::unpack::{Unpacked, unpack};
use register_host::{Host, HostError, Layout, Locked};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use crate::config;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{StoreState, enter, no_register, store_state, take_lock};
use crate::real_paths::RealPaths;
use crate::redact::limits;
use crate::source::{self, File};
use crate::{advice, antigravity, worktrees};
use store::Stored;

/// The most bytes of `state/sessions/<session id>` (FORMATS section 6), as in the drain.
const MAX_SESSION_STATE: u64 = MAX_CANONICAL_BYTES as u64 * 66;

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
    let layout = enter(machine, program)?;
    if layout.is_bare {
        return Err(
            "a bare repository takes no captures. Run the command in a repository with a worktree."
                .to_string(),
        );
    }
    let store = store_state(machine, &layout).map_err(of_host)?;
    if store == StoreState::Broken {
        return Err(format!(
            "the register of this repository is damaged. Run '{program} doctor'."
        ));
    }
    let config = config::read(machine).map_err(|error| advice::of_config(&error, program))?;
    let path = machine.absolute(asked.file).map_err(of_host)?;
    // The clock comes first, so that every change after the reading is later than that.
    let read_at = machine.now();
    // Reading is cheap, and the first line names the session, whose last capture is found by that. What this saves is the
    // redaction and the hashing.
    let file = source::read_with_time(machine, asked.file, config.max_bytes)?;
    let (path, file) = whole(machine, asked, path, file, config.max_bytes)?;
    // By the size on the disk the next import knows the file again, also when it is compressed.
    let bytes = u64::try_from(file.bytes.len()).unwrap_or(u64::MAX);
    let file = File {
        bytes: unpacked(machine, asked.file, file.bytes, config.max_bytes)?,
        ..file
    };
    // Antigravity's files do not name their session. The path does.
    let known = Known {
        path: Some(&path),
        ..Known::default()
    };
    let (format, session) = read::header_known(&file.bytes, asked.format, known)?;
    let mut paths = RealPaths::default();
    let worktrees = worktrees::all(machine, &layout, &config, &mut paths).map_err(of_host)?;
    // Only the exclusion needs them, so nothing else stops at a state that cannot be read.
    let directories = match config.exclude.is_empty() {
        true => Vec::new(),
        false => directories(machine, &layout, &session, program)?,
    };
    let directories: Vec<&str> = directories.iter().map(AbsolutePath::as_str).collect();
    let is_excluded = read::is_excluded_known(
        machine,
        (&file.bytes, format, known),
        &directories,
        &config.exclude,
        &worktrees,
        &mut paths,
    );

    let state = format!(
        "{}/state/captured/{}",
        layout.register(),
        session.id().as_str()
    );
    let captured = known_capture(machine, &state);
    let now = Now {
        path: &path,
        bytes,
        modified: (!file.is_link).then_some(file.nanoseconds),
    };
    let is_same = |captured: &&Captured| captured.is_of(&[now], &config.rules);
    if !is_excluded
        && let Some(captured) = captured.as_ref().filter(is_same)
        && let Some(report) = store::still_there(machine, &layout, session.id(), captured, asked)
    {
        return Ok(report);
    }

    let source = Source {
        path: &path,
        bytes: &file.bytes,
        size: bytes,
        parts: &[],
        modified: file.modified,
        settled: match file.is_link {
            true => None,
            false => settled(file.nanoseconds, read_at),
        },
        format: format.as_str(),
        session: &session,
        // Nobody says it.
        directory: None,
        is_outside: false,
    };
    let settings = Settings {
        rules: &config.rules,
        limits: limits(&config),
        worktrees: &worktrees,
    };
    let mut prepared =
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
        let directories = worktrees::resolve(machine, prepared.directories(), &mut paths);
        let files = worktrees::resolve(machine, prepared.files(), &mut paths);
        let neutral = neutral::neutral(machine, format, &worktrees, &mut paths);
        prepared.decide_scope(&directories, &files, &worktrees, &neutral);
        if store == StoreState::Absent {
            // Only now, when there is something to write (ARCHITECTURE section 4.1).
            machine.ensure_store().map_err(of_host)?;
        }
        locked(machine, &layout, &prepared, &state, program)?
    };
    report.skipped_env = config.skipped_env;
    Ok(report)
}

/// The file to import: the one at `path`, or the one that lies beside it and has whole what that one cuts short (FORMATS
/// section 5.5).
fn whole(
    machine: &mut impl Machine,
    asked: &Asked<'_>,
    path: String,
    file: File,
    limit: usize,
) -> Result<(String, File), String> {
    let format = read::format(&file.bytes, asked.format)?;
    let beside = match format {
        Format::AntigravityJsonl => antigravity::whole_beside(machine, &path),
        _ => None,
    };
    let Some(beside) = beside else {
        return Ok((path, file));
    };
    let full = source::read_with_time(machine, &beside, limit)?;
    // One that the program has only begun is no transcript yet.
    match read::format(&full.bytes, None)? {
        Format::AntigravityJsonl if !full.is_link => Ok((beside, full)),
        _ => Ok((path, file)),
    }
}

/// What is in a file that `zstd` has compressed, and any other file as it is (DECISIONS D36). Without that program a compressed
/// file stays what it is, and the adapter says what to do with it.
fn unpacked(
    host: &mut impl Host,
    path: &str,
    bytes: Vec<u8>,
    limit: usize,
) -> Result<Vec<u8>, String> {
    if !is_compressed(&bytes) {
        return Ok(bytes);
    }
    match unpack(host, &bytes, u64::try_from(limit).unwrap_or(u64::MAX)) {
        Unpacked::Bytes(unpacked) => Ok(unpacked),
        Unpacked::NoProgram => Ok(bytes),
        Unpacked::TooLarge => Err(format!(
            "{path:?} is compressed, and what is in it has more bytes than the limit of {limit}. A transcript is stored whole or not at all. Raise the limit with 'git config register.maxTranscriptBytes <bytes>'."
        )),
        Unpacked::Failed => Err(format!(
            "{path:?} is compressed, and 'zstd' could not unpack it. Check it with 'zstd -t <file>'."
        )),
    }
}

/// The directories that the hooks named for the session. A damaged state counts as none, as in the drain. When it cannot be
/// read, nobody knows whether the session is excluded, so nothing is stored.
fn directories(
    machine: &mut impl Machine,
    layout: &Layout,
    session: &SessionKey,
    program: &str,
) -> Result<Vec<AbsolutePath>, String> {
    let id = session.id().as_str();
    let path = format!("{}/state/sessions/{id}", layout.register());
    let bytes = match machine.read_file(&path, MAX_SESSION_STATE) {
        Ok(bytes) => bytes,
        Err(error) if error.is_not_found() => return Ok(Vec::new()),
        Err(HostError::FileTooLarge { .. }) => return Ok(Vec::new()),
        Err(error) => return Err(advice::of_host(&error, program)),
    };
    match SessionState::parse(&bytes) {
        Ok(Parsed::Known(state)) if state.session() == session && state.workspaces_missing() => Err(
            "the conversation had more directories than its state can list. Gitregister cannot tell whether register.exclude names one of its files. Nothing was stored.".to_string()
        ),
        Ok(Parsed::Known(state)) if state.session() == session => {
            Ok(state.directories().cloned().collect())
        }
        Ok(Parsed::Known(_)) | Err(_) => Ok(Vec::new()),
        Ok(Parsed::Newer) => Err(format!(
            "a newer version of gitregister wrote what is known of {}, and this version cannot tell whether register.exclude names one of its files. Nothing was stored; update gitregister.",
            session.as_str()
        )),
    }
}

/// What this clone captured last of the session. It only saves work, so a file that is damaged or cannot be read counts as
/// none and is written again. One of a newer version is told apart, because it stays as it is.
pub fn captured(machine: &mut impl Machine, path: &str) -> Option<Parsed<Captured>> {
    let bytes = machine.read_file(path, MAX_CANONICAL_BYTES as u64).ok()?;
    Captured::parse(&bytes)
}

/// The same for whoever can only use one of this version.
fn known_capture(machine: &mut impl Machine, path: &str) -> Option<Captured> {
    match captured(machine, path) {
        Some(Parsed::Known(captured)) => Some(captured),
        Some(Parsed::Newer) | None => None,
    }
}

/// Stores a capture and updates the state file, under the lock of the store.
fn locked(
    machine: &mut impl Machine,
    layout: &Layout,
    prepared: &Prepared<'_>,
    state: &str,
    program: &str,
) -> Result<Report, String> {
    let lock = take_lock(machine, layout, program)?;
    // A drain can have captured the session since the first look at this file.
    let captured = known_capture(machine, state);
    let stored = store::store(machine, layout, prepared, captured.as_ref(), lock, program);
    let written = match &stored {
        // Without locks a purge that is at work would leave this file behind (DECISIONS D89).
        Ok(Stored {
            captured: Some(captured),
            ..
        }) if lock == Locked::Held => write_state(machine, state, captured),
        _ => Ok(()),
    };
    // The system releases it when this program ends, if this fails.
    let _ = machine.unlock(&layout.lock());
    // `place::with_register` does not know of a register that this has made.
    if let Some(problem) = no_register(machine, program) {
        return Err(problem);
    }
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
    // The lock is held now, so nobody can put a newer one there after this look.
    if self::captured(machine, path) == Some(Parsed::Newer) {
        return Ok(());
    }
    match captured.encode() {
        Some(bytes) => machine.write_file_atomic(path, &bytes),
        // No path of a file has a NUL, which is all that a canonical text refuses.
        None => Ok(()),
    }
}
