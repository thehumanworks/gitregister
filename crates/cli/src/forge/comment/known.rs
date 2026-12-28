//! What this clone knows for the text of the comment: its ledger, the sessions that it holds back, and what the remotes have.

use std::collections::BTreeSet;

use register_core::event::RemoteName;
use register_core::forge::comments::Listed;
use register_core::forge::held::RemoteCopy;
use register_core::forge::shown::Named;
use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::Ledger;
use register_core::record::Body;
use register_host::Layout;

use super::private;
use crate::advice;
use crate::machine::Machine;
use crate::place::open;
use crate::sync::gate::would_send;

/// All of it is read from the ledger as it was at one moment.
pub struct Known {
    /// The whole ledger, or the part of it that is about the commits of the request and their sessions.
    pub ledger: Ledger,
    /// Those of the sessions of the request and of the comments that are there which this clone holds back.
    pub held: BTreeSet<SessionId>,
    pub remotes: Vec<RemoteCopy>,
    /// Whether the ledger has a class of records that this version does not know.
    pub has_unknown_classes: bool,
}

/// Reads what is about these commits, and what the comments that are there name beside them.
pub fn known(
    machine: &mut impl Machine,
    layout: &Layout,
    commits: &[Listed],
    named: &Named<'_>,
    program: &str,
) -> Result<Known, String> {
    let of_store = |error| advice::of_store(&error, program);
    let head = open(machine, layout).ledger_head().map_err(of_store)?;
    let ids: Vec<CommitId> = commits.iter().map(|one| one.id.clone()).collect();
    let said = commits.iter().flat_map(|one| &one.said.sessions);
    let mut keys: BTreeSet<SessionKey> = said.cloned().collect();
    let (mut ledger, mut has_unknown_classes) = (Ledger::new(), false);
    let mut sessions: BTreeSet<SessionId> = keys.iter().map(|key| key.id().clone()).collect();
    if let Some(head) = &head {
        let mut store = open(machine, layout);
        sessions.extend(store.sessions_named_by(head, &ids).map_err(of_store)?);
        let part = store.read_ledger_part(head, &ids, &Vec::from_iter(sessions.iter().cloned()));
        let part = part.map_err(of_store)?;
        (ledger, has_unknown_classes) = (part.ledger, part.has_unknown_classes);
    }
    for id in &ids {
        let pairs = ledger.pairs_of_commit(id);
        keys.extend(pairs.iter().map(|pair| pair.session().clone()));
    }
    // A push that took a commit away, a text of another clone or one that a person changed: that is seldom, and only the whole
    // ledger tells which sessions these digits stand for.
    if let Some(head) = &head
        && named.is_beyond(commits, &keys)
    {
        ledger = open(machine, layout).read_ledger(head).map_err(of_store)?;
        keys.extend(named.among(all_sessions(&ledger)).into_iter().cloned());
    }
    let held = private::held(machine, layout, head.as_ref(), &keys, program)?;
    let mut remotes = Vec::new();
    // What the remotes have says something only of records that this clone does not send.
    if !held.is_empty() || ledger.unknown_format() > 0 {
        let mut about: BTreeSet<CommitId> = ids.into_iter().collect();
        about.extend(commits_of(&ledger, &held).cloned());
        sessions.extend(held.iter().cloned());
        let (about, sessions) = (Vec::from_iter(about), Vec::from_iter(sessions));
        // A tombstone goes to a remote that has any record of its session, about whatever commit. This clone need not know that
        // commit here, so the part would not tell.
        let needs_all = bodies(&ledger).any(|body| match body {
            Body::Tombstone(tombstone) => held.contains(tombstone.session().id()),
            Body::Link(_) | Body::Void(_) | Body::Session(_) => false,
        });
        let copies = open(machine, layout).remotes().map_err(of_store)?;
        for (name, kept) in copies {
            let Some(commit) = &kept.ledger else {
                continue;
            };
            let mut store = open(machine, layout);
            let there = match needs_all {
                true => store.read_ledger(commit),
                false => {
                    let part = store.read_ledger_part(commit, &about, &sessions);
                    part.map(|part| part.ledger)
                }
            };
            remotes.push(RemoteCopy {
                ledger: there.map_err(of_store)?,
                // Only what is held back asks for it.
                is_shared_with: !held.is_empty()
                    && RemoteName::new(&name)
                        .is_some_and(|remote| would_send(machine, layout, &remote)),
            });
        }
    }
    Ok(Known {
        ledger,
        held,
        remotes,
        has_unknown_classes,
    })
}

fn bodies(ledger: &Ledger) -> impl Iterator<Item = &Body> {
    let records = ledger.records_under("");
    records.filter_map(|(_, stored)| Some(stored.known()?.body()))
}

/// The session of each record.
fn all_sessions(ledger: &Ledger) -> impl Iterator<Item = &SessionKey> {
    bodies(ledger).map(|body| match body {
        Body::Link(link) => link.session(),
        Body::Void(void) => void.session(),
        Body::Session(entry) => entry.body().session(),
        Body::Tombstone(tombstone) => tombstone.session(),
    })
}

/// The commits that a link of these sessions is about.
fn commits_of<'l>(
    ledger: &'l Ledger,
    sessions: &BTreeSet<SessionId>,
) -> impl Iterator<Item = &'l CommitId> {
    bodies(ledger).filter_map(|body| match body {
        Body::Link(link) => sessions
            .contains(link.session().id())
            .then(|| link.commit()),
        Body::Void(_) | Body::Session(_) | Body::Tombstone(_) => None,
    })
}
