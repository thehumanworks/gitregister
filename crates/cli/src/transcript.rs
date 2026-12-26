//! `transcript`: one session, whole, in the form that was asked for (REQ-QUERY-005).
//!
//! It prints a whole transcript or nothing (ARCHITECTURE section 7.5). What the ledger knows of a session without one is
//! what `show` and `sessions` print.

mod missing;

use register_adapters::{AdapterError, Links};
use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::ledger::Ledger;
use register_core::query::{
    Current, Standing, removed_at, session_facts, showing, started_sessions,
};
use register_core::record::Manifest;
use register_core::session_tree::SessionTreeProblem;
use register_host::{Host, Layout, SessionContent, StoreError};
use register_render::{Kinds, Session};

use crate::advice;
use crate::content::{has_records_of_any_session, read};
use crate::machine::Machine;
use crate::named::{self, short, whole_ledger};
use crate::output::{Answer, Form, Page};
use crate::place::{enter_store, open};
use crate::view::UNKNOWN_CLASSES;
use crate::words::repeated;

use missing::{
    Missing, all_scrubbed, damaged, never_captured, newer, not_here, purged, scrubbed_one,
};

/// How often the store is read again when somebody wrote meanwhile.
const MAX_RESTARTS: usize = 3;

/// The fewest digits of a snapshot ID that name a snapshot.
const FEWEST_DIGITS: usize = 8;

/// The arguments.
pub struct Asked<'a> {
    pub session: &'a str,
    pub form: Form,
    pub kinds: Kinds,
    /// A snapshot ID, or the start of one.
    pub snapshot: Option<&'a str>,
}

/// What the ledger has of a session.
struct Known {
    ledger: Ledger,
    /// The commits that it is linked to. None when the ledger is too large to look for them.
    links: Option<Vec<CommitId>>,
    /// Whether there is a link or a withdrawal of a newer format, of whatever commit. It does not say of which session.
    has_newer_links: bool,
    /// Whether a record of a newer format can be about the session.
    may_be_incomplete: bool,
}

/// What there is to show.
enum Chosen {
    Shown(Current),
    Nothing(Missing),
}

/// The answer of `gitregister transcript`.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    find(machine, asked, program).unwrap_or_else(Answer::failed)
}

