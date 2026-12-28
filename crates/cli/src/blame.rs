//! `blame`: the commit that Git blames for each line of a file, and the sessions of that commit (REQ-QUERY-003, ARCHITECTURE
//! section 5.7).

mod git;
mod page;
mod path;

use std::collections::{BTreeMap, BTreeSet};

pub use git::{ends_at, head};
use register_core::blame::{Blame, parse};
use register_core::ids::CommitId;
use register_core::json::Json;
use register_host::{Host, Layout};

use crate::advice;
use crate::code::{Code, Known};
use crate::log::column::Column;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::enter_store;
use crate::show::{Depth, Entries, commit_document, read};
use crate::words::repeated;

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

/// Which lines Git is asked for, by a command that starts with a blame. This one and `why` ask in the same way.
pub struct Question<'a> {
    pub rev: Option<&'a str>,
    pub file: &'a str,
    /// The values of `-L`.
    pub lines: Vec<&'a str>,
    pub words: &'static Words,
}

/// What the sentences of the two commands do not have in common.
pub struct Words {
    /// The command with a commit.
    pub with_commit: &'static str,
    /// How somebody asks Git the same.
    pub by_hand: &'static str,
    /// What to do about an answer that is too large.
    pub too_large: &'static str,
}

/// What is said when the clone ends at a commit that a line is blamed on.
pub const IS_CUT: &str = "This clone is shallow: a line that is older than what it has is blamed on the oldest commit that it has.";

const WORDS: Words = Words {
    with_commit: "blame HEAD <file>",
    by_hand: "'git blame' with the same arguments",
    too_large: "Name some of its lines, such as -L 1,10000.",
};

/// What Git was asked about and what it printed.
pub struct Printed {
    /// The path from the top of the repository.
    pub path: String,
    /// The commit, when one was named.
    pub rev: Option<CommitId>,
    porcelain: Vec<u8>,
}

impl Printed {
    pub fn blame(&self, layout: &Layout) -> Result<Blame<'_>, String> {
        parse(&self.porcelain).map_err(|why| {
            format!(
                "'git blame' of Git {} gave an answer that gitregister does not understand ({why}). Check that this is a released version of Git.",
                layout.git_version
            )
        })
    }

    /// When a commit that lines are blamed on was made, by the time of its committer in seconds since 1970. Git says it where
    /// the commit comes for the first time.
    pub fn committed(&self, commit: &CommitId) -> Option<u64> {
        let mut lines = self.porcelain.split(|byte| *byte == b'\n');
        // The text of a line of the file begins with a tab, and what is said of a commit with a word that is no ID.
        lines.find(|line| {
            let rest = line.strip_prefix(commit.as_str().as_bytes());
            rest.is_some_and(|rest| rest.starts_with(b" "))
        })?;
        let mut said = lines.take_while(|line| !line.starts_with(b"\t"));
        let time = said.find_map(|line| line.strip_prefix(b"committer-time "))?;
        std::str::from_utf8(time).ok()?.parse().ok()
    }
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
    let question = Question {
        rev: asked.rev,
        file: asked.file,
        lines: asked.lines.clone(),
        words: &WORDS,
    };
    let mut code = Code::new(machine, &layout, program)?;
    let printed = ask(&mut code, &layout, &question)?;
    let (path, rev) = (&printed.path, printed.rev.as_ref());
    let blame = printed.blame(&layout)?;
    if asked.as_json && page::has_too_long_paths(path, &blame) {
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
                found.columns.insert(id, Column::of(sessions));
            }
        }
    }
    Ok(match asked.as_json {
        true => Answer {
            json: page::json(path, rev, &blame, found),
            ..Answer::done(Vec::new())
        },
        false => Answer::done(page::lines(&blame, &found, asked.has_colour, program)),
    })
}

/// Asks Git who wrote lines of a file (ARCHITECTURE section 5.7).
pub fn ask(
    code: &mut Code<'_, impl Host>,
    layout: &Layout,
    asked: &Question<'_>,
) -> Result<Printed, String> {
    let program = code.program();
    if layout.worktree.is_none() && asked.rev.is_none() {
        // Git would take a file of its own directory for the one that is meant.
        return Err(format!(
            "there is no working tree here, so name the commit that has the file, such as '{program} {}'.",
            asked.words.with_commit
        ));
    }
    let path = path::from_top(code.machine(), layout, asked.file, program)?;
    if let Some(problem) = code.would_fetch("a file cannot be blamed here") {
        return Err(format!("{problem}."));
    }
    let rev = match asked.rev {
        Some(name) => Some(commit_of(code, name)?),
        None => None,
    };
    Ok(Printed {
        porcelain: git::blame(code, asked, rev.as_ref(), &path)?,
        path,
        rev,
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

    // REQ-QUERY-004: the time of the committer, of the commit that is asked for. The text of a file can look like what Git says.
    #[test]
    fn the_time_of_a_commit() {
        let [one, two, three] = ["a", "b", "c"].map(|digit| digit.repeat(40));
        let porcelain = format!(
            "{one} 1 1 1\nauthor-time 5\ncommitter {two} 9 9\ncommitter-time 10\nsummary committer-time 11\nfilename f\n\t{two} 1 1\n{two} 1 2 2\nauthor-time 6\ncommitter-time 20\nfilename f\n\tcommitter-time 21\n{two} 2 3\n\tx\n{three} 1 4 1\nfilename f\n\tcommitter-time 30\n{one} 4 5 1\n\ty\n"
        );
        let printed = Printed {
            path: "f".to_string(),
            rev: None,
            porcelain: porcelain.into_bytes(),
        };
        let of = |id: &str| printed.committed(&CommitId::new(id).unwrap());
        assert_eq!([of(&one), of(&two), of(&three)], [Some(10), Some(20), None]);
        assert_eq!(of(&"d".repeat(40)), None);
    }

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
