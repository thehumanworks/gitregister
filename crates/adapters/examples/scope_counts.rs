//! How many real sessions are `mixed`, by the rule that every place outside the repository counts and by that of DECISIONS
//! D37. This prints counts, and no value: transcripts are private, so there is no path, ID or text in what it prints.
//!
//! ```text
//! cargo run --release -p register-adapters --example scope_counts -- <directory>
//! ```
//!
//! It reads the session files of Claude Code and Codex below a directory. Those that Codex has compressed are unpacked by
//! the `python3` of the dev shell and are never written anywhere. Sessions that another one started are left out.
//!
//! Nobody knows the worktree of an old session, so two directories stand in for it: the first that the session names, and
//! the top of the Git worktree that this one is in today, if there is one. `HOME`, `TMPDIR` and the variables of the
//! agents have to be those of the sessions; the dev shell has a `TMPDIR` of its own. It is no part of the gate.

#![forbid(unsafe_code)]

mod files;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::path::Path;

use register_adapters::{Format, Limits, detect, entries, facts, own_directory};
use register_core::capture::{Neutral, scope};
use register_core::record::Scope;

use files::{Unpacker, find};

const LIMITS: Limits = Limits::TRANSCRIPT;

/// Where a session worked, from all of its files.
#[derive(Default)]
struct Session {
    first: Option<String>,
    directories: BTreeSet<String>,
    files: BTreeSet<String>,
    has_more: bool,
    is_started_by_another: bool,
}

fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// The real name by the nearest directory above that is still there. A path with `..` in the rest stays as it is.
fn real(path: &str, known: &mut BTreeMap<String, String>) -> String {
    if !path.starts_with('/') || path == "/" {
        return path.to_string();
    }
    if let Some(found) = known.get(path) {
        return found.clone();
    }
    let found = fs::canonicalize(path).ok();
    let found = found.and_then(|found| found.to_str().map(str::to_string));
    let found = found.unwrap_or_else(|| {
        let (above, name) = path.rsplit_once('/').unwrap_or(("", path));
        match name {
            ".." => path.to_string(),
            _ => format!("{}/{name}", real(above, known).trim_end_matches('/')),
        }
    });
    known.insert(path.to_string(), found.clone());
    found
}

/// The directory and its real name.
fn names(path: String, known: &mut BTreeMap<String, String>) -> Vec<String> {
    let real = real(&path, known);
    vec![path, real]
}

/// The top of the worktree that a directory is in now.
fn top(directory: &str) -> Option<String> {
    let mut above = Path::new(directory).ancestors();
    let top = above.find(|path| path.join(".git").exists())?;
    top.to_str().map(str::to_string)
}

/// Counts one session with `worktree` as the only one of its repository.
fn count(
    session: &Session,
    format: Format,
    worktree: &str,
    known: &mut BTreeMap<String, String>,
    add: &mut impl FnMut(&str),
) {
    let worktrees = names(worktree.to_string(), known);
    let own = own_directory(format, variable).map_or(Vec::new(), |own| names(own, known));
    let below_own: Vec<String> = own.iter().map(|own| format!("{own}/worktrees")).collect();
    let home = variable("HOME").map_or(Vec::new(), |home| names(home, known));
    let usual = ["/tmp", "/var/tmp"].map(str::to_string);
    let temporary = usual.into_iter().chain(variable("TMPDIR"));
    let temporary: Vec<_> = temporary.map(|path| names(path, known)).collect();

    let directories: Vec<String> = session
        .directories
        .iter()
        .map(|one| real(one, known))
        .collect();
    let mut files = BTreeSet::new();
    for file in &session.files {
        match file.starts_with('/') {
            true => drop(files.insert(real(file, known))),
            false => files.extend(
                session
                    .directories
                    .iter()
                    .map(|directory| real(&format!("{directory}/{file}"), known)),
            ),
        }
    }
    let files: Vec<String> = files.into_iter().collect();

    let nothing = Neutral::default();
    let only_own = Neutral::new(&own, &home, &[], &worktrees);
    let only_temporary = Neutral::new(&[], &[], &temporary, &worktrees);
    let all = Neutral::new(&own, &home, &temporary, &worktrees);
    // The worktree stands in as a directory of the session, so that only the place decides.
    let there = &worktrees[1..];
    let is_out = |place: &String, neutral: &Neutral| {
        scope(there, std::slice::from_ref(place), &worktrees, neutral) == Scope::Mixed
    };
    let has = |test: &dyn Fn(&String) -> bool| directories.iter().chain(&files).any(test);
    let is_own = |place: &String| is_out(place, &nothing) && !is_out(place, &only_own);
    let is_temporary = |place: &String| is_out(place, &nothing) && !is_out(place, &only_temporary);

    add("sessions with a directory");
    let mut add_if = |condition: bool, name: &str| {
        if condition {
            add(name);
        }
    };
    add_if(has(&|one| is_out(one, &nothing)), "with a place outside");
    add_if(
        has(&is_own),
        "with a place outside: in the agent's own directory",
    );
    let of_own = Neutral::new(&below_own, &[], &[], &worktrees);
    let is_tree = |place: &String| is_out(place, &nothing) && !is_out(place, &of_own);
    add_if(
        has(&is_tree),
        "with a place outside: in `worktrees` of the agent's own directory",
    );
    add_if(
        has(&is_temporary),
        "with a place outside: in a temporary directory",
    );
    add_if(
        has(&|one| is_out(one, &all)),
        "with a place outside: elsewhere",
    );
    let is_elsewhere = |places: &[String]| places.iter().any(|one| is_out(one, &all));
    add_if(
        is_elsewhere(&directories),
        "with a place outside: elsewhere, a directory",
    );
    add_if(
        is_elsewhere(&files),
        "with a place outside: elsewhere, a written file",
    );
    add_if(session.has_more, "more than the reader lists, so mixed");
    let is_mixed = |neutral| {
        session.has_more || scope(&directories, &files, &worktrees, neutral) == Scope::Mixed
    };
    add_if(is_mixed(&nothing), "MIXED when every place counts");
    add_if(is_mixed(&all), "MIXED by D37");
    let is_in = |names: &[String]| {
        let mut names = names.iter();
        names.any(|name| Path::new(&worktrees[1]).starts_with(name))
    };
    let is_in_own = is_in(&own) && !is_in(&below_own);
    add_if(
        is_in_own,
        "in the agent's own directory itself, which then counts",
    );
    add_if(
        is_in_own && is_mixed(&all),
        "in the agent's own directory itself, which then counts: MIXED by D37",
    );
}

