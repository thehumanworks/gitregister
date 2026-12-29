//! `scrub` (REQ-PRIV-003). Redact in memory first. Before the ledger declares an old snapshot dead there must be a
//! durable ref to its replacement (Scrub.tla, D71). Deletions then use the same remote machinery as a purge.

mod fetch;
mod get;
mod report;

use std::collections::BTreeSet;

use register_core::ids::{SessionKey, Time};
use register_core::ledger::Ledger;
use register_core::plan::{Snapshot, StorePlan, Transcript, Word};
use register_core::sync::purge::{Kind, Purging};
use register_core::sync::scrub::{self, Item};
use register_host::{Applied, Layout, Limits, Locked, StoreError};

use crate::machine::Machine;
use crate::named::Name;
use crate::output::Answer;
use crate::place::{enter_store, open, still_there, take_lock};
use crate::purge::{Visited, here};
use crate::sync::copies::Copies;
use crate::sync::purging::{self, Note};
use crate::sync::removal::{self, May};
use crate::sync::scrubbing;
use crate::sync::synced::{Asking, Signatures, Wish};
use crate::{advice, config, link, named};

struct Done {
    session: SessionKey,
    snapshots: Vec<Item>,
    source: Option<String>,
    remotes: Vec<Visited>,
    problems: Vec<String>,
}

/// The result of one scrub. No dry run takes the lock, drains the queue or uses the network.
pub fn run(machine: &mut impl Machine, session: &str, is_dry: bool, program: &str) -> Answer {
    match command(machine, session, is_dry, program) {
        Ok(done) => report::answer(&done, is_dry, program),
        Err(problem) => Answer::failed(problem),
    }
}

fn command(
    machine: &mut impl Machine,
    session: &str,
    is_dry: bool,
    program: &str,
) -> Result<Done, String> {
    let layout = enter_store(machine, program)?;
    let name = named::parse(session, program)?;
    let lock = if is_dry {
        None
    } else {
        Some(take_lock(machine, &layout, program)?)
    };
    let local = here_first(machine, &layout, &name, lock, program);
    if lock.is_some() {
        let _ = machine.unlock(&layout.lock());
        still_there(machine, program)?;
    }
    let (mut done, waiting) = local?;
    if let Some(waiting) = waiting {
        let asking = Asking {
            wish: Wish::Plain,
            is_dry,
            limits: Limits::default(),
            program,
            before: None,
        };
        for one in waiting.remotes() {
            let remote = &one.remote;
            if is_dry {
                let place = removal::place(machine, &layout, remote, program);
                done.remotes.push(Visited::Would(remote.clone(), place));
                continue;
            }
            let removed = removal::remove(
                machine,
                &layout,
                remote,
                &done.session,
                May::DeleteAsOrdered,
                &mut Signatures::default(),
                &asking,
            );
            still_there(machine, program)?;
            done.problems.extend(removed.not_noted.clone());
            done.remotes.push(Visited::Tried(Box::new(removed)));
        }
    }
    Ok(done)
}

