//! A picture of a code repository, to show that a command left it alone.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// What a repository consists of, by name. It is taken by reading files, and with Git commands that only read,
/// so that taking it changes nothing (a `git status` would write the index).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    parts: BTreeMap<String, String>,
}

impl Picture {
    pub(crate) fn take(roots: &[(&str, PathBuf)], refs: &str, config: &str) -> Picture {
        let mut parts = BTreeMap::new();
        let git_dir = roots
            .iter()
            .find(|(name, _)| *name == "git")
            .map(|(_, path)| path.clone());
        for (name, root) in roots {
            let skip: Vec<PathBuf> = match (&git_dir, *name) {
                // The one place that belongs to gitregister.
                (Some(git_dir), "git") => vec![git_dir.join("register")],
                (Some(git_dir), _) => vec![git_dir.clone()],
                (None, _) => Vec::new(),
            };
            add_files(name, root, root, &skip, &mut parts);
        }
        for line in refs.lines() {
            let (name, value) = line.split_once(' ').unwrap_or((line, ""));
            parts.insert(format!("ref {name}"), value.to_string());
        }
        for line in config.lines() {
            let (name, value) = line.split_once('=').unwrap_or((line, ""));
            parts.insert(format!("config {name}"), value.to_string());
        }
        Picture { parts }
    }

    /// What differs, one line for each part, or nothing when the pictures are equal.
    pub fn differences(&self, later: &Picture) -> Vec<String> {
        let mut lines = Vec::new();
        for (name, value) in &self.parts {
            match later.parts.get(name) {
                None => lines.push(format!("gone:    {name}")),
                Some(new) if new != value => {
                    lines.push(format!("changed: {name}\n    was {value}\n    is  {new}"))
                }
                Some(_) => {}
            }
        }
        for (name, value) in &later.parts {
            if !self.parts.contains_key(name) {
                lines.push(format!("new:     {name} ({value})"));
            }
        }
        lines
    }

    /// Checks that nothing in the repository changed since this picture was taken.
    #[track_caller]
    pub fn assert_same(&self, later: &Picture) {
        let lines = self.differences(later);
        assert!(
            lines.is_empty(),
            "the code repository changed:\n{}",
            lines.join("\n")
        );
    }
}

/// A line for each file below `dir`: the file's mode, its time of change, its size and the hash of its bytes. The
/// time is there because a file that is written again with the same bytes makes build tools work again.
fn add_files(
    kind: &str,
    root: &Path,
    dir: &Path,
    skip: &[PathBuf],
    parts: &mut BTreeMap<String, String>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.expect("a directory entry").path();
        if skip
            .iter()
            .any(|skipped| crate::repo::is_in(&path, skipped))
        {
            continue;
        }
        let name = path
            .strip_prefix(root)
            .expect("below the root")
            .to_string_lossy()
            .into_owned();
        let meta = std::fs::symlink_metadata(&path).expect("a file's data");
        let value = if meta.is_dir() {
            add_files(kind, root, &path, skip, parts);
            "directory".to_string()
        } else if meta.is_symlink() {
            format!("link to {:?}", std::fs::read_link(&path).expect("a link"))
        } else {
            let bytes = std::fs::read(&path).expect("a file can be read");
            let time = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |time| time.as_nanos());
            format!(
                "{:?}, time {time}, {} bytes, {}",
                meta.permissions(),
                bytes.len(),
                crate::sha256::hex(&bytes)
            )
        };
        parts.insert(format!("{kind} {name}"), value);
    }
}
