//! `transcript`: one session, whole, in the form that was asked for (REQ-QUERY-005).
//!
//! It prints a whole transcript or nothing (ARCHITECTURE section 7.5). What the ledger knows of a session without one is
//! what `show` and `sessions` print.

mod bring;
mod fetch;
pub(crate) use fetch::for_policy;
mod judged;
mod missing;
mod page;
mod told;

use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::ledger::Ledger;
use register_core::query::{Current, Standing, removed_at, session_facts, showing};
use register_core::session_tree::SessionTreeProblem;
use register_host::{Host, Layout, SessionContent, StoreError};
use register_render::Kinds;

use crate::advice;
use crate::content::{has_records_of_any_session, older_in};
use crate::machine::Machine;
use crate::named::{self, whole_ledger};
use crate::output::{Answer, Form};
use crate::place::{enter_store, open};
use crate::words::repeated;

use missing::{
    Missing, all_scrubbed, damaged, never_captured, newer, not_here, purged, scrubbed_one,
};
use page::{State, page};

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
    /// Whether remotes are asked for a transcript that is not here.
    pub fetch: bool,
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
    /// Nothing says that the session was captured.
    Unknown,
    /// The ledger says why there is none.
    Nothing(Missing),
}

/// What this clone has to say, and what it lacks.
struct Found {
    answer: Answer,
    /// None when a remote could add nothing: the transcript is printed, or the ledger says why there is none.
    lacks: Option<Lacks>,
}

/// A state of a session that a remote may have.
struct Lacks {
    session: SessionKey,
    /// Whether a record here says that the session was captured.
    is_captured: bool,
    /// Whether an older state is here.
    has_older: bool,
}

impl Found {
    /// What needs no remote.
    fn whole(answer: Answer) -> Found {
        Found {
            answer,
            lacks: None,
        }
    }
}

/// The answer of `gitregister transcript`.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    whole(machine, asked, program).unwrap_or_else(Answer::failed)
}

/// The same from this clone alone: no remote is asked, and none is named.
pub fn here(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    let found = enter_store(machine, program)
        .and_then(|layout| find(machine, &layout, asked, program))
        .map(|found| found.answer);
    found.unwrap_or_else(Answer::failed)
}

fn whole(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Result<Answer, String> {
    let layout = enter_store(machine, program)?;
    let found = find(machine, &layout, asked, program)?;
    let Some(lacks) = found.lacks else {
        return Ok(found.answer);
    };
    if asked.fetch {
        return fetch::fetch(machine, &layout, asked, lacks, program);
    }
    if lacks.has_older || !lacks.is_captured {
        return Ok(found.answer);
    }
    // Without the option no command uses the network for a transcript. It says who may have it.
    let elsewhere = fetch::who_has_it(machine, &layout, &lacks, asked, program)?;
    Ok(elsewhere.unwrap_or(found.answer))
}

/// Looks in this clone alone.
fn find(
    machine: &mut impl Machine,
    layout: &Layout,
    asked: &Asked<'_>,
    program: &str,
) -> Result<Found, String> {
    let of_store = |error| advice::of_store(&error, program);
    let name = named::parse(asked.session, program)?;
    let mut restarts = 0;
    loop {
        let head = open(machine, layout).ledger_head().map_err(of_store)?;
        let Some(head) = head else {
            let key = name.among(&Ledger::new(), program)?;
            return Ok(unknown(key, program));
        };
        let whole = whole_ledger(&mut open(machine, layout), &head).map_err(of_store)?;
        let key = match &whole {
            Some(ledger) => name.among(ledger, program)?,
            None => name.among_captured(machine, layout, &head, program)?,
        };
        let known = known(machine, layout, &head, whole, &key).map_err(of_store)?;
        let current = match choose(&known.ledger, &key, asked.snapshot, program)? {
            Chosen::Shown(current) => current,
            Chosen::Unknown => return Ok(unknown(key, program)),
            Chosen::Nothing(missing) => return Ok(Found::whole(missing.answer(&key))),
        };
        let content = open(machine, layout).read_shown_content(&key, &current.shown);
        let content = match content {
            Err(error) if error.is_about_content() => {
                let missing = unreadable(&key, &error, layout, program);
                return Ok(Found::whole(missing.answer(&key)));
            }
            content => content.map_err(of_store)?,
        };
        if content.is_none() && restarts < MAX_RESTARTS {
            // A capture that replaced the snapshot meanwhile makes it look as if it had never been here.
            let now = open(machine, layout).ledger_head().map_err(of_store)?;
            if now.as_ref() != Some(&head) {
                restarts += 1;
                continue;
            }
        }
        let (content, state) = match content {
            Some(content) => (
                Some((current.shown.clone(), content)),
                State::Current(&current),
            ),
            // Who names a snapshot gets no other.
            None if asked.snapshot.is_some() => (None, State::Older),
            None => {
                let older = older(machine, layout, &known.ledger, &key).map_err(of_store)?;
                (older, State::Older)
            }
        };
        let lacks = |has_older| Lacks {
            session: key.clone(),
            is_captured: true,
            has_older,
        };
        let content = content.and_then(|(shown, content)| {
            let manifest = content.tree().manifest(&shown)?.clone();
            Some((manifest, content))
        });
        let Some((manifest, content)) = content else {
            return Ok(Found {
                answer: not_here(&key, program).answer(&key),
                lacks: Some(lacks(false)),
            });
        };
        let page = page(asked, &key, &known, &state, manifest, content, program);
        return Ok(Found {
            lacks: matches!(state, State::Older).then(|| lacks(page.is_ok())),
            answer: page.unwrap_or_else(|missing| missing.answer(&key)),
        });
    }
}

/// A session that no record here says was captured. A remote whose ledger was not fetched since can know better.
fn unknown(session: SessionKey, program: &str) -> Found {
    Found {
        answer: never_captured(&session, program).answer(&session),
        lacks: Some(Lacks {
            session,
            is_captured: false,
            has_older: false,
        }),
    }
}

/// Why a transcript that is here cannot be read.
fn unreadable(key: &SessionKey, error: &StoreError, layout: &Layout, program: &str) -> Missing {
    match error {
        StoreError::Session { error, .. } if error.problem == SessionTreeProblem::Newer => {
            newer(key)
        }
        error => damaged(key, &advice::of_unreadable_store(error, layout, program)),
    }
}

/// The older state of a session that this clone captured, when the current one is not here (FORMATS section 3.3).
fn older(
    machine: &mut impl Machine,
    layout: &Layout,
    ledger: &Ledger,
    key: &SessionKey,
) -> Result<Option<(SnapshotId, SessionContent)>, StoreError> {
    let mut store = open(machine, layout);
    let Some(held) = store.read_session(key)? else {
        return Ok(None);
    };
    let Some(older) = older_in(ledger, &held) else {
        return Ok(None);
    };
    let id = older.snapshot_id().clone();
    let content = store.read_content(held, Some(&id))?;
    Ok(Some((id, content)))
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
        Standing::NeverCaptured => return Ok(Chosen::Unknown),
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
