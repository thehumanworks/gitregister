//! Which session a person means: its key, or the start of its session ID or of the agent's own ID (REQ-QUERY-010).

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::Ledger;
use register_core::query::{Filter, session_list};
use register_host::{Host, HostError, Layout, Repo, Store, StoreError};
use register_kernel::names::is_native_id;

use crate::advice;
use crate::place::open;
use crate::words::{digits, repeated};

/// The fewest digits of a session ID, or characters of an agent's own ID, that name a session.
const FEWEST: usize = 8;

/// The digits of a whole session ID.
const ALL_DIGITS: usize = 64;

/// The most sessions that a message lists.
const MOST_LISTED: usize = 10;

/// What a person gave to name a session.
pub enum Name {
    /// The key, which names one whether the ledger knows it or not.
    Key(SessionKey),
    /// A session ID, as a page links to it. It is never taken for an agent's own ID, so nobody else's changes what it names.
    Id(SessionId),
    /// What can be the first digits of a session ID, the start of an agent's own ID, or both, as a person typed it. The
    /// sessions that either reading finds count together, so that no reading hides a session of the other.
    Start(String),
}

/// Reads a name. The error is that it is none, which needs no look at the ledger.
pub fn parse(name: &str, program: &str) -> Result<Name, String> {
    // A key has a colon, so it is never a start of an ID.
    if let Some(key) = SessionKey::new(name) {
        return Ok(Name::Key(key));
    }
    // Every start of a session ID is one of an agent's own ID too, as far as the characters go.
    if name.len() < FEWEST || !is_native_id(name) {
        return Err(format!(
            "'{}' does not name a session. Give its key, which is the agent in small letters, a colon and the agent's own ID, such as my-agent:run_42; at least {FEWEST} digits of its session ID; or at least {FEWEST} characters of the agent's own ID. '{program} sessions' lists the keys.",
            repeated(name)
        ));
    }
    Ok(Name::Start(name.to_string()))
}

/// The digits of a session ID that a name can be the start of, if it can be one.
fn as_digits(name: &str) -> Option<String> {
    let is_hex = name.bytes().all(|byte| byte.is_ascii_hexdigit());
    (is_hex && name.len() <= ALL_DIGITS).then(|| name.to_ascii_lowercase())
}

impl Name {
    /// The session. The start of an ID has to be that of exactly one that `ledger` knows, by whatever record (ARCHITECTURE
    /// section 7.5).
    pub fn among(&self, ledger: &Ledger, program: &str) -> Result<SessionKey, String> {
        self.find(ledger)?.ok_or_else(|| {
            format!(
                "no session is recorded whose ID starts with '{}', neither its session ID nor the agent's own ID. '{program} sessions' lists the keys, and '{program} sessions --json' also the session IDs.",
                repeated(self.given())
            )
        })
    }

    /// The same for the ledger at `head`, which is too large to be read whole. Only the whole session ID of a session that was
    /// captured or purged is taken then. Everything else can also be the start of the ID of a session that only a link names,
    /// and nobody would see that one (ARCHITECTURE section 7.5).
    pub fn among_captured(
        &self,
        machine: &mut impl Host,
        layout: &Layout,
        head: &CommitId,
        program: &str,
    ) -> Result<SessionKey, String> {
        let start = match self {
            Name::Key(key) => return Ok(key.clone()),
            Name::Id(id) => id.as_str(),
            Name::Start(start) => start,
        };
        let Some(start) = &as_digits(start) else {
            return Err(only_of_the_agent(start));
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

    /// The session, if a key names it or `ledger` knows it. The error is that several have the start.
    fn find(&self, ledger: &Ledger) -> Result<Option<SessionKey>, String> {
        match self {
            Name::Key(key) => Ok(Some(key.clone())),
            Name::Id(id) => Ok(sessions(ledger).find(|key| key.id() == id)),
            Name::Start(start) => only(start, sessions(ledger)),
        }
    }

    /// The name as it was given.
    fn given(&self) -> &str {
        match self {
            Name::Key(key) => key.as_str(),
            Name::Id(id) => id.as_str(),
            Name::Start(start) => start,
        }
    }
}

/// The sessions that the ledger knows, by whatever record. One can come more than once.
fn sessions(ledger: &Ledger) -> impl Iterator<Item = SessionKey> {
    // The list has no session that is only withdrawn from commits.
    let rows = session_list(ledger, &Filter::default()).into_iter();
    let linked = ledger.pairs().into_iter();
    let linked = linked.map(|pair| pair.session().clone());
    rows.map(|row| row.facts.key).chain(linked)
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
            Name::Id(_) | Name::Start(_) => name
                .among_captured(machine, layout, head, program)
                .map(Some),
            Name::Key(key) => Err(format!(
                "no captured or purged session has the key '{}', and the register is too large to look for it among the links. Capture the session, for example with '{program} import', then run the command again.",
                repeated(key.as_str())
            )),
        };
    };
    let is_linked = |key: &SessionKey| ledger.pairs().iter().any(|pair| pair.session() == key);
    // A list also has the sessions that only a record of a newer version is about. Nothing is known of those.
    let found = name.find(&ledger)?;
    let found = found.filter(|key| ledger.session(key).is_some() || is_linked(key));
    match found {
        None if ledger.unknown_format() > 0 => Err(format!(
            "whether a session '{}' is recorded here cannot be told: the register has records written by a newer gitregister that this one cannot read, and nothing was changed. Update gitregister, then run the command again.",
            repeated(name.given())
        )),
        found => Ok(found),
    }
}

/// The one session whose session ID or whose agent's own ID has this start, if there is any. The error is that there are
/// several, whichever of the two IDs of each has it.
fn only(
    start: &str,
    known: impl Iterator<Item = SessionKey>,
) -> Result<Option<SessionKey>, String> {
    let digits = as_digits(start);
    let has_digits = |key: &SessionKey| {
        let digits = digits.as_deref();
        digits.is_some_and(|digits| key.id().as_str().starts_with(digits))
    };
    let fitting = known.filter(|key| key.native().starts_with(start) || has_digits(key));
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
        "'{}' is the start of the IDs of {} sessions: {}. Give the key of one, or more characters of its ID.",
        repeated(start),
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

/// The same for what can only be the start of an agent's own ID. Which sessions have it would take a look at every record.
fn only_of_the_agent(start: &str) -> String {
    format!(
        "'{}' can only be an agent's own ID or its start, and the register is too large for its links to be read: a session that only a link names may have the same start. Give the key of the session, such as my-agent:run_42.",
        repeated(start)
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
mod tests;
