//! Paths as a transcript writes them: compared by their components, without looking at a filesystem.

use crate::record::Scope;

/// The components of an absolute path, without empty ones and `.`, and with `..` applied to what stands before it. None
/// for a path that is not absolute.
pub(super) fn components(path: &str) -> Option<Vec<&str>> {
    let mut components = Vec::new();
    for part in path.strip_prefix('/')?.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                components.pop();
            }
            part => components.push(part),
        }
    }
    Some(components)
}

/// The components of `path` below each of the worktrees that it is in. For a worktree itself there are none.
pub(super) fn below<'p>(path: &[&'p str], worktrees: &[String]) -> Vec<Vec<&'p str>> {
    let mut found = Vec::new();
    for worktree in worktrees.iter().filter_map(|path| components(path)) {
        if path.starts_with(&worktree) {
            found.push(path.iter().skip(worktree.len()).copied().collect());
        }
    }
    found
}

/// Where agents keep checkouts of projects, in their own directory.
const CHECKOUTS: &str = "worktrees";

/// The directories that say nothing about the scope, neither way (DECISIONS D37): the agent's own, but for the checkouts
/// in it, and the temporary ones of the system. What lies there is as if the session had not named it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Neutral {
    agent: Vec<String>,
    temporary: Vec<String>,
}

impl Neutral {
    /// `agent` are the names of the agent's own directory, `home` those of the person's home directory, and `temporary`
    /// those of each temporary directory: a symbolic link gives one directory several. A name counts when it is an
    /// absolute path without `..`.
    ///
    /// A directory that one of the worktrees lies in, by any of its names, is left out with all of them: there it is where
    /// the work is, and a second repository beside the first is another place. A worktree among the checkouts in the
    /// agent's directory does not count for that, because agents make worktrees there themselves. The agent's directory is
    /// also left out when the home directory lies in it, because then it holds more than the agent's files.
    pub fn new(
        agent: &[String],
        home: &[String],
        temporary: &[Vec<String>],
        worktrees: &[String],
    ) -> Neutral {
        let holds = |names: &[String], places: &[String]| {
            let mut places = places.iter().filter_map(|path| components(path));
            places.any(|place| is_below(&place, names))
        };
        let certain = |names: &[String]| -> Vec<String> {
            let names = names.iter().filter(|name| certain(name).is_some());
            names.cloned().collect()
        };
        let is_among_agents = |worktree: &String| {
            components(worktree).is_some_and(|path| is_own(&below(&path, agent)))
        };
        let agent = match holds(agent, home) || worktrees.iter().any(is_among_agents) {
            true => Vec::new(),
            false => certain(agent),
        };
        let temporary = temporary.iter().filter(|names| !holds(names, worktrees));
        Neutral {
            agent,
            temporary: temporary.flat_map(|names| certain(names)).collect(),
        }
    }

    fn holds(&self, path: &[&str]) -> bool {
        is_below(path, &self.temporary) || is_own(&below(path, &self.agent))
    }
}

/// Whether a place is among the agent's own files, by what it is below each name of the agent's directory: it lies there
/// and not among the checkouts.
fn is_own(below: &[Vec<&str>]) -> bool {
    !below.is_empty() && below.iter().all(|path| path.first() != Some(&CHECKOUTS))
}

/// What a place says about the scope.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sign {
    Inside,
    Nothing,
    Outside,
}

/// `Repo` when the session worked in the worktrees, which are absolute paths, and nowhere else: at least one of its
/// directories is inside, because without any nothing shows that it was there, and no directory and no file that it
/// changed is outside. A place inside a worktree is inside also when it is `neutral`. One with `..` in it counts as
/// outside, because a symbolic link can make it another one than it looks like.
pub fn scope(
    directories: &[impl AsRef<str>],
    files: &[impl AsRef<str>],
    worktrees: &[String],
    neutral: &Neutral,
) -> Scope {
    let sign = |place: &str| match certain(place) {
        Some(path) if is_below(&path, worktrees) => Sign::Inside,
        Some(path) if neutral.holds(&path) => Sign::Nothing,
        _ => Sign::Outside,
    };
    let mut is_there = false;
    for directory in directories {
        match sign(directory.as_ref()) {
            Sign::Inside => is_there = true,
            Sign::Nothing => {}
            Sign::Outside => return Scope::Mixed,
        }
    }
    let mut files = files.iter();
    if is_there && files.all(|file| sign(file.as_ref()) != Sign::Outside) {
        Scope::Repo
    } else {
        Scope::Mixed
    }
}

/// The components of an absolute path that has no `..`.
fn certain(path: &str) -> Option<Vec<&str>> {
    match path.split('/').any(|part| part == "..") {
        true => None,
        false => components(path),
    }
}

/// Whether `path` is one of the directories or lies in one.
fn is_below(path: &[&str], directories: &[String]) -> bool {
    !below(path, directories).is_empty()
}
