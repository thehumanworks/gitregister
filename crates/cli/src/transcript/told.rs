//! What `transcript --fetch` says beside its answer.

use register_core::event::RemoteName;

use super::judged::Failure;
use crate::sync::receive::Merge;
use crate::sync::view::of_merge;

/// What is to be said beside the answer, whatever comes of the transcript, from all remotes that were asked.
#[derive(Default)]
pub(super) struct Told {
    /// What the remotes answered from which it did not come, a sentence each.
    pub said: Vec<String>,
    /// What Git or a remote said, line by line. It comes from outside: it is for standard error alone.
    git: Vec<(RemoteName, Vec<String>)>,
    /// What a person should know, a sentence each.
    pub notes: Vec<String>,
    /// Why something that was fetched and is not kept may still be in the store. A removal is of the whole store, so the last one
    /// decides.
    pub left: Option<String>,
    /// Whether tombstones came with the ledger of a remote.
    pub has_tombstones: bool,
}

impl Told {
    /// Passes on what Git said, and gives the words of gitregister.
    pub(super) fn failed(&mut self, remote: &RemoteName, failure: Failure) -> String {
        self.git.push((remote.clone(), failure.git));
        failure.words
    }

    /// Each remote is tried once. Attribute every line if more than one failed, even
    /// when another remote's words cannot be shown.
    pub(super) fn git_lines(&mut self) -> Vec<String> {
        let several = self.git.len() > 1;
        let mut lines = Vec::new();
        for (remote, words) in self.git.drain(..) {
            if several {
                lines.extend(
                    words
                        .iter()
                        .map(|word| format!("{}: {word}", remote.as_str())),
                );
            } else {
                lines.extend(words);
            }
        }
        lines
    }

    /// Takes over what a person should know of a merge with a remote. What came with it is not said: nobody asked for that.
    pub(super) fn merged(&mut self, remote: &RemoteName, merge: &Merge) {
        self.has_tombstones |= merge.arrived.tombstones > 0;
        let notes = merge.notes.iter();
        self.notes
            .extend(notes.map(|note| format!("{}: {note}", remote.as_str())));
    }

    /// The same for a merge that another run had left, if there was one. That is told as `fetch` tells it, with what came.
    pub(super) fn ended(&mut self, remote: &RemoteName, left: Option<Merge>, program: &str) {
        let Some(merge) = left else {
            return;
        };
        self.merged(remote, &merge);
        let lines = of_merge(&merge, program).into_iter();
        let lines = lines.map(|line| format!("{}: {}.", remote.as_str(), line.trim_start()));
        self.notes.extend(lines);
    }
}
