//! One round: the steps of `core::drain::round`, each with what it asks for.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::{
    Directory, Ended, Found, LookedAt, Matched, Opening, States, Unlisted, Written, begin,
};
use register_core::drain::{
    Carried, Family, Fault, File, Looked, Parsed, Remembered, Replacements, SessionState, Standing,
    StateError, Tried,
};
use register_core::event::{AbsolutePath, EventName};
use register_core::ids::{CommitId, SessionId, SessionKey, Time};
use register_core::ledger::Ledger;
use register_host::{Applied, Host, HostError, Layout, Locked};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use super::Stopped;
use super::arena::Arena;
use super::history::histories;
use super::look::{Known, Looker};
use super::queue::Queue;
use super::reflog::reflogs;
use super::standing::{Asked, standings};
use crate::config::Config;
use crate::machine::Machine;
use crate::place::{list, open};
use crate::real_paths::RealPaths;

/// The most bytes of `state/sessions/<session id>` (FORMATS section 6).
pub const MAX_SESSION_STATE: u64 = MAX_CANONICAL_BYTES as u64 * 66;

/// What stays the same through a drain.
pub struct Around<'l> {
    pub layout: &'l Layout,
    pub config: Config,
    pub worktrees: Vec<String>,
    pub paths: RealPaths,
    /// What the rounds found out about transcripts.
    pub known: BTreeMap<SessionKey, Known>,
    /// The sessions whose entries in the ledger could not be read, as far as this drain has told the log of them.
    pub damaged: BTreeSet<SessionId>,
    /// When the store was made, as far as the filesystem says. Nobody writes that file again.
    pub made: Option<u64>,
}

impl Around<'_> {
    /// Takes over what the turn before this one found out about transcripts, if the settings and the worktrees by which it did
    /// are the same. The secrets of the user are compared too: both turns have them in memory. What it says of the store is
    /// asked again.
    pub fn go_on_from(&mut self, before: Around<'_>) {
        self.damaged = before.damaged;
        let (config, earlier) = (&self.config, &before.config);
        if config.rules == earlier.rules
            && config.max_bytes == earlier.max_bytes
            && config.exclude == earlier.exclude
            && self.worktrees == before.worktrees
        {
            self.known = before.known;
        }
    }
}

/// What a round begins with.
pub struct Given {
    pub files: Vec<File>,
    /// As in [`Opening`].
    pub others: BTreeSet<EventName>,
    pub replaced: Replacements,
    pub news: BTreeSet<SessionKey>,
    pub changed_files: BTreeSet<EventName>,
    pub carried: Carried,
    pub tried: Result<Parsed<Tried>, StateError>,
    pub is_paused: bool,
    /// The commit of the ledger, or why it is not known.
    pub head: Result<Option<CommitId>, Fault>,
    pub lock: Locked,
}

/// What a round did beside what it says itself.
pub struct Did {
    /// The most bytes of transcripts that it held.
    pub held: usize,
    pub has_written: bool,
    /// How many entries of sessions could not be read in the ledger, beside those of earlier rounds.
    pub damaged: usize,
    /// The files of `captured/` and `facts/` that are still to be written, by their paths. With them the next drain takes a
    /// transcript for known, and nothing it says is news for a commit any more. So `tried` is written first.
    pub cache: Vec<(String, Vec<u8>)>,
}

