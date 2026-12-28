//! What becomes of the comments of its own that a run of `forge comment` found (ARCHITECTURE section 5.11, "The protocol";
//! model `verification/models/comment`, `Decision`, `Newer` and `Removal`).

use std::collections::BTreeMap;

use super::keeping::{Action, Found, Made};
use super::mark::{Mark, is_equal};
use super::shown::shown_in;

/// What a run does with the comments of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Decision {
    pub action: Action,
    /// The comment that the action is about.
    pub found: Option<Found>,
    /// The comment whose text is replaced.
    pub replaces: Option<u64>,
    /// Those that are deleted, by ID.
    pub removes: Vec<u64>,
    /// Those that stay beside the one that was found.
    pub stay: Vec<Found>,
    /// Those that keep their text and show a link or a capture of a session that this clone holds back, by ID in rising
    /// order.
    pub showing_held: Vec<u64>,
}

/// A comment of its own that is there.
struct There {
    found: Found,
    is_equal: bool,
    /// Whether it has something that only this clone can have put there.
    has_to_go: bool,
    shows_held: bool,
}

impl There {
    fn new(id: u64, text: &str, made: &Made) -> There {
        let mark = Mark::read(text);
        // Nobody knows here what the lines of a newer format say.
        let shown = match mark.is_of_newer_format() {
            true => Default::default(),
            false => shown_in(text),
        };
        // The lines of a text that a person changed can say anything, so its digits are enough.
        let mut alone = made.alone.sessions();
        let has_digits = mark.is_changed() && alone.any(|digits| text.contains(digits));
        There {
            is_equal: is_equal(text, &made.body),
            has_to_go: shown.has_any_of(&made.alone) || has_digits,
            shows_held: shown.sessions().any(|one| made.held.contains(one)),
            found: Found { id, mark },
        }
    }

    fn is_of_newer_format(&self) -> bool {
        self.found.mark.is_of_newer_format()
    }

    /// How many records its text was made from, when that says something here: it is for the commits of this run, and nothing
    /// in it has to go.
    fn records(&self, made: &Made) -> Option<u64> {
        let stamp = self.found.mark.stamp.as_ref();
        let stamp = stamp.filter(|stamp| stamp.is_for_the_commits_of(&made.stamp));
        stamp
            .filter(|_| !self.has_to_go)
            .map(|stamp| stamp.records())
    }
}

/// Decides about the comments of its own, by ID with their texts. The one with the smallest ID is kept and gets the text of the
/// run, unless it says as much; the others go. One of the others that was made from more records than the text which the first
/// would have stays, and then nothing is replaced: the newer text would be lost, or be posted by a clone that did not make it.
/// What only this clone can have written goes from the page before all this.
pub(super) fn decide(own: &BTreeMap<u64, String>, made: &Made) -> Decision {
    let mut there = own.iter().map(|(id, text)| There::new(*id, text, made));
    let Some(kept) = there.next() else {
        return Decision {
            action: Action::Created,
            found: None,
            replaces: None,
            removes: Vec::new(),
            stay: Vec::new(),
            showing_held: Vec::new(),
        };
    };
    let own = made.stamp.records();
    let of_kept = kept.records(made).filter(|records| *records >= own);
    let is_left = kept.is_equal || kept.is_of_newer_format() || of_kept.is_some();
    // How many records the text has that the first one will show.
    let most = of_kept.unwrap_or(own);
    let is_newer = |one: &There| {
        one.is_of_newer_format() || one.records(made).is_some_and(|records| records > most)
    };
    let (mut newer, others): (Vec<There>, Vec<There>) = there.partition(is_newer);
    let removes = others.iter().map(|one| one.found.id).collect();

    let replaces_nothing = !kept.has_to_go && !kept.is_of_newer_format();
    newer.sort_by_key(|one| (one.is_of_newer_format(), one.records(made)));
    let newest = newer.pop_if(|_| replaces_nothing);
    let is_replaced = newest.is_none() && !is_left;
    let keep_theirs = newer.iter().chain(&newest);
    let keep_theirs = keep_theirs.chain(Some(&kept).into_iter().filter(|_| !is_replaced));
    let showing_held = keep_theirs.filter(|one| one.shows_held);
    let mut showing_held: Vec<u64> = showing_held.map(|one| one.found.id).collect();
    showing_held.sort_unstable();
    let mut stay: Vec<Found> = newer.into_iter().map(|one| one.found).collect();
    let (action, replaces, there) = match newest {
        Some(newest) => {
            stay.push(kept.found);
            (Action::Left, None, newest)
        }
        None if kept.is_equal => (Action::Unchanged, None, kept),
        None if is_left => (Action::Left, None, kept),
        None => (Action::Replaced, Some(kept.found.id), kept),
    };
    Decision {
        action,
        replaces,
        removes,
        stay,
        showing_held,
        found: Some(there.found),
    }
}
