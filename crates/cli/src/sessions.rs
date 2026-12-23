//! `sessions`: the list of what is recorded, the newest first (REQ-QUERY-005).

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionId};
use register_core::json::Json;
use register_core::query::{Filter, SessionFacts, SessionRow, session_list, sort_rows};
use register_host::{Host, Layout, Limits, Store, StoreError};
use register_render::terminal::Safe;

use crate::advice;
use crate::code::Code;
use crate::content::{Content, contents, has_moved, has_unknown_classes};
use crate::machine::Machine;
use crate::named::ids_below;
use crate::output::{Answer, integer};
use crate::place::enter_store;
use crate::view::{Shown, UNKNOWN_CLASSES, agent, present, steps};
use crate::words::{digits, minute, repeated, things};

/// The most commits of a range whose sessions are looked for.
const MAX_COMMITS: usize = 10_000;

/// How many sessions of a ledger that is too large to be read whole are read at once.
const SESSIONS_AT_ONCE: usize = 2_000;

/// How often the store is read again when somebody wrote meanwhile.
const MAX_RESTARTS: usize = 3;

/// The most characters of a title in a row.
const TITLE_CHARS: usize = 60;

/// The arguments.
#[derive(Debug, Clone, Copy, Default)]
pub struct Asked<'a> {
    pub provider: Option<&'a str>,
    pub range: Option<&'a str>,
    pub paths: &'a [&'a str],
}

/// What the list is of.
struct Found {
    rows: Vec<(SessionRow, Content)>,
    /// What the number of commits of a session counts.
    counted: Counted,
    has_unknown_classes: bool,
    /// Whether a range was asked for in a clone that may lack a part of it.
    is_cut: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Counted {
    /// Every commit that a session is linked to.
    All,
    /// Those that were asked for.
    InRange,
    /// Nothing, because the ledger is too large.
    Nothing,
}

/// The answer of `gitregister sessions`. `limits` say how large a ledger is read whole.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, limits: Limits, program: &str) -> Answer {
    match find(machine, asked, limits, program) {
        Ok(found) => Answer {
            json: json(&found),
            ..Answer::done(lines(&found, asked, program))
        },
        Err(problem) => Answer::failed(problem),
    }
}

fn find(
    machine: &mut impl Machine,
    asked: &Asked<'_>,
    limits: Limits,
    program: &str,
) -> Result<Found, String> {
    let layout = enter_store(machine, program)?;
    let mut is_cut = false;
    let mut commits = None;
    if asked.range.is_some() || !asked.paths.is_empty() {
        let range = asked.range.unwrap_or("HEAD");
        let mut code = Code::new(machine, &layout, program)?;
        let found = code.range(range, asked.paths, MAX_COMMITS)?;
        let found = found.map_err(|count| {
            format!(
                "'{}' has {} commits, and the sessions of at most {} are looked for. Name a shorter range, such as HEAD~100..HEAD.",
                repeated(range),
                digits(count),
                digits(MAX_COMMITS as u64)
            )
        })?;
        commits = Some(
            found
                .into_iter()
                .map(|commit| commit.id)
                .collect::<Vec<_>>(),
        );
        is_cut = code.is_shallow()?;
    }
    let of_store = |error| advice::of_store(&error, program);
    let mut restarts = 0;
    loop {
        let head = Store::new(machine, &layout, limits).ledger_head();
        let Some(head) = head.map_err(of_store)? else {
            return Ok(Found {
                rows: Vec::new(),
                counted: Counted::All,
                has_unknown_classes: false,
                is_cut,
            });
        };
        let listed = match &commits {
            Some(commits) => of_commits(machine, &layout, limits, &head, commits, asked.provider),
            None => whole(machine, &layout, limits, &head, asked.provider),
        };
        let (rows, counted, has_unknown_classes) = listed.map_err(of_store)?;
        let facts: Vec<&SessionFacts> = rows.iter().map(|row| &row.facts).collect();
        let found = contents(machine, &layout, &facts).map_err(of_store)?;
        let has_moved = has_moved(machine, &layout, &head, &found).map_err(of_store)?;
        if has_moved && restarts < MAX_RESTARTS {
            restarts += 1;
            continue;
        }
        return Ok(Found {
            rows: rows.into_iter().zip(found).collect(),
            counted,
            has_unknown_classes,
            is_cut,
        });
    }
}

type Listed = (Vec<SessionRow>, Counted, bool);

/// The sessions that are linked to one of these commits.
fn of_commits<H: Host>(
    machine: &mut H,
    layout: &Layout,
    limits: Limits,
    head: &CommitId,
    commits: &[CommitId],
    provider: Option<&str>,
) -> Result<Listed, StoreError> {
    let mut store = Store::new(machine, layout, limits);
    let part = store.read_ledger_part(head, commits, &[])?;
    let set: BTreeSet<CommitId> = commits.iter().cloned().collect();
    let filter = Filter {
        provider,
        commits: Some(&set),
    };
    let rows = session_list(&part.ledger, &filter);
    let ids: Vec<SessionId> = rows.iter().map(|row| row.facts.key.id().clone()).collect();
    let about = store.read_ledger_part(head, &[], &ids)?;
    // Both are parts of one ledger, so they have no path with two contents.
    let ledger = part.ledger.merge(&about.ledger);
    let ledger = ledger.map_err(|_| StoreError::Unexpected {
        operation: "cat-file",
    })?;
    let rows = session_list(&ledger, &filter);
    Ok((rows, Counted::InRange, part.has_unknown_classes))
}