/// Runs a round as far as the state files. The events are left to the caller.
pub fn run(
    machine: &mut impl Machine,
    around: &mut Around<'_>,
    given: Given,
    queue: &mut Queue,
    announced: Option<&str>,
) -> Result<(Ended, Did), Stopped> {
    let layout = around.layout;
    let worktrees = around.worktrees.iter();
    let begun = begin(Opening {
        files: given.files,
        carried: given.carried,
        tried: given.tried,
        now: Time::new(machine.now() / 1_000_000_000).ok_or(Stopped::Clock)?,
        is_paused: given.is_paused,
        worktrees: worktrees
            .filter_map(|path| AbsolutePath::new(path))
            .collect(),
        others: given.others,
        replaced: given.replaced,
        news: given.news,
    })
    .changed_files(given.changed_files);
    let (begun, ids) = match begun.states() {
        States::Of(ids) => (begun, ids),
        States::All => match all_states(machine, layout) {
            Ok(ids) => (begun, ids),
            // The sessions of the events can be captured all the same.
            Err(why) => {
                let ids = begun.sessions();
                (begun.unlisted(why), ids)
            }
        },
    };
    let states = states(machine, layout, ids);
    let mut folded = begun.answer(states);

    // What is read of the transcripts lives as long as the plan that borrows it.
    let (taken, prepared) = (Arena::new(), Arena::new());
    let base = given.head.clone().ok().flatten();
    let mut looker = Looker::new(machine, around, given.head, &taken, &prepared);
    looker.had_room.clone_from(folded.had_room());
    looker.has_commits = folded.has_commits();
    looker.work_elsewhere(&mut folded);
    let families = looker.families(&folded.sessions());
    let captured = folded.answer(families);
    let above = looker.above_all(&captured.silent());
    let captured = captured.with_above(above);

    let none = Ledger::new();
    // The step names every commit. For one that waits without news nothing is asked, and the next step knows which do. The
    // ledger is read once for all.
    let due: BTreeSet<CommitId> = match captured.commits().is_empty() {
        true => BTreeSet::new(),
        false => {
            let sorted = captured.clone().answer(&none);
            let commits = sorted.commits().map(|(_, commit)| &commit.commit);
            let pairs = sorted.rewrites();
            let pairs = pairs.flat_map(|(_, rewrite)| rewrite.pairs.as_slice());
            let replaced = pairs.flat_map(|(old, new)| [old, new]);
            commits.chain(replaced).cloned().collect()
        }
    };
    let links = match due.is_empty() {
        true => Ok(Ledger::new()),
        false => looker.links(&due.into_iter().collect::<Vec<_>>()),
    };
    let sorted = captured.answer(links.as_ref().unwrap_or(&none));
    let commits = sorted.commits().map(|(name, commit)| Asked {
        event: name,
        worktree: commit.worktree.as_str(),
        commits: vec![&commit.commit],
    });
    let rewrites = sorted.rewrites().map(|(name, rewrite)| Asked {
        event: name,
        worktree: rewrite.worktree.as_str(),
        commits: rewrite
            .pairs
            .as_slice()
            .iter()
            .map(|(_, new)| new)
            .collect(),
    });
    let asked = commits.chain(rewrites);
    let on_the_way = sorted.on_the_way();
    let (mut standings, here) = match &links {
        Ok(_) => standings(looker.machine, layout, asked, &on_the_way),
        Err(fault) => {
            let failed = asked.map(|asked| (asked.event, Standing::Failed(*fault)));
            (failed.collect(), BTreeSet::new())
        }
    };
    // A rebase can have ended between the listing and the question whether Git was busy. Hold
    // the temporary commits too: deciding one now could give the squash an extra origin.
    let free = sorted
        .rewrites()
        .filter(|(name, _)| {
            matches!(
                standings.get(name),
                Some(Standing::Here | Standing::Unreached | Standing::Gone)
            )
        })
        .map(|(_, pair)| &pair.worktree)
        .collect();
    let changed = queue
        .changed(looker.machine, &free)
        .map_err(|error| Stopped::Host(super::QUEUE, error))?;
    if !changed.is_empty() {
        let commits = sorted
            .commits()
            .map(|(name, commit)| (name, &commit.worktree));
        let rewrites = sorted.rewrites().map(|(name, pair)| (name, &pair.worktree));
        for (name, worktree) in commits.chain(rewrites) {
            if changed.contains(worktree) {
                standings.insert(name, Standing::Busy);
            }
        }
    }
    let worktrees = sorted.worktrees(&standings, &here);
    let reflogs = reflogs(looker.machine, layout, worktrees);
    let matched = sorted.answer(&standings, here, &reflogs);
    let looked = if given.is_paused {
        Ok(while_paused(&mut looker, &matched))
    } else {
        looker.candidates(&matched)
    };
    let weighed = matched.answer(looked);
    let histories = histories(looker.machine, &weighed.commits());
    let drafted = weighed.answer(&histories);

    let written_captures = drafted.captures().into_keys().cloned();
    let written_captures: BTreeSet<SessionKey> = written_captures.collect();
    let mut observed = looker.observations();
    let Looker {
        stock,
        newer,
        held,
        read,
        mut seen,
        damaged,
        ..
    } = looker;
    let (planned, plan) = drafted.plan(base, &stock);
    let written = match plan.is_empty() {
        true => Written::Whole,
        false => match open(machine, layout).apply(&plan, given.lock) {
            Ok(Applied::Done(_)) => Written::Whole,
            // Without locks another writer can come between. The next drain works from what is there then.
            Ok(Applied::Moved) | Err(_) => Written::Failed(Fault::Git),
        },
    };
    let has_written = !plan.is_empty() && written == Written::Whole;
    if written == Written::Whole {
        for (session, (files, is_outside)) in read {
            let is_written = written_captures.contains(&session);
            let looked = seen.remove(&session);
            if let Some(looked) = looked.and_then(|looked| Remembered::of(looked, is_written)) {
                let known = Known {
                    files,
                    is_outside,
                    looked,
                };
                around.known.insert(session, known);
            }
        }
    }
    let applied = planned.answer(written);

    let mut unwritten = BTreeSet::new();
    let mut cache = Vec::new();
    for file in applied.files() {
        if newer.contains(&(file.directory, file.session.clone())) {
            continue;
        }
        let (directory, id) = (file.directory.as_str(), file.session.as_str());
        let path = format!("{}/state/{directory}/{id}", layout.register());
        if file.directory != Directory::Sessions {
            cache.push((path, file.bytes));
        } else if let Err(error) = super::replace(machine, announced, &path, &file.bytes) {
            if announced.is_some() && error.is_not_found() {
                return Err(Stopped::Host(super::WRITE, error));
            }
            unwritten.insert(file.session);
        }
    }
    observed.retain(|session, _| {
        !unwritten.contains(session.id())
            && !newer.contains(&(Directory::Sessions, session.id().clone()))
    });
    let ended = applied.answer_with_observations(
        &unwritten,
        (given.lock == Locked::Held).then_some(&observed),
    );
    let told = around.damaged.len();
    around.damaged.extend(damaged);
    let did = Did {
        held,
        has_written,
        damaged: around.damaged.len().saturating_sub(told),
        cache,
    };
    Ok((ended, did))
}

