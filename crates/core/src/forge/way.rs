//! What a person can do about a comment that a run of `forge comment` left as it is (ARCHITECTURE section 5.11; DECISIONS D95
//! point 4).

use super::comments::Listed;
use super::held::Holding;
use super::keeping::{Action, End, Found};
use super::mark::count;
use crate::ledger::Ledger;

/// What a clone has about the commits of a request, with what it holds back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InAll {
    /// The number of records, counted as in the second line of a comment.
    pub records: u64,
    /// Whether it holds back a session of these commits.
    pub is_holding: bool,
}

impl InAll {
    pub fn new(ledger: &Ledger, commits: &[Listed], holding: &Holding<'_>) -> InAll {
        let (records, sessions) = count(ledger, commits, |_, _| true);
        let mut sessions = sessions.into_iter();
        InAll {
            records,
            is_holding: sessions.any(|session| holding.sessions.contains(session)),
        }
    }
}

/// The way to a comment with the text of this clone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// The text there has a record that this clone lacks: to fetch it.
    Fetch,
    /// The text can be this clone's own, from before it held a session back: to delete the comment.
    Delete,
    /// Nothing need be missing here, and only more records replace the text.
    PerhapsFetch,
}

impl End {
    /// The newest text of its own that stays although the run has another one: the comment, and the number of its records. None
    /// when there is none, or when a newer version wrote it.
    pub fn newest_left(&self) -> Option<(&Found, u64)> {
        let left = match self.action {
            Action::Left => self.found.as_slice(),
            Action::Created | Action::Replaced | Action::Unchanged => &self.stay,
        };
        let left = left.iter().filter_map(|one| {
            let stamp = one.mark.stamp.as_ref()?;
            Some((one, stamp.records()))
        });
        left.max_by_key(|(_, records)| *records)
    }

    /// What there is to do about a text that was made from so many records for the same commits.
    pub fn way_past(&self, records: u64) -> Way {
        let own = self.made.in_all;
        if records > own.records {
            Way::Fetch
        } else if own.is_holding {
            Way::Delete
        } else {
            Way::PerhapsFetch
        }
    }
}
