//! Where the sessions can lie that worked in a repository, for a scan (ARCHITECTURE section 5.10, "Where it looks").

use std::collections::BTreeSet;

use register_core::scan::Bound;

use crate::claude::project_and_below;
use crate::codex::{DAY, ENDINGS, names_of_day};
use crate::{Candidate, Format, Moment, Name};

/// The most places in one own directory of an agent that are named one by one. Beyond that there is one place for all of them.
const MAX_PLACES: usize = 1000;

/// The places of the transcripts that a scan looks at. `homes` are the own directories of the agent, as [`own_directories`] says
/// them, and `worktrees` those of the repository, as absolute paths. Of `today` only the day counts, in UTC. The same file can be
/// at several places.
///
/// - Claude Code: each file of the directories in `projects/` that are named after a worktree or after a directory in one. Other
///   directories can have such a name too, and a session can have worked elsewhere: what is in the file decides.
/// - Codex: each rollout file, as it is written and as the program compresses it, of the days from the one before the bound to
///   the one after today, because the program takes the day of the machine's time zone, and each that a person archived, for which
///   there is one directory without days. Nothing in a name says where a thread worked.
/// - Antigravity: none. Nothing in a file of its says where the session worked, so none is looked for (DECISIONS D60). There are
///   none for the format that anybody can write either, because no directory is known for it.
///
/// However many worktrees or days there are, there are at most 2,002 places for each of `homes`. When there would be more, and for
/// [`Bound::All`], the places are fewer and wider: every project, or every day that there is, which is a directory whose name is of
/// digits alone in one for the month in one for the year. So files can be there that were changed last before the bound.
///
/// [`own_directories`]: crate::own_directories
pub fn places(
    format: Format,
    worktrees: &[String],
    homes: &[String],
    bound: Bound,
    today: Moment,
) -> Vec<Candidate> {
    let places = match format {
        Format::ClaudeCodeJsonl => vec![("/projects", of_projects(worktrees))],
        Format::CodexJsonl => {
            let archived = rollouts().map(|file| vec![file]).to_vec();
            let days = of_days(bound, today);
            vec![("/sessions", days), ("/archived_sessions", archived)]
        }
        Format::GenericJsonl | Format::AntigravityJsonl | Format::PiJsonl => return Vec::new(),
    };
    let homes = homes.iter().map(|home| home.trim_end_matches('/'));
    let candidates = homes.flat_map(|home| {
        let of_folder = |(folder, names): &(&str, Vec<Vec<Name>>)| {
            let directory = [home, folder].concat();
            let candidate = |names: &Vec<Name>| Candidate {
                directory: directory.clone(),
                names: names.clone(),
            };
            names.iter().map(candidate).collect::<Vec<_>>()
        };
        places.iter().flat_map(of_folder).collect::<Vec<_>>()
    });
    candidates.collect()
}

fn of_projects(worktrees: &[String]) -> Vec<Vec<Name>> {
    // The name of a directory inside a worktree is only looked for from the root.
    let worktrees = worktrees.iter().filter(|path| path.starts_with('/'));
    let projects: BTreeSet<Name> = worktrees.flat_map(|path| project_and_below(path)).collect();
    let file = pattern("", ".jsonl");
    if projects.len() > MAX_PLACES {
        return vec![vec![pattern("", ""), file]];
    }
    let projects = projects.into_iter();
    projects.map(|name| vec![name, file.clone()]).collect()
}

fn of_days(bound: Bound, today: Moment) -> Vec<Vec<Name>> {
    let days = match bound {
        Bound::All => None,
        Bound::From(first) => {
            let first = (first.seconds() / DAY).saturating_sub(1);
            let last = (today.seconds() / DAY).saturating_add(1);
            let days = (first..=last).take(MAX_PLACES.saturating_add(1));
            let days: Vec<[Name; 3]> = days.filter_map(names_of_day).collect();
            Some(days).filter(|days| days.len() <= MAX_PLACES)
        }
    };
    let any = || vec![[Name::Digits(4), Name::Digits(2), Name::Digits(2)]];
    let days = days.unwrap_or_else(any).into_iter();
    let files = rollouts();
    let of_day = |day: [Name; 3]| {
        files
            .clone()
            .map(|file| day.iter().cloned().chain([file]).collect())
    };
    days.flat_map(of_day).collect()
}

/// The names of the files of Codex.
fn rollouts() -> [Name; 2] {
    ENDINGS.map(|end| pattern("rollout-", end))
}

fn pattern(prefix: &str, suffix: &str) -> Name {
    Name::Pattern {
        prefix: prefix.to_string(),
        suffix: suffix.to_string(),
    }
}
