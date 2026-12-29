//! `scan` finds what the hooks did not tell of (ARCHITECTURE section 5.10): sessions of this repository in the folders of the agents,
//! and commits of its reflogs that no session is linked to.
//!
//! It is a second writer beside the drains, and `verification/models/drain/Scan.tla` is the model of the two. The order is: a drain;
//! a look without the lock at the files and the reflogs; the captures, in rounds that each hold the lock once; a drain, for what waits
//! for these captures; and the commits, by what the store has then.

pub mod files;
pub mod hold;
mod look;
mod recorded;
pub mod reflog;
mod show;
pub mod since;

use register_adapters::bound as of_text;
use register_core::scan::Bound;
use register_host::{Host, Layout, Limits};

use crate::drain::scan_captures::{Captures, capture};
use crate::drain::scan_commits::{Decisions, decide};
use crate::drain::{around, before_reading};
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::enter_store;
use crate::words::digits;
use crate::{advice, config, sessions};
use files::find;
use hold::BETWEEN;
use look::Looked;
use recorded::add_recorded;

/// How many files are opened without a word about it.
const QUIET: usize = 1_000;

/// The arguments.
#[derive(Debug, Clone, Copy, Default)]
pub struct Asked<'a> {
    pub since: Option<&'a str>,
    /// Whether nothing is to be written.
    pub is_dry: bool,
}

/// What a scan found and did.
struct Done {
    bound: Bound,
    is_dry: bool,
    looked: Looked,
    captures: Captures,
    decisions: Decisions,
    /// Whether the entries that were read of a reflog do not go back to the bound.
    is_cut: bool,
    /// How many worktrees have a reflog that Git could not read.
    unread: u64,
    /// Whether the user has Antigravity, whose sessions are not found.
    has_antigravity: bool,
    skipped_env: Vec<String>,
    /// What stopped it before the commits were done. What was captured until then is in the store.
    problem: Option<String>,
    /// Whether an event waits that a drain could not handle.
    is_unread: bool,
}

/// The answer of `gitregister scan`. `tell` takes a line for whoever waits for the command.
pub fn run(
    machine: &mut impl Machine,
    asked: &Asked<'_>,
    tell: impl FnOnce(&str),
    program: &str,
) -> Answer {
    let answer = scan(machine, asked, tell, program);
    answer.unwrap_or_else(Answer::failed)
}

fn scan(
    machine: &mut impl Machine,
    asked: &Asked<'_>,
    tell: impl FnOnce(&str),
    program: &str,
) -> Result<Answer, String> {
    let layout = enter_store(machine, program)?;
    if layout.is_bare {
        return Err(
            "a bare repository takes no captures. Run the command in a repository with a worktree."
                .to_string(),
        );
    }
    let bound = bound(machine, &layout, asked.since)?;
    let is_strict = is_strict(machine, program)?;
    config::read(machine).map_err(|error| advice::of_config(&error, program))?;
    let mut is_read = asked.is_dry || before_reading(machine);

    let around = around(machine, &layout);
    let mut around = around.map_err(|stopped| stopped.words(&layout, program))?;
    let mut found = find(machine, &around.worktrees, bound);
    add_recorded(machine, &layout, &mut found, bound);
    let made = reflog::made(machine, &layout, &around.worktrees, bound);
    let to_open = found.files.iter().filter(|file| file.can_be_within(bound));
    let to_open = to_open.count();
    if to_open > QUIET {
        tell(&format!(
            "{} transcripts are read to find those of this repository, which can take some minutes.",
            digits(to_open as u64)
        ));
    }
    let looked = look::look(machine, &mut around, found, bound, program)?;
    let (captures, stopped) = capture(machine, &mut around, &looked.wanted, asked.is_dry, program);
    let decided = match stopped {
        // Somebody waits to hear what a round before it stored, if there is anything.
        Some(problem) if captures.captured().is_empty() => return Err(problem),
        Some(problem) => Err(problem),
        None => {
            if !asked.is_dry {
                machine.pause(BETWEEN);
                // Commits that waited for these sessions are the drain's, and it is told of them.
                is_read = before_reading(machine);
            }
            decide(
                machine,
                &mut around,
                &made,
                &captures,
                asked.is_dry,
                program,
            )
        }
    };
    let (decisions, problem) = match decided {
        Ok(decisions) => (decisions, None),
        Err(problem) => (Decisions::default(), Some(problem)),
    };
    let mut done = Done {
        bound,
        is_dry: asked.is_dry,
        looked,
        captures,
        decisions,
        is_cut: made
            .iter()
            .any(|one| one.reflog.as_ref().is_some_and(|reflog| reflog.is_cut)),
        unread: made.iter().filter(|one| one.reflog.is_none()).count() as u64,
        has_antigravity: crate::antigravity::is_there(machine),
        skipped_env: around.config.skipped_env,
        problem,
        is_unread: !is_read,
    };
    let captured = done.captures.captured();
    let links = done.decisions.planned.drain(..);
    done.captures.planned.records.extend(links);
    let planned = &done.captures.planned;
    let limits = Limits::default();
    let rows = sessions::rows_of(machine, &layout, limits, &captured, planned, program)?;
    Ok(show::answer(&done, rows, is_strict, program))
}

/// How far back to look: as `--since` says, or else to the first `init` in this repository. When that is not known, or the value
/// says nothing, the words for it name the three forms of a value.
pub fn bound(host: &mut impl Host, layout: &Layout, asked: Option<&str>) -> Result<Bound, String> {
    match asked {
        Some(text) => of_text(text).map_err(|error| format!("{error}.")),
        None => since::read(host, layout).map(Bound::From).ok_or_else(|| {
            let forms = register_adapters::NoBound;
            format!("it is not known when 'init' made the register here, so say with --since from when on to look: {forms}.")
        }),
    }
}

/// Whether `register.strict` is set, or the words for a value that is neither true nor false.
pub fn is_strict(host: &mut impl Host, program: &str) -> Result<bool, String> {
    config::strict(host).map_err(|error| advice::of_config(&error, program))
}
