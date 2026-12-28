//! The page of a session, and which session a request names.

use std::fmt::Write;

use register_adapters::{AdapterError, Entry, Links, write_summary};
use register_core::http::{OPEN_THE_ADDRESS, SessionName, View};
use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::ledger::Ledger;
use register_core::query::{SessionFacts, Standing, session_facts, started_sessions};
use register_core::record::SessionEntry;
use register_core::session_tree::SessionTreeProblem;
use register_host::{Host, Layout, SessionContent, StoreError};
use register_render::html::viewer::{Register, SessionPage, session_page};
use register_render::terminal::JsonText;

use super::commits::written;
use super::{Problem, waiting};
use crate::advice;
use crate::content::{Content, older_in, read};
use crate::machine::Machine;
use crate::named::{self, Name, whole_ledger};
use crate::place::{enter_store, open};

/// How often the store is read again when somebody wrote meanwhile.
const MAX_RESTARTS: usize = 3;

const NO_SESSION: &str = "The register has no session with this ID or key.";

/// The session that a request names, when a record of the ledger is about it, with the commit of that ledger.
pub fn find(
    machine: &mut impl Machine,
    layout: &Layout,
    name: &SessionName,
    program: &str,
) -> Result<(CommitId, SessionKey), Problem> {
    let name = match name {
        SessionName::Id(id) => Name::Digits(id.as_str().to_string()),
        SessionName::Key(key) => Name::Key(key.clone()),
    };
    let head = open(machine, layout).ledger_head();
    let head = head.map_err(|error| advice::of_store(&error, program))?;
    let key = named::known(machine, layout, head.as_ref(), &name, program)?;
    head.zip(key)
        .ok_or_else(|| Problem::NotFound(format!("{NO_SESSION} {OPEN_THE_ADDRESS}")))
}

/// The page of a session.
pub fn page(
    machine: &mut impl Machine,
    name: &SessionName,
    view: &View,
    program: &str,
) -> Result<Vec<u8>, Problem> {
    let layout = enter_store(machine, program)?;
    let of_store = |error| advice::of_store(&error, program);
    let mut restarts = 0;
    let (known, content, held) = loop {
        let (head, key) = find(machine, &layout, name, program)?;
        let known = known(machine, &layout, &head, &key).map_err(of_store)?;
        let (content, held) = content(machine, &layout, &known.facts).map_err(of_store)?;
        if held.is_none() && restarts < MAX_RESTARTS {
            // A capture that replaced the snapshot meanwhile makes it look as if it had never been here.
            let now = open(machine, &layout).ledger_head().map_err(of_store)?;
            if now.as_ref() != Some(&head) {
                restarts += 1;
                continue;
            }
        }
        break (known, content, held);
    };
    let page = SessionPage {
        facts: &known.facts,
        content: content.borrowed(),
        links: known.links(),
        started: known.started,
        view,
        register: Register {
            waiting: waiting(machine, &layout, program)?,
            has_unknown_classes: known.may_be_incomplete,
        },
    };
    written(|out| session_page(&page, entries(&content, held.as_ref()), out))
}

/// The document of a session without a transcript to print: what the ledger with this commit has of it (FORMATS section 5.2).
pub fn summary(
    machine: &mut impl Machine,
    layout: &Layout,
    (head, key): &(CommitId, SessionKey),
    program: &str,
) -> Result<Vec<u8>, Problem> {
    let known = known(machine, layout, head, key);
    let known = known.map_err(|error| advice::of_store(&error, program))?;
    let body = match &known.facts.standing {
        Standing::Current(current) => current.entry().map(SessionEntry::body),
        _ => None,
    };
    written(|out| {
        write_summary(key, body, known.links(), &mut JsonText::new(out))?;
        out.write_char('\n')
    })
}

/// What the ledger has of a session.
struct Known {
    facts: SessionFacts,
    /// The commits that it is linked to. None when the ledger is too large to look for them.
    links: Option<Vec<CommitId>>,
    /// How many sessions it started, under the same condition.
    started: Option<u64>,
    /// Whether there is a link or a withdrawal of a newer format, of whatever commit. It does not say of which session.
    has_newer_links: bool,
    /// Whether a record of a newer format can be about the session, or about one that it started.
    may_be_incomplete: bool,
}

