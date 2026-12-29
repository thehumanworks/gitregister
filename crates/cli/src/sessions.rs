//! `sessions`: the list of what is recorded, the newest first (REQ-QUERY-005).

use std::collections::BTreeSet;

use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::json::Json;
use register_core::ledger::Ledger;
use register_core::query::{Filter, SessionFacts, SessionRow, session_list, sort_rows};
use register_core::record::Record;
use register_host::{Host, Layout, Limits, Store, StoreError};
use register_render::terminal::Safe;

use crate::advice;
use crate::code::Code;
use crate::content::{Content, contents, has_moved, has_records_of_any_session, touched_sessions};
use crate::drain::scan_captures::Planned;
use crate::machine::Machine;
use crate::named::{ids_below, whole_ledger};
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
    rows: Vec<Row>,
    /// What the number of commits of a session counts.
    counted: Counted,
    /// Whether a record of a newer format touches the list or a session in it.
    may_be_incomplete: bool,
    /// Whether a range was asked for in a clone that may lack a part of it.
    is_cut: bool,
}

/// A session of the list, with what the store holds of it.
struct Row {
    row: SessionRow,
    content: Content,
    /// Whether a link or a withdrawal of a newer format is about a commit of it that was asked for.
    is_touched: bool,
}

impl Row {
    fn shown(&self, counted: Counted) -> Shown<'_> {
        Shown {
            facts: &self.row.facts,
            content: &self.content,
            is_touched: self.is_touched,
            // Of a part of the ledger it would be the count of that part.
            started: (counted == Counted::All).then_some(self.row.started),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Counted {
    /// Every commit that a session is linked to.
    All,
    /// Those that were asked for.
    InRange,
    /// Nothing, because the ledger is too large for its links to be read.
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
        let found = code.range(asked.range, asked.paths, MAX_COMMITS)?;
        let found = found.map_err(|count| {
            format!(
                "'{}' has {} commits, and the sessions of at most {} are looked for. Name a shorter range, such as HEAD~100..HEAD.",
                repeated(range),
                digits(count),
                digits(MAX_COMMITS as u64)
            )
        })?;
        commits = Some(found);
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
                may_be_incomplete: false,
                is_cut,
            });
        };
        let listed = match &commits {
            Some(commits) => of_commits(machine, &layout, limits, &head, commits, asked.provider),
            None => whole(machine, &layout, limits, &head, asked.provider, &[]),
        };
        let listed = listed.map_err(of_store)?;
        let facts: Vec<&SessionFacts> = listed.rows.iter().map(|row| &row.facts).collect();
        let found = contents(machine, &layout, &facts).map_err(of_store)?;
        let has_moved = has_moved(machine, &layout, &head, &found).map_err(of_store)?;
        if has_moved && restarts < MAX_RESTARTS {
            restarts += 1;
            continue;
        }
        let rows = listed
            .rows
            .into_iter()
            .zip(found)
            .map(|(row, content)| Row {
                is_touched: listed.touched.contains(&row.facts.key),
                row,
                content,
            });
        let rows: Vec<Row> = rows.collect();
        let mut shown = rows.iter().map(|row| row.shown(listed.counted));
        return Ok(Found {
            may_be_incomplete: listed.has_newer || shown.any(|one| one.may_be_incomplete()),
            rows,
            counted: listed.counted,
            is_cut,
        });
    }
}

/// What the ledger says.
struct Listed {
    rows: Vec<SessionRow>,
    counted: Counted,
    /// Whether there is a record of a newer format that can be about any session.
    has_newer: bool,
    /// The sessions of commits that such a record is about.
    touched: BTreeSet<SessionKey>,
}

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
    Ok(Listed {
        rows: session_list(&ledger, &filter),
        counted: Counted::InRange,
        has_newer: part.has_unknown_classes || has_records_of_any_session(&part.ledger),
        touched: touched_sessions(&part.ledger, Some(&set)),
    })
}

/// The lines and the elements of the document for these sessions, as the whole list has them. `planned` is what a dry run would have
/// stored: it counts as if it was.
pub fn rows_of(
    machine: &mut impl Machine,
    layout: &Layout,
    limits: Limits,
    only: &BTreeSet<SessionKey>,
    planned: &Planned,
    program: &str,
) -> Result<(Vec<Safe>, Json), String> {
    if only.is_empty() {
        return Ok((Vec::new(), Json::Array(Vec::new())));
    }
    let of_store = |error| advice::of_store(&error, program);
    let head = Store::new(machine, layout, limits).ledger_head();
    let records = &planned.records;
    let mut listed = match head.map_err(of_store)? {
        Some(head) => whole(machine, layout, limits, &head, None, records).map_err(of_store)?,
        None => listed_of(&with(Ledger::new(), records), None),
    };
    listed.rows.retain(|row| only.contains(&row.facts.key));
    let facts: Vec<&SessionFacts> = listed.rows.iter().map(|row| &row.facts).collect();
    let contents = contents(machine, layout, &facts).map_err(of_store)?;
    let touched = &listed.touched;
    let rows = listed.rows.into_iter().zip(contents);
    let rows = rows.map(|(row, content)| {
        let manifest = planned.manifests.get(&row.facts.key);
        Row {
            is_touched: touched.contains(&row.facts.key),
            content: manifest.map_or(content, |one| Content::Here(Box::new(one.clone()))),
            row,
        }
    });
    let rows: Vec<Row> = rows.collect();
    let lines = table(&rows, listed.counted);
    let lines = lines.iter().map(|line| Safe::escape(line)).collect();
    Ok((lines, elements(&rows, listed.counted)))
}

fn with(mut ledger: Ledger, records: &[Record]) -> Ledger {
    for record in records {
        ledger.insert(record.clone());
    }
    ledger
}

