//! Which session a person means: its key, its session ID, or the start of that ID.

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::Ledger;
use register_core::query::{Filter, session_list};
use register_host::{Host, HostError, Layout, Repo, Store, StoreError};

use crate::advice;
use crate::place::open;
use crate::words::{digits, repeated};

/// The fewest digits of a session ID that name a session.
const FEWEST_DIGITS: usize = 8;

/// The digits of a whole session ID.
const ALL_DIGITS: usize = 64;

/// The most sessions that a message lists.
const MOST_LISTED: usize = 10;

/// What a person gave to name a session.
pub enum Name {
    /// The key, which names one whether the ledger knows it or not.
    Key(SessionKey),
    /// The first digits of a session ID, in small letters.
    Digits(String),
}

/// Reads a name. The error is that it is none, which needs no look at the ledger.
pub fn parse(name: &str, program: &str) -> Result<Name, String> {
    // A key has a colon, so it is never a start of an ID.
    if let Some(key) = SessionKey::new(name) {
        return Ok(Name::Key(key));
    }
    let start = name.to_ascii_lowercase();
    let is_hex = start.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_hex || !(FEWEST_DIGITS..=ALL_DIGITS).contains(&start.len()) {
        return Err(format!(
            "'{}' does not name a session. Give its key, which is the agent in small letters, a colon and the agent's own ID, such as my-agent:run_42; or at least {FEWEST_DIGITS} digits of its session ID. '{program} sessions' lists the keys.",
            repeated(name)
        ));
    }
    Ok(Name::Digits(start))
}

impl Name {
    /// The session. Digits have to be those of exactly one that `ledger` knows, by whatever record (ARCHITECTURE section
    /// 7.5).
    pub fn among(&self, ledger: &Ledger, program: &str) -> Result<SessionKey, String> {
        let start = match self {
            Name::Key(key) => return Ok(key.clone()),
            Name::Digits(start) => start,
        };
        with_start(ledger, start)?.ok_or_else(|| {
            format!(
                "no session is recorded whose ID starts with '{start}'. '{program} sessions' lists the sessions, and '{program} sessions --json' also their IDs."
            )
        })
    }

    /// The same for the ledger at `head`, which is too large to be read whole. Digits are then the whole ID of a session that
    /// was captured or purged. Fewer name none: a session that only a link names can have the same start, and nobody would
    /// see it (ARCHITECTURE section 7.5).
    pub fn among_captured(
        &self,
        machine: &mut impl Host,
        layout: &Layout,
        head: &CommitId,
        program: &str,
    ) -> Result<SessionKey, String> {
        let start = match self {
            Name::Key(key) => return Ok(key.clone()),
            Name::Digits(start) => start,
        };
        let captured = captured(machine, layout, head, start);
        let captured = captured.map_err(|error| advice::of_store(&error, program))?;
        if start.len() < ALL_DIGITS {
            return Err(only_a_start(start, &captured));
        }
        only(start, captured.into_iter())?.ok_or_else(|| {
            format!(
                "no captured or purged session has the ID '{start}', and the register is too large to look for it among the links. Give the key of the session, such as my-agent:run_42."
            )
        })
    }
}

/// The one session that the ledger knows, by whatever record, and whose ID has this start, if there is any.
fn with_start(ledger: &Ledger, start: &str) -> Result<Option<SessionKey>, String> {
    // The list has no session that is only withdrawn from commits.
    let rows = session_list(ledger, &Filter::default()).into_iter();
    let linked = ledger.pairs().into_iter();
    let linked = linked.map(|pair| pair.session().clone());
    only(start, rows.map(|row| row.facts.key).chain(linked))
}

