//! The markers that `pre-push` leaves in the queue, and which of them a `sync` may take away (ARCHITECTURE section 5.5, "Auto";
//! DECISIONS D103; model `AutoSync`, rules 3 and 10).
//!
//! They are read before the drain with which the run begins. A push that was over then has its commits in the queue that this
//! drain does, so a run that finishes after it has done all that the push is for. Of a marker that was read later nobody can say
//! that.

use std::collections::{BTreeMap, BTreeSet};

use register_core::event::{self, Body, EventName, Parsed, ProcessId, Pushed, RemoteName};
use register_core::ids::Time;
use register_core::sync::pushes::UserPush;
use register_host::{EntryKind, Host, Layout, MAX_DIR_ENTRIES};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use crate::machine::Machine;

/// A marker, as one look found it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Marker {
    remote: RemoteName,
    push: UserPush,
}

/// The markers of all remotes that one look found, by the names of their events. What could not be read is not among them, so it
/// stays for the next run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Markers {
    all: BTreeMap<EventName, Marker>,
    /// Whether the run that read them may take none of them away.
    stay: bool,
}

impl Markers {
    /// Reads them. No lock is needed, because an event never changes. Of a queue with more events than a drain looks at in one
    /// piece the newest ones are read, which are those of the last pushes.
    pub fn read(machine: &mut impl Machine, layout: &Layout) -> Markers {
        let directory = directory(layout);
        let mut names = BTreeSet::new();
        let seen = machine.visit_dir(&directory, &mut |name, kind| {
            let name = name.filter(|_| kind == EntryKind::File);
            names.extend(name.and_then(EventName::parse));
            if names.len() > MAX_DIR_ENTRIES {
                names.pop_first();
            }
            true
        });
        if seen.is_err() {
            return Markers::default();
        }
        let mut pushes = Vec::new();
        for name in names {
            let read =
                machine.read_file(&format!("{directory}/{name}"), MAX_CANONICAL_BYTES as u64);
            let event = read.ok().and_then(|bytes| event::parse(&bytes).ok());
            if let Some(Parsed::Known(event)) = event
                && let Body::Pushed(pushed) = event.body()
            {
                pushes.push((name, pushed.clone()));
            }
        }
        Markers::of(machine, pushes)
    }

    /// The markers in these events, and how their pushes stand now.
    pub fn of(machine: &mut impl Machine, pushes: Vec<(EventName, Pushed)>) -> Markers {
        let Some(now) = Time::new(machine.now() / 1_000_000_000) else {
            return Markers::default();
        };
        let mut running = BTreeMap::new();
        let mut all = BTreeMap::new();
        for (name, pushed) in pushes {
            let is_running = pushed
                .pusher
                .and_then(|id| is_running(machine, &mut running, id));
            let push = UserPush::of(&pushed, now, is_running);
            let remote = pushed.remote;
            all.insert(name, Marker { remote, push });
        }
        Markers { all, stay: false }
    }

    /// The same for a run whose drain did not come to its end when `is_drained` is false: an event of one of the pushes can wait
    /// still, so none of the markers is taken away.
    #[must_use]
    pub fn after_drain(self, is_drained: bool) -> Markers {
        Markers {
            stay: self.stay || !is_drained,
            ..self
        }
    }

    /// Takes away those of the remote whose push was over for sure, after a run that finished there. One that cannot be removed
    /// stays for the next run.
    pub(super) fn clear(&self, host: &mut impl Host, layout: &Layout, remote: &RemoteName) {
        let directory = directory(layout);
        let of_remote = self.all.iter().filter(|(_, one)| one.remote == *remote);
        for (name, _) in of_remote.filter(|(_, one)| !self.stay && one.push == UserPush::Over) {
            let _ = host.remove_file(&format!("{directory}/{name}"));
        }
    }

    /// Whether one of the remote is of a push that is over and that `before` does not know as over. A run that knew no more than
    /// `before` can have missed what that push is for.
    pub(super) fn has_new(&self, remote: &RemoteName, before: &Markers) -> bool {
        let is_over = |one: &Marker| one.push.is_over();
        let mut of_remote = self.all.iter().filter(|(_, one)| one.remote == *remote);
        of_remote.any(|(name, one)| is_over(one) && !before.all.get(name).is_some_and(is_over))
    }

    /// How the pushes stand of which the remote has a marker.
    pub fn at_remote<'a>(&'a self, remote: &'a RemoteName) -> impl Iterator<Item = UserPush> + 'a {
        let of_remote = self.all.values().filter(move |one| one.remote == *remote);
        of_remote.map(|one| one.push)
    }
}

/// The markers of a repository, for a command that is about to drain. Without a repository or a register that can be used there are
/// none, and the command says itself what is wrong.
pub fn before_drain(machine: &mut impl Machine) -> Markers {
    match machine.discover() {
        Ok(layout) if machine.link_in_register(&layout) == Ok(None) => {
            Markers::read(machine, &layout)
        }
        _ => Markers::default(),
    }
}

fn directory(layout: &Layout) -> String {
    format!("{}/events", layout.register())
}

/// Whether a process runs. The pushes of one alias or script can have one Git, which is asked for once.
fn is_running(
    machine: &mut impl Machine,
    known: &mut BTreeMap<ProcessId, Option<bool>>,
    id: ProcessId,
) -> Option<bool> {
    if let Some(is_running) = known.get(&id) {
        return *is_running;
    }
    let is_running = machine.is_running(id);
    known.insert(id, is_running);
    is_running
}
