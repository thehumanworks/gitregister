//! The state files that commands make again when they need them (ARCHITECTURE section 4.5).

use register_core::ids::SessionId;
use register_core::verify::{StateFile, Verified, captured};
use register_host::{EntryKind, Host, HostError};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use super::captures::Seen;
use super::{Place, Remaining, Step};
use crate::advice;
use crate::machine::Machine;
use crate::place::list;
use crate::verify::state_path;
use crate::words::things;

/// How many sessions the ledger is asked for at once.
const SESSIONS: usize = 1_000;

pub fn step(machine: &mut impl Machine, place: &Place<'_>, seen: &Seen) -> Step {
    let mut step = Step {
        name: "caches",
        done: String::new(),
        remaining: Vec::new(),
    };
    let mut removed = 0;
    let mut newer = 0;
    let mut remove = |machine: &mut _, step: &mut Step, path: &str| {
        let gone = Host::remove_file(machine, path);
        match gone {
            Ok(()) => removed += 1,
            Err(error) => step.remaining.push(of_host(path, &error, place)),
        }
    };

    let path = state_path(place.layout);
    match read(machine, &path, Verified::parse) {
        None => {}
        Some(StateFile::Newer) => newer += 1,
        Some(StateFile::Damaged) => remove(machine, &mut step, &path),
        Some(StateFile::Known(verified)) => {
            match place.open(machine).has_commit(&verified.commit) {
                Ok(true) => {}
                // The commit can be in the pack.
                Ok(false) if place.has_unindexed => {}
                Ok(false) => remove(machine, &mut step, &path),
                Err(error) => {
                    step.remaining
                        .push(Remaining::failed(&path, &error, place.program));
                }
            }
        }
    }

    let directory = format!("{}/state/captured", place.layout.register());
    let entries = match list(machine, &directory) {
        Ok(listing) => listing.map_or(Vec::new(), |listing| listing.entries),
        Err(error) => {
            step.remaining.push(of_host(&directory, &error, place));
            Vec::new()
        }
    };
    let mut unknown = Vec::new();
    for entry in entries {
        // Nothing here makes a file with any other name.
        let Some(session) = SessionId::new(&entry.name) else {
            continue;
        };
        let path = format!("{directory}/{}", entry.name);
        if entry.kind == EntryKind::Dir {
            step.remaining.push(Remaining::new(
                format!("{path:?} is a directory, and a file has to be there"),
                "move it to another place",
            ));
            continue;
        }
        match read(machine, &path, captured) {
            None => {}
            Some(StateFile::Newer) => newer += 1,
            Some(StateFile::Damaged) => remove(machine, &mut step, &path),
            Some(StateFile::Known(_)) => {
                let heads = seen.heads.as_ref();
                let is_here = heads.is_none_or(|heads| {
                    heads.sessions.contains_key(&session) || heads.broken.contains(&session)
                });
                if !is_here {
                    unknown.push((session, path));
                }
            }
        }
    }
    for some in unknown.chunks(SESSIONS) {
        match absent(machine, place, some) {
            Ok(absent) => {
                for path in absent {
                    remove(machine, &mut step, &path);
                }
            }
            Err(remaining) => {
                step.remaining.extend(remaining);
                break;
            }
        }
    }

    step.done = match removed {
        0 => "none to remove".to_string(),
        removed => format!(
            "removed {}; a command that needs such a file makes it again",
            things(removed, "file")
        ),
    };
    if newer > 0 {
        step.done.push_str(&format!(
            "; {} of a newer gitregister left",
            things(newer, "file")
        ));
    }
    step
}

/// What a file says, or none when it is not there. One that cannot be read is as good as damaged.
fn read<T>(
    host: &mut impl Host,
    path: &str,
    parse: impl Fn(&[u8]) -> StateFile<T>,
) -> Option<StateFile<T>> {
    match host.read_file(path, MAX_CANONICAL_BYTES as u64) {
        Ok(bytes) => Some(parse(&bytes)),
        Err(error) if error.is_not_found() => None,
        Err(_) => Some(StateFile::Damaged),
    }
}

/// The paths of the files whose session the ledger does not name. These sessions have no ref. An error without words is that
/// something of the ledger can be in a pack without its index.
fn absent(
    host: &mut impl Host,
    place: &Place<'_>,
    files: &[(SessionId, String)],
) -> Result<Vec<String>, Option<Remaining>> {
    let failed = |error| {
        let what = "files in state/captured cannot be compared with the ledger";
        (!place.can_wait(&error)).then(|| Remaining::failed(what, &error, place.program))
    };
    let mut store = place.open(host);
    let Some(head) = store.ledger_head().map_err(failed)? else {
        return Ok(files.iter().map(|(_, path)| path.clone()).collect());
    };
    let sessions: Vec<SessionId> = files.iter().map(|(session, _)| session.clone()).collect();
    let part = store
        .read_ledger_part(&head, &[], &sessions)
        .map_err(failed)?;
    let paths: Vec<&str> = part
        .ledger
        .records_under("")
        .map(|(path, _)| path)
        .collect();
    let is_named = |session: &SessionId| {
        let mut parts = paths.iter().flat_map(|path| path.split('/'));
        parts.any(|part| part == session.as_str())
    };
    let absent = files.iter().filter(|(session, _)| !is_named(session));
    Ok(absent.map(|(_, path)| path.clone()).collect())
}

fn of_host(path: &str, error: &HostError, place: &Place<'_>) -> Remaining {
    Remaining::new(
        format!("{path:?}: {}", advice::of_host(error, place.program)),
        "then run this again",
    )
}