impl Known {
    fn links(&self) -> Links<'_> {
        match &self.links {
            Some(links) if self.has_newer_links => Links::Part(links),
            Some(links) => Links::Whole(links),
            None => Links::NotRead,
        }
    }
}

/// As `transcript` reads it.
fn known(
    host: &mut impl Host,
    layout: &Layout,
    head: &CommitId,
    key: &SessionKey,
) -> Result<Known, StoreError> {
    let mut store = open(host, layout);
    let Some(ledger) = whole_ledger(&mut store, head)? else {
        let part = store.read_ledger_part(head, &[], std::slice::from_ref(key.id()))?;
        return Ok(Known {
            facts: session_facts(&part.ledger, key),
            links: None,
            started: None,
            has_newer_links: false,
            may_be_incomplete: part.has_unknown_classes,
        });
    };
    let pairs = ledger.pairs().into_iter();
    let pairs = pairs.filter(|pair| pair.session() == key && !pair.links().is_empty());
    Ok(Known {
        facts: session_facts(&ledger, key),
        links: Some(pairs.map(|pair| pair.commit().clone()).collect()),
        started: Some(started_sessions(&ledger).remove(key).unwrap_or_default()),
        has_newer_links: has_newer_links(&ledger),
        may_be_incomplete: ledger.unknown_format() > 0,
    })
}

fn has_newer_links(ledger: &Ledger) -> bool {
    let records = ["links/", "voids/"].map(|class| ledger.records_under(class));
    let mut records = records.into_iter().flatten();
    records.any(|(_, stored)| stored.known().is_none())
}

/// What this clone holds of the snapshot that is shown, with its transcript when that can be read.
fn content(
    host: &mut impl Host,
    layout: &Layout,
    facts: &SessionFacts,
) -> Result<(Content, Option<SessionContent>), StoreError> {
    let Standing::Current(current) = &facts.standing else {
        return Ok((Content::NotHere, None));
    };
    let shown: &SnapshotId = &current.shown;
    let held = match open(host, layout).read_shown_content(&facts.key, shown) {
        Ok(held) => held,
        Err(StoreError::Session { error, .. }) if error.problem == SessionTreeProblem::Newer => {
            return Ok((Content::Newer, None));
        }
        Err(
            StoreError::Session { .. }
            | StoreError::SessionCommit { .. }
            | StoreError::TooLarge { .. }
            | StoreError::Damaged { .. },
        ) => return Ok((Content::Damaged, None)),
        Err(error) => return Err(error),
    };
    let Some(held) = held else {
        let mut store = open(host, layout);
        let own = store.read_session(&facts.key)?;
        let Some((own, head)) = own.zip(store.ledger_head()?) else {
            return Ok((Content::NotHere, None));
        };
        let ids = [facts.key.id().clone()];
        let ledger = store.read_ledger_part(&head, &[], &ids)?.ledger;
        // Its log is not shown, so that nobody takes it for the current one.
        let older = older_in(&ledger, &own);
        return Ok((older.map_or(Content::NotHere, Content::Older), None));
    };
    let (Some(manifest), Some(transcript)) = (held.tree().manifest(shown), held.transcript())
    else {
        return Ok((Content::NotHere, None));
    };
    if !current.is_described_by(manifest) {
        return Ok((Content::Damaged, None));
    }
    // It is begun here once, so that the page does not promise what cannot be read.
    Ok(match read(manifest, transcript) {
        Ok(_) => (Content::Here(Box::new(manifest.clone())), Some(held)),
        Err(AdapterError::UnsupportedFormat | AdapterError::Newer) => (Content::Newer, None),
        Err(_) => (Content::Damaged, None),
    })
}

/// The entries of the transcript that is here.
fn entries<'h>(
    content: &Content,
    held: Option<&'h SessionContent>,
) -> Option<impl Iterator<Item = Entry> + Clone + use<'h>> {
    let (Content::Here(manifest), Some(held)) = (content, held) else {
        return None;
    };
    read(manifest, held.transcript()?).ok()
}
