//! The policy `linked`.

use std::collections::BTreeSet;

use super::input::Range;
use super::unread::{Doubts, Effect, Unread};
use super::verdict::{Item, Mark, Policy, Verdict, Violation};
use crate::ids::SessionKey;
use crate::message::is_agent;

fn linked_effect(unread: Unread) -> Effect {
    match unread {
        // The rest may have a marked commit. It gives no link to the commits that were read.
        Unread::RestOfTheRange => Effect::MayAdd,
        // A record that is not understood can withdraw a link as well as add one.
        Unread::RecordOfANewerFormat | Unread::Links => Effect::Unsettles,
        // Each named session wants a link of its own.
        Unread::MoreNamedSessions => Effect::MayAdd,
        // Events make links. Only a person withdraws one, and that is no event.
        Unread::Queue => Effect::MaySupply,
    }
}

/// Whether each commit with an agent mark has the link that the mark asks for. `agents` are addresses beside those of
/// [`crate::message::KNOWN_AGENTS`].
pub fn linked(range: &Range, agents: &[String]) -> Verdict {
    let mut verdict = Verdict::new(Policy::Linked);
    let whole = Doubts::new(range.unread(), linked_effect);
    verdict.leave_open(&Item::new(()), &whole.gaps);
    for commit in &range.commits {
        let said = &commit.said;
        let people = [&commit.author, &commit.committer];
        let mut addresses = people.into_iter().chain(&said.co_authors);
        let has_address = addresses.any(|address| is_agent(address, agents));
        if said.sessions.is_empty() && !has_address {
            continue;
        }
        verdict.look_at_one();
        let this = Item::of_commit(&commit.id, ());
        verdict.leave_open(&this, &Doubts::new(commit.unread(), linked_effect).gaps);

        let doubts = Doubts::new(range.unread().chain(commit.unread()), linked_effect);
        let linked: BTreeSet<&SessionKey> = commit.linked().collect();
        let unlinked = said.sessions.iter().filter(|key| !linked.contains(key));
        for session in unlinked {
            let this = Item {
                session: Some(session.clone()),
                mark: Some(Mark::Named),
                ..this.clone()
            };
            let reason = Violation::NoLinkToTheNamedSession;
            verdict.find_wrong(&this, reason, !doubts.unsettled, &doubts.may_supply);
        }
        if has_address && linked.is_empty() {
            let this = Item {
                mark: Some(Mark::Address),
                ..this
            };
            let reason = Violation::NoLink;
            verdict.find_wrong(&this, reason, !doubts.unsettled, &doubts.may_supply);
        }
    }
    verdict
}
