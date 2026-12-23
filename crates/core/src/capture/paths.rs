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

/// `Repo` when there are directories and each is in one of the worktrees, which are absolute paths. Without any, nothing
/// shows that the session stayed inside. A directory with `..` in it counts as outside, because a symbolic link can make
/// it another one than it looks like.
pub fn scope(directories: &[impl AsRef<str>], worktrees: &[String]) -> Scope {
    let is_inside = |directory: &str| {
        !directory.split('/').any(|part| part == "..")
            && components(directory).is_some_and(|path| !below(&path, worktrees).is_empty())
    };
    if !directories.is_empty() && directories.iter().all(|one| is_inside(one.as_ref())) {
        Scope::Repo
    } else {
        Scope::Mixed
    }
}
