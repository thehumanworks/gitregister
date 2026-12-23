//! Which session a person means: its key, its session ID, or the start of that ID.

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::query::{Filter, session_list};
use register_host::{Host, HostError, Layout, Repo, StoreError};

use crate::advice;
use crate::place::open;
use crate::words::{digits, repeated};

/// The fewest digits of a session ID that name a session.
const FEWEST_DIGITS: usize = 8;

/// The most sessions that a message lists.
const MOST_LISTED: usize = 10;

/// The session that `name` names. A key names one whether the ledger knows it or not; an ID or the start of one has to be
/// that of exactly one session of the ledger at `head`.
pub fn session(
    machine: &mut impl Host,
    layout: &Layout,
    head: Option<&CommitId>,
    name: &str,
    program: &str,
) -> Result<SessionKey, String> {
    // A key has a colon, so it is never a start of an ID.
    if let Some(key) = SessionKey::new(name) {
        return Ok(key);
    }
    let start = name.to_ascii_lowercase();
    let is_hex = start.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_hex || !(FEWEST_DIGITS..=64).contains(&start.len()) {
        return Err(format!(
            "'{}' does not name a session. Give its key, which is the agent in small letters, a colon and the agent's own ID, such as my-agent:run_42; or at least {FEWEST_DIGITS} digits of its session ID. '{program} sessions' lists the keys.",
            repeated(name)
        ));
    }
    let found = match head {
        Some(head) => with_start(machine, layout, head, &start, program)?,
        None => Vec::new(),
    };
    match found.as_slice() {
        [key] => Ok(key.clone()),
        [] => Err(format!(
            "no session is recorded whose ID starts with '{start}'. '{program} sessions' lists the sessions, and '{program} sessions --json' also their IDs."
        )),
        several => Err(ambiguous(&start, several)),
    }
}

/// The words for the start of several IDs.
fn ambiguous(start: &str, keys: &[SessionKey]) -> String {
    let listed = keys.iter().take(MOST_LISTED);
    let listed: Vec<String> = listed
        .map(|key| format!("{} ({})", key.as_str(), short(key.id().as_str())))
        .collect();
    let more = match keys.len().saturating_sub(MOST_LISTED) {
        0 => String::new(),
        more => format!(", and {} more", digits(more as u64)),
    };
    format!(
        "'{start}' is the start of the IDs of {} sessions: {}{more}. Give the key of one, or more digits.",
        digits(keys.len() as u64),
        listed.join(", ")
    )
}

/// The first twelve digits of an ID, as Git shows its own.
pub fn short(id: &str) -> &str {
    id.get(..12).unwrap_or(id)
}

/// The keys of the sessions that an entry or a tombstone of the ledger names, and whose IDs have this start.
fn with_start(
    machine: &mut impl Host,
    layout: &Layout,
    head: &CommitId,
    start: &str,
    program: &str,
) -> Result<Vec<SessionKey>, String> {
    let of_store = |error| advice::of_store(&error, program);
    let first = start.get(..2).unwrap_or_default();
    let directories = ["sessions", "tombstones"].map(|class| format!("{class}/{first}/"));
    let mut ids = ids_below(machine, head, &directories).map_err(of_store)?;
    ids.retain(|id| id.as_str().starts_with(start));
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<SessionId> = ids.into_iter().collect();
    let part = open(machine, layout).read_ledger_part(head, &[], &ids);
    let rows = session_list(&part.map_err(of_store)?.ledger, &Filter::default());
    let mut keys: Vec<SessionKey> = rows.into_iter().map(|row| row.facts.key).collect();
    keys.sort();
    Ok(keys)
}

/// The IDs of the sessions that have a directory directly or further below these directories of the ledger. Only names are
/// read.
pub fn ids_below(
    machine: &mut impl Host,
    head: &CommitId,
    directories: &[String; 2],
) -> Result<BTreeSet<SessionId>, StoreError> {
    // `-d` with `-r` gives the directories at every depth and no file.
    let args = [
        "ls-tree",
        "-r",
        "-d",
        "--name-only",
        "-z",
        head.as_str(),
        &directories[0],
        &directories[1],
    ];
    let output = machine.git(Repo::Store, &args, b"")?;
    if output.status != 0 {
        return Err(StoreError::Host(HostError::GitFailed {
            operation: "ls-tree",
            status: output.status,
        }));
    }
    let names = String::from_utf8_lossy(&output.stdout);
    let ids = names.split('\0').filter_map(|path| {
        let (_, id) = path.rsplit_once('/')?;
        SessionId::new(id)
    });
    Ok(ids.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-LINK-009: a message stays readable however many sessions fit.
    #[test]
    fn at_most_ten_sessions_are_listed() {
        let keys = |count| -> Vec<SessionKey> {
            let keys = (0..count).map(|number| SessionKey::new(&format!("codex:{number}")));
            keys.map(Option::unwrap).collect()
        };
        let ten = ambiguous("abcdef01", &keys(10));
        assert!(ten.starts_with("'abcdef01' is the start of the IDs of 10 sessions: codex:0 ("));
        assert!(
            ten.contains("codex:9 (") && !ten.contains(" more. "),
            "{ten}"
        );
        let eleven = ambiguous("abcdef01", &keys(11));
        assert!(eleven.contains("), and 1 more. Give the key"), "{eleven}");
        assert!(eleven.contains("codex:9 (") && !eleven.contains("codex:10"));
    }
}