fn find(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Result<Answer, String> {
    let layout = enter_store(machine, program)?;
    let of_store = |error| advice::of_store(&error, program);
    let name = named::parse(asked.session, program)?;
    let mut restarts = 0;
    loop {
        let head = open(machine, &layout).ledger_head().map_err(of_store)?;
        let Some(head) = head else {
            let key = name.among(&Ledger::new(), program)?;
            return Ok(never_captured(&key, program).answer(&key));
        };
        let whole = whole_ledger(&mut open(machine, &layout), &head).map_err(of_store)?;
        let key = match &whole {
            Some(ledger) => name.among(ledger, program)?,
            None => name.among_captured(machine, &layout, &head, program)?,
        };
        let known = known(machine, &layout, &head, whole, &key).map_err(of_store)?;
        let current = match choose(&known.ledger, &key, asked.snapshot, program)? {
            Chosen::Shown(current) => current,
            Chosen::Nothing(missing) => return Ok(missing.answer(&key)),
        };
        let content = open(machine, &layout).read_session_content(&key, Some(&current.shown));
        let content = match content {
            Err(StoreError::Session { error, .. })
                if error.problem == SessionTreeProblem::Newer =>
            {
                return Ok(newer(&key).answer(&key));
            }
            Err(
                error @ (StoreError::Session { .. }
                | StoreError::SessionCommit { .. }
                | StoreError::TooLarge { .. }
                | StoreError::Damaged { .. }),
            ) => {
                let why = advice::of_unreadable_store(&error, &layout, program);
                return Ok(damaged(&key, &why).answer(&key));
            }
            content => content.map_err(of_store)?,
        };
        let content = content.and_then(|content| {
            let manifest = content.tree().manifest(&current.shown)?.clone();
            content.transcript()?;
            Some((manifest, content))
        });
        if content.is_none() && restarts < MAX_RESTARTS {
            // A capture that replaced the snapshot meanwhile makes it look as if it had never been here.
            let now = open(machine, &layout).ledger_head().map_err(of_store)?;
            if now.as_ref() != Some(&head) {
                restarts += 1;
                continue;
            }
        }
        let Some((manifest, content)) = content else {
            return Ok(not_here(&key, program).answer(&key));
        };
        return Ok(
            match page(asked, &key, &known, &current, manifest, content, program) {
                Ok(answer) => answer,
                Err(missing) => missing.answer(&key),
            },
        );
    }
}

/// What the ledger has of the session. The links of a session are among those of all commits, so they are known only from
/// the whole ledger, which is none when it is over the limits.
fn known(
    machine: &mut impl Host,
    layout: &Layout,
    head: &CommitId,
    whole: Option<Ledger>,
    key: &SessionKey,
) -> Result<Known, StoreError> {
    let is_newer = |ledger: &Ledger| ledger.has_unknown_format_of_session(key.id());
    Ok(match whole {
        Some(ledger) => {
            let pairs = ledger.pairs().into_iter();
            let pairs = pairs.filter(|pair| pair.session() == key && !pair.links().is_empty());
            let links = pairs.map(|pair| pair.commit().clone()).collect();
            Known {
                links: Some(links),
                has_newer_links: has_newer_links(&ledger),
                may_be_incomplete: has_records_of_any_session(&ledger) || is_newer(&ledger),
                ledger,
            }
        }
        None => {
            let ids = [key.id().clone()];
            let part = open(machine, layout).read_ledger_part(head, &[], &ids)?;
            Known {
                links: None,
                has_newer_links: false,
                may_be_incomplete: part.has_unknown_classes || is_newer(&part.ledger),
                ledger: part.ledger,
            }
        }
    })
}

fn has_newer_links(ledger: &Ledger) -> bool {
    let records = ["links/", "voids/"].map(|class| ledger.records_under(class));
    let mut records = records.into_iter().flatten();
    records.any(|(_, stored)| stored.known().is_none())
}

/// The snapshot to show: the one that was asked for, or the one that readers show (FORMATS section 3.3).
fn choose(
    ledger: &Ledger,
    key: &SessionKey,
    asked: Option<&str>,
    program: &str,
) -> Result<Chosen, String> {
    let facts = session_facts(ledger, key);
    let (current, scrubbed) = match facts.standing {
        Standing::Purged { at } => return Ok(Chosen::Nothing(purged(key, at, program))),
        Standing::NeverCaptured if facts.newer_format => return Ok(Chosen::Nothing(newer(key))),
        Standing::NeverCaptured => return Ok(Chosen::Nothing(never_captured(key, program))),
        Standing::NoSnapshot { scrubbed } => (None, scrubbed),
        Standing::Current(current) => {
            let scrubbed = current.scrubbed.clone();
            (Some(current), scrubbed)
        }
    };
    let at = |snapshot| removed_at(ledger, key, Some(snapshot));
    let Some(asked) = asked else {
        return Ok(match current {
            Some(current) => Chosen::Shown(current),
            None => {
                let last = scrubbed.iter().filter_map(at).max();
                Chosen::Nothing(all_scrubbed(key, last, program))
            }
        });
    };
    let start = asked.to_ascii_lowercase();
    let is_hex = start.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !is_hex || !(FEWEST_DIGITS..=64).contains(&start.len()) {
        return Err(format!(
            "'{}' is no snapshot ID. Give at least {FEWEST_DIGITS} of its digits; '{program} sessions --json' has them.",
            repeated(asked)
        ));
    }
    let is_any_left = current.is_some();
    let shown: Vec<SnapshotId> = match current {
        Some(current) => [vec![current.shown], current.others].concat(),
        None => Vec::new(),
    };
    let all = shown.iter().chain(&scrubbed);
    let fitting: Vec<&SnapshotId> = all.filter(|id| id.as_str().starts_with(&start)).collect();
    match fitting.as_slice() {
        [one] => Ok(match showing(ledger, key, one) {
            Some(current) => Chosen::Shown(current),
            None if is_any_left => Chosen::Nothing(scrubbed_one(key, one, at(one), program)),
            None => Chosen::Nothing(all_scrubbed(key, at(one), program)),
        }),
        [] => Err(format!(
            "{} has no current snapshot whose ID starts with '{start}'. '{program} sessions --json' has the IDs of those that it has.",
            key.as_str()
        )),
        _ => Err(format!(
            "several snapshots of {} have IDs that start with '{start}'. Give more digits.",
            key.as_str()
        )),
    }
}

/// The answer with the whole session, unless what is stored cannot be read.
fn page(
    asked: &Asked<'_>,
    session: &SessionKey,
    known: &Known,
    current: &Current,
    manifest: Manifest,
    content: SessionContent,
    program: &str,
) -> Result<Answer, Missing> {
    let key = session.as_str();
    if !current.is_described_by(&manifest) {
        let why = format!(
            "The ledger does not describe the manifest that is stored here. Run '{program} doctor' to check the register."
        );
        return Err(damaged(session, &why));
    }
    // It is read here once, so that nothing is printed of one that cannot be read.
    match read(&manifest, content.transcript().unwrap_or_default()) {
        Ok(_) => {}
        Err(AdapterError::UnsupportedFormat | AdapterError::Newer) => return Err(newer(session)),
        Err(error) => {
            let why = format!("{error}. Run '{program} doctor' to check the register.");
            return Err(damaged(session, &why));
        }
    }
    let mut notes = Vec::new();
    if current.diverged() {
        let others = current.others.iter();
        let others: Vec<String> = others
            .map(|id| format!("--snapshot {}", short(id.as_str())))
            .collect();
        notes.push(format!(
            "{key} has diverged: this is snapshot {}. Print the others with {}.",
            short(current.shown.as_str()),
            others.join(" or ")
        ));
    }
    let links = known.links.clone();
    let is_part = known.has_newer_links;
    // Without the links the ledger was not read whole. The JSON form does not say it, and it takes a look at every session.
    let is_counted = links.is_some() && !matches!(asked.form, Form::Json);
    let started = is_counted.then(|| {
        let started = started_sessions(&known.ledger);
        started.get(session).copied().unwrap_or_default()
    });
    // Any session can be one that this one started, so a record of a newer format about any can change the count.
    if known.may_be_incomplete || (is_counted && known.ledger.unknown_format() > 0) {
        notes.push(UNKNOWN_CLASSES.to_string());
    }
    let page = written(
        manifest,
        links,
        is_part,
        content,
        asked.form,
        asked.kinds,
        started,
    );
    Ok(Answer {
        page: Some(page),
        notes,
        ..Answer::done(Vec::new())
    })
}

/// The page. `is_part` says that `links` may not be all, and `started` how many sessions this one started, if that is known.
fn written(
    manifest: Manifest,
    links: Option<Vec<CommitId>>,
    is_part: bool,
    content: SessionContent,
    form: Form,
    kinds: Kinds,
    started: Option<u64>,
) -> Page {
    Box::new(move |sheet| {
        let session = Session {
            manifest: &manifest,
            links: match &links {
                Some(links) if is_part => Links::Part(links),
                Some(links) => Links::Whole(links),
                None => Links::NotRead,
            },
        };
        // The same bytes were read before, to know that they can be.
        let entries = read(&manifest, content.transcript().unwrap_or_default());
        let entries = entries.map_err(|_| std::fmt::Error)?;
        sheet.session(form, &session, entries, kinds, started)
    })
}
