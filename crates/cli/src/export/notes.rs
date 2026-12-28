//! What `export` says beside its records, on standard error.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, SessionKey};

use crate::code::{MOST_FAILURES, NO_COMMIT};
use crate::named::short;
use crate::view::UNKNOWN_CLASSES;
use crate::words::{digits, things};

/// Why the lines of a commit are not known.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unread {
    /// The history of a shallow clone ends there.
    End,
    /// Git gives nothing that can be read.
    NotGiven,
    /// Git failed too often in a row before.
    NotAsked,
}

/// What a reader of the records should know beside them.
#[derive(Default)]
pub struct Notes {
    pub cut: Option<&'static str>,
    /// Whether the branch has no commit yet, so that the default range has none.
    pub has_no_commit: bool,
    /// The sessions whose transcripts cannot be read here: the linked ones, and those that these started.
    pub without_transcript: BTreeSet<SessionKey>,
    pub started_without: BTreeSet<SessionKey>,
    /// The sessions that were left out because this clone keeps them private.
    pub left_out: BTreeSet<SessionKey>,
    /// How many sessions became private after a record was written that names them.
    pub too_late: usize,
    /// Whether the register is too large for those that were started to be known.
    pub without_started: bool,
    /// The commits whose lines are not known, those where the search came to its limit, and those that may have more links.
    pub unread: BTreeMap<Unread, Vec<CommitId>>,
    pub cut_off: Vec<CommitId>,
    pub unsure: Vec<CommitId>,
    pub has_unknown_classes: bool,
}

impl Notes {
    pub fn in_words(&self, program: &str) -> Vec<String> {
        let mut notes = Vec::from_iter(self.cut.map(str::to_string));
        if self.has_no_commit {
            notes.push(format!("{NO_COMMIT}, so there is nothing to export."));
        }
        let their = |count: usize| match count {
            1 => ("has", "its"),
            _ => ("have", "their"),
        };
        let sessions = self.left_out.len();
        if sessions > 0 {
            let (were, their, they, them) = match sessions {
                1 => ("was", "its links", "it is", "it"),
                _ => ("were", "their links", "they are", "them"),
            };
            notes.push(format!(
                "{} {were} left out, with {their}: {they} private here, or one that is started {them}. '{program} allow <session>' brings one back.",
                things(sessions as u64, "session")
            ));
        }
        if self.too_late > 0 {
            let them = if self.too_late == 1 { "it" } else { "them" };
            notes.push(format!(
                "{} that these records name became private here after they were written: run the command again for records without {them}.",
                things(self.too_late as u64, "session")
            ));
        }
        let sessions = self.without_transcript.len();
        if sessions > 0 {
            let (have, their) = their(sessions);
            notes.push(format!(
                "{} {have} no transcript here that can be read, so no line is said to be {their} own. '{program} show <commit>' says why.",
                things(sessions as u64, "linked session")
            ));
        }
        let sessions = self.started_without.len();
        if sessions > 0 {
            let (have, their) = their(sessions);
            notes.push(format!(
                "of the sessions that the linked ones started, {} {have} no transcript here that can be read, so no line is said to be {their} own.",
                digits(sessions as u64)
            ));
        }
        if self.without_started {
            notes.push(
                "the register is too large to be read whole, so the sessions that the linked ones started were not looked at."
                    .to_string(),
            );
        }
        let about = |ids: &[CommitId]| {
            let first = short(ids.first()?.as_str()).to_string();
            Some((things(ids.len() as u64, "commit"), ids.len() == 1, first))
        };
        for (why, ids) in &self.unread {
            let Some((commits, is_one, first)) = about(ids) else {
                continue;
            };
            let records = match is_one {
                true => "its record has no files and 'patchNotRead'",
                false => "their records have no files and 'patchNotRead'",
            };
            notes.push(match why {
                Unread::End => format!(
                    "this shallow clone does not have what {commits} {} made from, so {records}.",
                    if is_one { "was" } else { "were" }
                ),
                Unread::NotGiven => format!(
                    "the lines of {commits} could not be read here, so {records}. 'git show {first}' says more."
                ),
                Unread::NotAsked => format!(
                    "Git failed {MOST_FAILURES} times in a row and was not asked any more for the lines of {commits}, so {records}."
                ),
            });
        }
        if let Some((commits, _, first)) = about(&self.cut_off) {
            notes.push(format!(
                "the search for who wrote the lines of {commits} was too long and was ended, so more of them are 'unknown' than have to be. The first is {first}."
            ));
        }
        if let Some((commits, is_one, first)) = about(&self.unsure) {
            let have = if is_one { "has" } else { "have" };
            notes.push(format!(
                "{commits} {have} records of a newer format and may have more sessions: update gitregister to read them. The first is {first}."
            ));
        }
        notes.extend(
            self.has_unknown_classes
                .then(|| UNKNOWN_CLASSES.to_string()),
        );
        notes
    }
}