/// One hold, from the last question for a purge to the first removal of objects. Nothing sent, and no persistent
/// change if a missing snapshot and a remote that did not answer make a decision unsafe (D57).
fn here_first(
    machine: &mut impl Machine,
    layout: &Layout,
    name: &Name,
    lock: Option<Locked>,
    program: &str,
) -> Result<(Done, Option<Purging>), String> {
    let of_store = |error| advice::of_store(&error, program);
    let found = here::look(machine, layout, name, program)?;
    let session = found.session;
    let id = session.id();
    let earlier = purging::read(machine, layout, id).map_err(|e| advice::of_host(&e, program))?;
    let earlier = match earlier {
        Some(Note::Known(note)) if note.kind() == Kind::Purge => {
            return Err(purged(&session, program));
        }
        Some(Note::Known(note)) => Some(note),
        Some(Note::Damaged | Note::Newer) => {
            return Err(format!(
                "The deletion file of {} cannot be read. Check it with a newer gitregister before scrubbing.",
                session.as_str()
            ));
        }
        None => None,
    };
    let overview = open(machine, layout).overview().map_err(of_store)?;
    let ledger = match &overview.ledger {
        None => Ledger::new(),
        Some(head) => {
            open(machine, layout)
                .read_ledger_part(head, &[], std::slice::from_ref(id))
                .map_err(of_store)?
                .ledger
        }
    };
    let none = || {
        format!(
            "There is no capture of {} to scrub. Check the session with '{program} sessions'.",
            session.as_str()
        )
    };
    let state = ledger.session(&session).ok_or_else(none)?;
    if state.purged() {
        return Err(purged(&session, program));
    }
    if !scrub::readable(&ledger, &session) {
        return Err("A newer gitregister wrote this session. Use that version to scrub it.".into());
    }
    if state.current().is_empty() && earlier.is_none() {
        return Err(none());
    }
    let config = config::read(machine).map_err(|e| advice::of_config(&e, program))?;
    let copies = Copies::read(&mut open(machine, layout), &overview.remotes);
    let remotes = copies.may_hold(&session, purging::stamp(machine));
    let old_at = earlier.as_ref().map(Purging::at);
    let interrupted = old_at.filter(|at| !scrub::written(&session, *at, &ledger));
    let now = link::now(machine)?;
    // The time in a file distinguishes the current scrub from a completed earlier one, also within a clock tick.
    let mut at = interrupted.unwrap_or(now);
    while scrub::written(&session, at, &ledger) {
        at = Time::new(at.seconds().saturating_add(1))
            .ok_or("There is no later timestamp for this scrub. Check the clock and the session history before trying again.")?;
    }
    let mut note = Purging::scrub(&session, at, remotes, earlier.clone(), BTreeSet::new())
        .ok_or_else(|| purged(&session, program))?;
    note.order();
    let read = get::Read {
        layout,
        state: &state,
        program,
        lock,
        config: &config,
        source: found.here.source.as_deref(),
        ledger: &ledger,
    };
    let items = read.items(machine, note.remotes())?;
    let records = scrub::records(&ledger, &state, &items, at).map_err(|e| e.to_string())?;
    let done = Done {
        session: session.clone(),
        snapshots: items,
        source: found.here.source,
        remotes: Vec::new(),
        problems: Vec::new(),
    };
    let Some(lock) = lock else {
        return Ok((done, Some(note)));
    };
    let mut done = done;
    if records.is_empty() {
        let Some(mut earlier) = earlier else {
            return Ok((done, None));
        };
        if interrupted.is_some() {
            return Err(scrubbing::repeat(&session, program));
        }
        // Running the command by hand orders a deletion that was brought by a merge, too.
        earlier.order();
        note = earlier;
        purging::write(machine, layout, id, &note, program)?;
    } else {
        let head = overview.ledger;
        let old = overview.sessions.get(id).cloned();
        let mut additions = StorePlan::records(head.clone(), at, Word::Scrub, []);
        let new: Vec<_> = done
            .snapshots
            .iter()
            .filter_map(Item::replacement)
            .collect();
        if !new.is_empty() {
            let mut snapshots = Vec::new();
            let mut added: BTreeSet<_> = new
                .iter()
                .map(|one| one.manifest.snapshot_id().clone())
                .collect();
            if let Some(commit) = &old {
                let held = open(machine, layout)
                    .read_session_at(&session, commit)
                    .map_err(of_store)?;
                for snapshot in held.snapshots() {
                    if !added.contains(snapshot) {
                        snapshots.push(held.kept(snapshot).ok_or_else(|| {
                            format!("A transcript is missing. Run '{program} verify'.")
                        })?);
                    }
                }
            }
            snapshots.extend(new.iter().map(|new| Snapshot {
                manifest: new.manifest.clone(),
                transcript: Transcript::Hashed(&new.transcript),
            }));
            additions
                .replace_session(&session, old, snapshots)
                .map_err(|e| e.to_string())?;
            if found.here.snapshots == 0 || interrupted.is_some() && !note.held().is_empty() {
                note = Purging::scrub(&session, at, vec![], Some(note), std::mem::take(&mut added))
                    .ok_or_else(|| purged(&session, program))?;
            }
        }
        let ledger = StorePlan::records(head, at, Word::Scrub, records);
        purging::write(machine, layout, id, &note, program)?;
        for plan in [&additions, &ledger] {
            match open(machine, layout).apply(plan, lock).map_err(of_store)? {
                Applied::Moved => return Err(of_store(StoreError::Busy)),
                Applied::Done(_) => {}
            }
        }
    }
    if note.is_open_here()
        && let Err(problem) = scrubbing::finish(machine, layout, &mut note, lock, program)
    {
        done.problems.push(problem);
    }
    Ok((done, Some(note)))
}

fn purged(session: &SessionKey, program: &str) -> String {
    format!(
        "{} is purged or being purged. It cannot be scrubbed. Run '{program} status' to check for unfinished deletions.",
        session.as_str()
    )
}
