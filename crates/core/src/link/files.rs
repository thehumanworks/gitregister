//! The evidence `files:<n>`: how many files of the commit the session edited since they were last committed.

use std::collections::BTreeSet;

use super::place::Place;
use super::{Commit, Edit, NoFiles, Session};

/// The largest number that the evidence states. It also stands for more.
const MAX_FILES: u32 = 99_999;

/// The number of changed paths that the session edited, 1 or more.
pub(super) fn rule(
    commit: &Commit<'_>,
    place: &Place<'_>,
    session: &Session<'_>,
) -> Result<u32, NoFiles> {
    let mut why = NoFiles::NoEdit;
    let mut paths = BTreeSet::new();
    for edit in &session.edits {
        match changed_path(commit, place, edit) {
            Ok(path) => {
                paths.insert(path);
            }
            Err(other) => why = why.max(other),
        }
    }
    if paths.is_empty() {
        return Err(why);
    }
    Ok(u32::try_from(paths.len()).map_or(MAX_FILES, |count| count.min(MAX_FILES)))
}

/// The path of the commit that the edit is evidence for.
fn changed_path<'a>(
    commit: &Commit<'a>,
    place: &Place<'_>,
    edit: &Edit<'_>,
) -> Result<&'a [u8], NoFiles> {
    let path = place.below(edit.path).ok_or(NoFiles::OtherWorktree)?;
    let path = path.join("/");
    let changed = commit.changed.get_key_value(path.as_bytes());
    let (path, previous) = changed.ok_or(NoFiles::OtherFiles)?;
    let at = edit.at.ok_or(NoFiles::NoTime)?;
    if at > commit.time {
        return Err(NoFiles::AfterCommit);
    }
    // An edit in the same second as the previous commit can be in that commit already.
    if previous.is_some_and(|previous| at <= previous) {
        return Err(NoFiles::BeforePrevious);
    }
    Ok(path)
}