/// The session for a command about one that is recorded: a key too names one only when a record of the ledger at `head` is
/// about it. None when there is no such session.
pub fn known(
    machine: &mut impl Host,
    layout: &Layout,
    head: Option<&CommitId>,
    name: &Name,
    program: &str,
) -> Result<Option<SessionKey>, String> {
    let Some(head) = head else {
        return Ok(None);
    };
    let of_store = |error| advice::of_store(&error, program);
    let mut store = open(machine, layout);
    if let Name::Key(key) = name {
        let part = store.read_ledger_part(head, &[], std::slice::from_ref(key.id()));
        if part.map_err(of_store)?.ledger.session(key).is_some() {
            return Ok(Some(key.clone()));
        }
    }
    // A session that was never captured is known by its links alone, and a link is filed under its commit.
    let Some(ledger) = whole_ledger(&mut store, head).map_err(of_store)? else {
        return match name {
            Name::Digits(_) => name
                .among_captured(machine, layout, head, program)
                .map(Some),
            Name::Key(key) => Err(format!(
                "no captured or purged session has the key '{}', and the register is too large to look for it among the links. Capture the session, for example with '{program} import', then run the command again.",
                repeated(key.as_str())
            )),
        };
    };
    let is_linked = |key: &SessionKey| ledger.pairs().iter().any(|pair| pair.session() == key);
    let (given, found) = match name {
        Name::Digits(start) => (start.as_str(), with_start(&ledger, start)?),
        Name::Key(key) => (key.as_str(), Some(key.clone())),
    };
    // A list also has the sessions that only a record of a newer version is about. Nothing is known of those.
    let found = found.filter(|key| ledger.session(key).is_some() || is_linked(key));
    match found {
        None if ledger.unknown_format() > 0 => Err(format!(
            "whether a session '{}' is recorded here cannot be told: the register has records written by a newer gitregister that this one cannot read, and nothing was changed. Update gitregister, then run the command again.",
            repeated(given)
        )),
        found => Ok(found),
    }
}

/// The one session whose ID has this start, if there is any. The error is that there are several.
fn only(
    start: &str,
    known: impl Iterator<Item = SessionKey>,
) -> Result<Option<SessionKey>, String> {
    let fitting = known.filter(|key| key.id().as_str().starts_with(start));
    let fitting: BTreeSet<SessionKey> = fitting.collect();
    if fitting.len() > 1 {
        let keys: Vec<SessionKey> = fitting.into_iter().collect();
        return Err(ambiguous(start, &keys));
    }
    Ok(fitting.into_iter().next())
}

/// The whole ledger at `head`, or none when it is over the limits.
pub fn whole_ledger<H: Host>(
    store: &mut Store<'_, H>,
    head: &CommitId,
) -> Result<Option<Ledger>, StoreError> {
    match store.read_ledger(head) {
        Ok(ledger) => Ok(Some(ledger)),
        Err(StoreError::TooLarge { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The words for the start of several IDs.
fn ambiguous(start: &str, keys: &[SessionKey]) -> String {
    format!(
        "'{start}' is the start of the IDs of {} sessions: {}. Give the key of one, or more digits.",
        digits(keys.len() as u64),
        listed(keys)
    )
}

/// The words for the start of an ID when the links cannot be read. `captured` are the sessions with this start that are
/// known without them.
fn only_a_start(start: &str, captured: &[SessionKey]) -> String {
    let fitting = match captured {
        [] => String::new(),
        keys => format!(" Captured or purged with this start: {}.", listed(keys)),
    };
    format!(
        "'{start}' is only the start of a session ID, and the register is too large for its links to be read: a session that only a link names may have the same start. Give the key of the session, such as my-agent:run_42, or the whole ID of {ALL_DIGITS} digits of one that was captured or purged.{fitting}"
    )
}

/// The keys of sessions with the first digits of their IDs, at most ten of them.
fn listed(keys: &[SessionKey]) -> String {
    let listed = keys.iter().take(MOST_LISTED);
    let listed: Vec<String> = listed
        .map(|key| format!("{} ({})", key.as_str(), short(key.id().as_str())))
        .collect();
    let more = match keys.len().saturating_sub(MOST_LISTED) {
        0 => String::new(),
        more => format!(", and {} more", digits(more as u64)),
    };
    listed.join(", ") + &more
}

/// The first twelve digits of an ID, as Git shows its own.
pub fn short(id: &str) -> &str {
    id.get(..12).unwrap_or(id)
}

/// The sessions that an entry or a tombstone of the ledger names, and whose IDs have this start. No link is read.
fn captured(
    machine: &mut impl Host,
    layout: &Layout,
    head: &CommitId,
    start: &str,
) -> Result<Vec<SessionKey>, StoreError> {
    let first = start.get(..2).unwrap_or_default();
    let directories = ["sessions", "tombstones"].map(|class| format!("{class}/{first}/"));
    let mut ids = ids_below(machine, head, &directories)?;
    ids.retain(|id| id.as_str().starts_with(start));
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<SessionId> = ids.into_iter().collect();
    let part = open(machine, layout).read_ledger_part(head, &[], &ids)?;
    let rows = session_list(&part.ledger, &Filter::default());
    Ok(rows.into_iter().map(|row| row.facts.key).collect())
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