/// Every session. Of a ledger that is too large to be read whole the links are not read, and so not counted.
fn whole<H: Host>(
    machine: &mut H,
    layout: &Layout,
    limits: Limits,
    head: &CommitId,
    provider: Option<&str>,
) -> Result<Listed, StoreError> {
    let filter = Filter {
        provider,
        commits: None,
    };
    match Store::new(machine, layout, limits).read_ledger(head) {
        Ok(ledger) => {
            let rows = session_list(&ledger, &filter);
            return Ok((rows, Counted::All, has_unknown_classes(&ledger)));
        }
        Err(StoreError::TooLarge { .. }) => {}
        Err(error) => return Err(error),
    }
    let directories = ["sessions/", "tombstones/"].map(str::to_string);
    let ids: Vec<SessionId> = ids_below(machine, head, &directories)?
        .into_iter()
        .collect();
    let mut store = Store::new(machine, layout, limits);
    let mut rows = Vec::new();
    let mut has_unknown_classes = false;
    let mut waiting: Vec<&[SessionId]> = ids.rchunks(SESSIONS_AT_ONCE).collect();
    while let Some(some) = waiting.pop() {
        match store.read_ledger_part(head, &[], some) {
            Ok(part) => {
                rows.extend(session_list(&part.ledger, &filter));
                has_unknown_classes = part.has_unknown_classes;
            }
            // Fewer at once are smaller.
            Err(StoreError::TooLarge { .. }) if some.len() > 1 => {
                let (one, other) = some.split_at(some.len() / 2);
                waiting.extend([one, other]);
            }
            Err(error) => return Err(error),
        }
    }
    sort_rows(&mut rows);
    Ok((rows, Counted::Nothing, has_unknown_classes))
}

fn lines(found: &Found, asked: &Asked<'_>, program: &str) -> Vec<Safe> {
    let mut lines = Vec::new();
    if found.rows.is_empty() {
        let is_filtered =
            asked.provider.is_some() || asked.range.is_some() || !asked.paths.is_empty();
        lines.push(match is_filtered {
            true => "No session is recorded that fits.".to_string(),
            false => format!(
                "No session is recorded yet. '{program} import <file>' records one from its transcript."
            ),
        });
    }
    let rows: Vec<Vec<String>> = found.rows.iter().map(|row| cells(row, found)).collect();
    let columns = rows.first().map_or(0, Vec::len);
    let width = |column: usize| {
        let cells = rows.iter().filter_map(|row| row.get(column));
        cells.map(|cell| cell.chars().count()).max().unwrap_or(0)
    };
    let widths: Vec<usize> = (0..columns).map(width).collect();
    for row in &rows {
        let cells = row.iter().zip(&widths);
        let cells: Vec<String> = cells
            .filter(|(_, width)| **width > 0)
            .map(|(cell, width)| format!("{cell:width$}"))
            .collect();
        lines.push(cells.join("  ").trim_end().to_string());
    }
    if found.counted == Counted::Nothing {
        lines.push(
            "The register is too large to count the commits of each session here. 'sessions <range>' counts those of a range."
                .to_string(),
        );
    }
    if found.is_cut {
        lines.push(
            "This clone is shallow: a range has only those of its commits that are here."
                .to_string(),
        );
    }
    if found.has_unknown_classes || found.rows.iter().any(|(row, _)| row.facts.newer_format) {
        lines.push(UNKNOWN_CLASSES.to_string());
    }
    lines.iter().map(|line| Safe::escape(line)).collect()
}

/// The cells of a row, as they are shown: the widths of the columns come from them.
fn cells((row, content): &(SessionRow, Content), found: &Found) -> Vec<String> {
    let shown = Shown {
        facts: &row.facts,
        content,
    };
    let body = shown.body();
    let commits = things(row.commits as u64, "commit");
    let mut state = shown.state().as_str().to_string();
    if shown.is_diverged() {
        state.push_str(", diverged");
    }
    if row.facts.newer_format {
        state.push_str(", may be incomplete");
    }
    let cells = [
        row.facts.key.as_str().to_string(),
        body.map(agent).unwrap_or_default(),
        body.map(|body| minute(body.ended())).unwrap_or_default(),
        body.map(steps).unwrap_or_default(),
        match found.counted {
            Counted::All => commits,
            Counted::InRange => format!("{commits} in range"),
            Counted::Nothing => String::new(),
        },
        state,
        shown.title().map(start_of).unwrap_or_default(),
    ];
    let safe = cells.iter().map(|cell| Safe::escape(cell).to_string());
    safe.collect()
}

/// The start of a title, for a row that stays readable.
fn start_of(title: &str) -> String {
    match title.char_indices().nth(TITLE_CHARS) {
        Some((end, _)) => format!("{}…", title.get(..end).unwrap_or_default().trim_end()),
        None => title.to_string(),
    }
}

fn json(found: &Found) -> Vec<(String, Json)> {
    let sessions = found.rows.iter().map(|(row, content)| {
        let shown = Shown {
            facts: &row.facts,
            content,
        };
        let mut members = shown.json();
        let commits = integer(row.commits as u64);
        let name = match found.counted {
            Counted::All => Some("commits"),
            Counted::InRange => Some("commitsInRange"),
            Counted::Nothing => None,
        };
        members.extend(name.map(|name| (name.to_string(), commits)));
        Json::Object(members)
    });
    present([
        ("sessions", Some(Json::Array(sessions.collect()))),
        ("rangeIsCut", Some(Json::Bool(found.is_cut))),
        (
            "mayBeIncomplete",
            Some(Json::Bool(found.has_unknown_classes)),
        ),
    ])
}