/// Even discovery reads transcript headers, including those of possible children. Only the
/// register can rule out a candidate during a pause. A search left unanswered holds the
/// commits that depend on it, including those with no marker in the same worktree.
fn while_paused(
    looker: &mut Looker<'_, '_, '_, '_, impl Machine>,
    matched: &Matched<'_>,
) -> LookedAt {
    let asks = matched.sessions();
    if asks.is_empty() {
        return LookedAt::default();
    }
    looker.prepare(asks.iter().map(|ask| ask.session));
    let mut answers = LookedAt::default();
    for ask in asks {
        let session = ask.session;
        let looked = if looker.is_purged(session) {
            Looked::Purged
        } else if ask.workspaces_missing
            || matches!(looker.is_withheld(session, &ask.directories), Ok(true))
        {
            Looked::Excluded
        } else {
            Looked::Paused
        };
        answers
            .families
            .insert(session.clone(), Family::alone(looked));
    }
    answers
}

/// The names of all state files of sessions. A listing that fails must not look like a directory with nothing in it.
pub fn all_states(host: &mut impl Host, layout: &Layout) -> Result<BTreeSet<SessionId>, Unlisted> {
    let listing = list(host, &format!("{}/state/sessions", layout.register()));
    let listing = listing.map_err(|error| match error {
        HostError::TooManyEntries { .. } => Unlisted::TooMany,
        _ => Unlisted::Failed,
    })?;
    let entries = listing.map_or(Vec::new(), |listing| listing.entries);
    let ids = entries.iter();
    Ok(ids
        .filter_map(|entry| SessionId::new(&entry.name))
        .collect())
}

/// These state files. Those that are not there are not named.
pub fn states(
    host: &mut impl Host,
    layout: &Layout,
    ids: BTreeSet<SessionId>,
) -> BTreeMap<SessionId, Found> {
    let directory = format!("{}/state/sessions", layout.register());
    let mut states = BTreeMap::new();
    for id in ids {
        let read = host.read_file(&format!("{directory}/{}", id.as_str()), MAX_SESSION_STATE);
        let found = match read {
            Ok(bytes) => Found::Bytes(SessionState::parse(&bytes)),
            Err(error) if error.is_not_found() => continue,
            // It is damaged.
            Err(HostError::FileTooLarge { .. }) => Found::Bytes(SessionState::parse(b"")),
            Err(_) => Found::Unreadable,
        };
        states.insert(id, found);
    }
    states
}
