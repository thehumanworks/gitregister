//! `blame`: the commit that Git blames for each line of a file, and the sessions of that commit (REQ-QUERY-003, ARCHITECTURE
//! section 5.7).

mod git;
mod page;
mod path;

use std::collections::{BTreeMap, BTreeSet};

use register_core::blame::{Blame, parse};
use register_core::ids::CommitId;
use register_core::json::Json;
use register_host::Host;

use crate::advice;
use crate::code::{Code, Known};
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::enter_store;
use crate::show::{Depth, Entries, commit_document, read};
use crate::words::repeated;
use page::{Column, column};

/// How many commits are described and looked up at once.
const AT_ONCE: usize = 1_000;

/// The arguments.
pub struct Asked<'a> {
    /// What names the commit whose file is blamed. Without it that is the file of the working tree.
    pub rev: Option<&'a str>,
    pub file: &'a str,
    /// The values of `-L`, which [`is_range`] has seen.
    pub lines: Vec<&'a str>,
    pub as_json: bool,
    pub has_colour: bool,
}

/// Whether this is a value of `-L` that is passed to Git: digits, a comma and digits.
pub fn is_range(lines: &str) -> bool {
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let ends = lines.split_once(',');
    ends.is_some_and(|(start, end)| is_number(start) && is_number(end))
}

/// What is known of the file's commits when each of them was looked up.
#[derive(Default)]
struct Found {
    /// What the text form says of each.
    columns: BTreeMap<CommitId, Column>,
    /// The documents, in the order of the first line of each.
    documents: Vec<Json>,
    /// Whether the clone ends at one of them, so that lines blamed on it can be older.
    is_cut: bool,
    may_be_incomplete: bool,
    has_unknown_classes: bool,
}

/// The answer of `gitregister blame`.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    find(machine, asked, program).unwrap_or_else(Answer::failed)
}

fn find(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Result<Answer, String> {
    let layout = enter_store(machine, program)?;
    if layout.worktree.is_none() && asked.rev.is_none() {
        // Git would take a file of its own directory for the one that is meant.
        return Err(format!(
            "there is no working tree here, so name the commit that has the file, such as '{program} blame HEAD <file>'."
        ));
    }
    let path = path::from_top(machine, &layout, asked.file, program)?;
    let mut code = Code::new(machine, &layout, program)?;
    if let Some(problem) = code.would_fetch("a file cannot be blamed here") {
        return Err(format!("{problem}."));
    }
    let rev = match asked.rev {
        Some(name) => Some(commit_of(&mut code, name)?),
        None => None,
    };
    let printed = git::blame(&mut code, asked, rev.as_ref(), &path)?;
    let blame = parse(&printed).map_err(|why| {
        format!(
            "'git blame' of Git {} gave an answer that gitregister does not understand ({why}). Check that this is a released version of Git.",
            layout.git_version
        )
    })?;
    if asked.as_json && page::has_too_long_paths(&path, &blame) {
        return Err(format!(
            "the paths that lines of '{}' had in earlier commits take more than 16 MiB, the most that one document has. Name some of the lines, such as -L 1,100, or run 'git blame --porcelain' with the same arguments.",
            repeated(asked.file)
        ));
    }
    let ids = commits(&blame);
    let mut found = Found {
        is_cut: git::ends_at(&mut code, &ids)?,
        ..Found::default()
    };
    let mut entries = Entries::default();
    for ids in ids.chunks(AT_ONCE) {
        let told = code.told(ids)?;
        if told.len() < ids.len() {
            return Err(
                "a commit that Git blames for a line is not here any more. Run the command again."
                    .to_string(),
            );
        }
        let depth = match asked.as_json {
            true => Depth::Document(&mut entries),
            false => Depth::Keys,
        };
        let answers = read(code.machine(), &layout, &told, false, depth);
        let answers = answers.map_err(|error| advice::of_store(&error, program))?;
        found.has_unknown_classes |= answers.has_unknown_classes;
        for (told, sessions) in told.iter().zip(&answers.commits) {
            found.may_be_incomplete |= sessions.may_miss_something();
            if asked.as_json {
                let document = commit_document(&told.commit, sessions, &answers);
                found.documents.push(document);
            } else {
                let id = told.commit.id.clone();
                found.columns.insert(id, column(sessions));
            }
        }
    }
    Ok(match asked.as_json {
        true => Answer {
            json: page::json(&path, rev.as_ref(), &blame, found),
            ..Answer::done(Vec::new())
        },
        false => Answer::done(page::lines(&blame, &found, asked.has_colour, program)),
    })
}

/// The commit that a name leads to, which has to be here.
fn commit_of(code: &mut Code<'_, impl Host>, name: &str) -> Result<CommitId, String> {
    let commit = code.one(name)?;
    match commit.known {
        Known::Here { .. } | Known::Unread => Ok(commit.id),
        Known::Absent | Known::NotAsked => Err(format!(
            "the commit '{}' is not in this clone, so nobody can say who wrote its files. Fetch it, then run the command again.",
            repeated(name)
        )),
    }
}

/// The commits that lines are blamed on, each once, in the order of their first lines.
fn commits(blame: &Blame<'_>) -> Vec<CommitId> {
    let mut seen = BTreeSet::new();
    let ids = blame.hunks.iter().filter_map(|hunk| hunk.commit.as_ref());
    ids.filter(|id| seen.insert(*id)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-QUERY-003
    #[test]
    fn the_lines_that_git_is_given() {
        for lines in ["1,2", "0,0", "10,5", "00000000000000000000000,1"] {
            assert!(is_range(lines), "{lines}");
        }
        for lines in [
            "",
            ",",
            "1",
            "1,",
            ",2",
            "1,+2",
            "1,-2",
            "-1,2",
            "1,2,3",
            " 1,2",
            "1, 2",
            "/a/,2",
            "1,\u{662}",
            ":f:x",
        ] {
            assert!(!is_range(lines), "{lines}");
        }
    }
}
