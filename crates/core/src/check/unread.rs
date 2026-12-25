//! What was not read, and what that can mean for a policy.

use super::input::{Range, RangeCommit};
use super::verdict::Gap;
use crate::message::Said;

/// Something of the range that was not read. Each policy says of every kind what it means for it, in a match without a
/// wildcard, so that a new kind cannot be forgotten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unread {
    RestOfTheRange,
    RecordOfANewerFormat,
    Links,
    MoreNamedSessions,
    Queue,
}

impl Unread {
    fn gap(self) -> Gap {
        match self {
            Unread::RestOfTheRange => Gap::RangeIsCut,
            Unread::RecordOfANewerFormat => Gap::NewerFormat,
            Unread::Links => Gap::LinksNotRead,
            Unread::MoreNamedSessions => Gap::TooManyNamedSessions,
            Unread::Queue => Gap::QueueNotRead,
        }
    }
}

impl Range {
    /// What was not read, apart from the commits. Every field is named here, so that a new one is not passed over.
    pub(super) fn unread(&self) -> impl Iterator<Item = Unread> + use<> {
        let Range {
            commits: _,
            is_cut,
            queue_not_read,
        } = self;
        let cut = is_cut.then_some(Unread::RestOfTheRange);
        cut.into_iter()
            .chain(queue_not_read.then_some(Unread::Queue))
    }
}

impl RangeCommit {
    /// What was not read of the commit.
    pub(super) fn unread(&self) -> impl Iterator<Item = Unread> + use<> {
        let RangeCommit {
            id: _,
            said:
                Said {
                    sessions: _,
                    names_more,
                    co_authors: _,
                },
            author: _,
            committer: _,
            pairs: _,
            newer_format,
            links_not_read,
        } = self;
        let newer = newer_format.then_some(Unread::RecordOfANewerFormat);
        newer
            .into_iter()
            .chain(links_not_read.then_some(Unread::Links))
            .chain(names_more.then_some(Unread::MoreNamedSessions))
    }
}

/// What it means for a policy that something was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Effect {
    /// Nothing.
    None,
    /// There may be more to look at. What is wrong with the rest is wrong all the same.
    MayAdd,
    /// What is missing may be there. What was found stays found.
    MaySupply,
    /// Both: there may be more to look at, and what is missing may be there.
    MayAddOrSupply,
    /// Nothing is certain about what it touches, whether it looks good or bad.
    Unsettles,
}

/// What the unread things mean together.
#[derive(Debug, Default)]
pub(super) struct Doubts {
    /// Why the policy does not hold, whatever was found.
    pub(super) gaps: Vec<Gap>,
    /// Whether nothing can be called a violation.
    pub(super) unsettled: bool,
    /// Why what is missing cannot be called a violation.
    pub(super) may_supply: Vec<Gap>,
}

impl Doubts {
    pub(super) fn new(
        unread: impl Iterator<Item = Unread>,
        effect: fn(Unread) -> Effect,
    ) -> Doubts {
        let mut doubts = Doubts::default();
        for one in unread {
            match effect(one) {
                Effect::None => {}
                Effect::MayAdd => doubts.gaps.push(one.gap()),
                Effect::MaySupply => doubts.may_supply.push(one.gap()),
                Effect::MayAddOrSupply => {
                    doubts.gaps.push(one.gap());
                    doubts.may_supply.push(one.gap());
                }
                Effect::Unsettles => {
                    doubts.gaps.push(one.gap());
                    doubts.unsettled = true;
                }
            }
        }
        doubts
    }
}