/// Every session of a ledger that was read whole.
fn listed_of(ledger: &Ledger, provider: Option<&str>) -> Listed {
    let filter = Filter {
        provider,
        commits: None,
    };
    Listed {
        rows: session_list(ledger, &filter),
        counted: Counted::All,
        has_newer: has_records_of_any_session(ledger),
        touched: touched_sessions(ledger, None),
    }
}

/// Every session, with these records as if the ledger had them. Of a ledger that is too large to be read whole the links are not
/// read, and so not counted.
fn whole<H: Host>(
    machine: &mut H,
    layout: &Layout,
    limits: Limits,
    head: &CommitId,
    provider: Option<&str>,
    records: &[Record],
) -> Result<Listed, StoreError> {
    let filter = Filter {
        provider,
        commits: None,
    };
    if let Some(ledger) = whole_ledger(&mut Store::new(machine, layout, limits), head)? {
        return Ok(listed_of(&with(ledger, records), provider));
    }
    let directories = ["sessions/", "tombstones/"].map(str::to_string);
    let ids: Vec<SessionId> = ids_below(machine, head, &directories)?
        .into_iter()
        .collect();
    let mut store = Store::new(machine, layout, limits);
    let mut rows = Vec::new();
    let mut has_newer = false;
    let mut waiting: Vec<&[SessionId]> = ids.rchunks(SESSIONS_AT_ONCE).collect();
    if waiting.is_empty() {
        // The classes of the ledger are looked at also when it has no such session.
        waiting.push(&[]);
    }
    while let Some(some) = waiting.pop() {
        match store.read_ledger_part(head, &[], some) {
            Ok(part) => {
                rows.extend(session_list(&part.ledger, &filter));
                has_newer = part.has_unknown_classes;
            }
            // Fewer at once are smaller.
            Err(StoreError::TooLarge { .. }) if some.len() > 1 => {
                let (one, other) = some.split_at(some.len() / 2);
                waiting.extend([one, other]);
            }
            Err(error) => return Err(error),
        }
    }
    let added = session_list(&with(Ledger::new(), records), &filter);
    rows.retain(|row| added.iter().all(|one| one.facts.key != row.facts.key));
    rows.extend(added);
    sort_rows(&mut rows);
    Ok(Listed {
        rows,
        counted: Counted::Nothing,
        has_newer,
        touched: BTreeSet::new(),
    })
}

fn lines(found: &Found, asked: &Asked<'_>, program: &str) -> Vec<Safe> {
    let mut lines = Vec::new();
    if found.rows.is_empty() {
        let is_filtered =
            asked.provider.is_some() || asked.range.is_some() || !asked.paths.is_empty();
        lines.push(match is_filtered {
            _ if found.counted == Counted::Nothing => {
                "No session is captured or purged that fits.".to_string()
            }
            true => "No session is recorded that fits.".to_string(),
            false => format!(
                "No session is recorded yet. '{program} scan --since <day>' records those that ran here since that day, and '{program} import <file>' records one from its transcript."
            ),
        });
    }
    lines.extend(table(&found.rows, found.counted));
    if found.counted == Counted::Nothing {
        lines.push(format!(
            "The register is too large for its links to be read, so commits are not counted and sessions that only a link names are not listed. How many sessions one started is not counted either. '{program} sessions <range>' answers for the commits of a range."
        ));
    }
    if found.is_cut {
        lines.push(
            "This clone is shallow: a range has only those of its commits that are here."
                .to_string(),
        );
    }
    if found.may_be_incomplete {
        lines.push(UNKNOWN_CLASSES.to_string());
    }
    lines.iter().map(|line| Safe::escape(line)).collect()
}

/// The rows with their cells below each other.
fn table(rows: &[Row], counted: Counted) -> Vec<String> {
    let mut lines = Vec::new();
    let rows: Vec<Vec<String>> = rows.iter().map(|row| cells(row, counted)).collect();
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
    lines
}

/// The cells of a row, as they are shown: the widths of the columns come from them.
fn cells(one: &Row, counted: Counted) -> Vec<String> {
    let (row, shown) = (&one.row, one.shown(counted));
    let body = shown.body();
    let commits = things(row.commits as u64, "commit");
    let mut state = shown.state().as_str().to_string();
    if shown.is_diverged() {
        state.push_str(", diverged");
    }
    if shown.may_be_incomplete() {
        state.push_str(", may be incomplete");
    }
    let cells = [
        row.facts.key.as_str().to_string(),
        body.map(agent).unwrap_or_default(),
        body.map(|body| minute(body.ended())).unwrap_or_default(),
        body.map(steps).unwrap_or_default(),
        match counted {
            Counted::All => commits,
            Counted::InRange => format!("{commits} in range"),
            Counted::Nothing => String::new(),
        },
        state,
        shown.family().unwrap_or_default(),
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
    present([
        ("sessions", Some(elements(&found.rows, found.counted))),
        ("rangeIsCut", Some(Json::Bool(found.is_cut))),
        ("mayBeIncomplete", Some(Json::Bool(found.may_be_incomplete))),
        (
            "linksNotRead",
            Some(Json::Bool(found.counted == Counted::Nothing)),
        ),
    ])
}

/// The elements of the document.
fn elements(rows: &[Row], counted: Counted) -> Json {
    let sessions = rows.iter().map(|one| {
        let mut members = one.shown(counted).json();
        let commits = integer(one.row.commits as u64);
        let name = match counted {
            Counted::All => Some("commits"),
            Counted::InRange => Some("commitsInRange"),
            Counted::Nothing => None,
        };
        members.extend(name.map(|name| (name.to_string(), commits)));
        Json::Object(members)
    });
    Json::Array(sessions.collect())
}
