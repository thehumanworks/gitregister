//! Which paths are in the worktree of the commit: by components, without looking at a filesystem.

/// The worktree of the commit, and the directories inside it that are not part of it.
pub(super) struct Place<'a> {
    /// None when the path of the worktree says nothing. Then no path is in it.
    worktree: Option<Vec<&'a str>>,
    inner: Vec<Vec<&'a str>>,
}

impl<'a> Place<'a> {
    pub fn new(worktree: &'a str, others: &[&'a str]) -> Place<'a> {
        let worktree = components(worktree);
        let mut inner: Vec<_> = others.iter().filter_map(|path| components(path)).collect();
        // One that is the worktree, or contains it, does not take the worktree's paths away. One beside it never does.
        let depth = worktree.as_ref().map_or(0, Vec::len);
        inner.retain(|other| other.len() > depth);
        Place { worktree, inner }
    }

    /// The components of `path` below the worktree, if it is in the worktree. For the worktree itself there are none.
    pub fn below<'p>(&self, path: &'p str) -> Option<Vec<&'p str>> {
        let worktree = self.worktree.as_ref()?;
        let path = components(path)?;
        let is_inside = path.starts_with(worktree);
        if !is_inside || self.inner.iter().any(|inner| path.starts_with(inner)) {
            return None;
        }
        Some(path.into_iter().skip(worktree.len()).collect())
    }
}

/// The components of an absolute path, without empty ones and `.`. None for a path that is not absolute, and for one
/// with `..`, because a symbolic link can make it another path than it looks like.
fn components(path: &str) -> Option<Vec<&str>> {
    let parts = path.strip_prefix('/')?.split('/');
    let parts: Vec<&str> = parts
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    (!parts.contains(&"..")).then_some(parts)
}