fn main() -> Result<(), Box<dyn Error>> {
    let source = std::env::args().nth(1).ok_or("name a directory")?;
    let mut found = Vec::new();
    find(Path::new(&source), &mut found)?;
    // By name, which begins with the time where a session has several files.
    let mut found: Vec<_> = found.into_iter().map(|(_, path)| path).collect();
    found.sort();
    let mut unpacker = Unpacker::new()?;
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut sessions: BTreeMap<(&str, String), (Format, Session)> = BTreeMap::new();
    for path in &found {
        let mut add = |name: String| *counts.entry(name).or_default() += 1;
        if !path.exists() {
            // Codex compresses its files while this runs.
            add("files that are gone meanwhile".to_string());
            continue;
        }
        let bytes = unpacker.read(path)?;
        let Some(format) = detect(&bytes, LIMITS) else {
            add("files of no known format".to_string());
            continue;
        };
        let Ok(facts) = facts(format, &bytes, LIMITS) else {
            add(format!("{}: files that are refused", format.as_str()));
            continue;
        };
        add(format!("{}: files", format.as_str()));
        let key = (format.as_str(), facts.session.as_str().to_string());
        let (_, session) = sessions
            .entry(key)
            .or_insert_with(|| (format, Session::default()));
        if session.first.is_none() {
            let of_entry = || {
                entries(format, &bytes, LIMITS)
                    .ok()?
                    .find_map(|entry| entry.cwd)
            };
            let first = facts.cwd.clone().or_else(of_entry);
            session.first = first.map(|first| first.to_string());
        }
        let is_below = path
            .components()
            .any(|part| part.as_os_str() == "subagents");
        session.is_started_by_another |= facts.parent.is_some() || is_below;
        let directories = facts.directories.items.iter();
        session
            .directories
            .extend(directories.map(|one| one.to_string()));
        session
            .files
            .extend(facts.edits.items.into_iter().map(|edit| edit.path));
        session.has_more |=
            facts.directories.left_out > 0 || facts.edits.left_out > 0 || facts.unpaired > 0;
    }

    let mut known = BTreeMap::new();
    for (format, session) in sessions.values() {
        let mut add = |name: &str| {
            let name = format!("{}: {name}", format.as_str());
            *counts.entry(name).or_default() += 1;
        };
        if session.is_started_by_another {
            add("sessions that another one started");
            continue;
        }
        let Some(first) = &session.first else {
            add("main sessions without a directory");
            continue;
        };
        add("main sessions with a directory");
        count(session, *format, first, &mut known, &mut |name| {
            add(&format!("first directory: {name}"))
        });
        match top(first) {
            Some(top) => count(session, *format, &top, &mut known, &mut |name| {
                add(&format!("Git worktree of today: {name}"));
            }),
            None => add("the first directory is in no Git worktree today"),
        }
    }
    for (name, count) in counts {
        println!("{count:>8}  {name}");
    }
    Ok(())
}
