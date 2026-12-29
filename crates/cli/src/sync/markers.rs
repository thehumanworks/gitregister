//! Markers of pushes that had already ended when a sync began its drain (D103, AutoSync.tla).
//! They are immutable, with distinct names. A retry that has had no new drain keeps the same set.

use std::collections::{BTreeMap, BTreeSet};

use register_core::event::{self, Body, EventName, Parsed, RemoteName};
use register_host::{EntryKind, Host, Layout, pushing};
use register_kernel::limits::MAX_CANONICAL_BYTES;

/// How long the detached process waits without an observable Git.
pub(super) const BLIND: u64 = 5;
const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

#[derive(Default)]
pub(super) struct Markers(BTreeMap<String, Ended>);

/// Even a marker that cannot safely be cleared can have been handled already.
#[derive(Default)]
pub(super) struct Ended {
    known: BTreeSet<EventName>,
    clear: Vec<EventName>,
}

impl Markers {
    /// All remotes are read together, including those of deletions that a drain can add.
    pub(super) fn read(host: &mut impl Host, layout: &Layout) -> Self {
        let mut markers = Self::default();
        let dir = format!("{}/events", layout.register());
        let mut names = Vec::new();
        let listed = host.visit_dir(&dir, &mut |name, kind| {
            if kind == EntryKind::File
                && let Some(name) = name.and_then(EventName::parse)
            {
                names.push(name);
            }
            true
        });
        if listed.is_err() {
            return markers;
        }
        let now = host.now() / 1_000_000_000;
        let mut gone = BTreeMap::new();
        for name in names {
            let path = format!("{dir}/{name}");
            let Ok(bytes) = host.read_file(&path, MAX_CANONICAL_BYTES as u64) else {
                continue;
            };
            let Ok(Parsed::Known(event)) = event::parse(&bytes) else {
                continue;
            };
            let Body::Pushed(push) = event.body() else {
                continue;
            };
            let age = now.saturating_sub(push.at.seconds());
            let ended = match push.pusher {
                Some(pid) => age > DAY || *gone.entry(pid).or_insert_with(|| pushing::gone(pid)),
                None => age >= BLIND,
            };
            if ended {
                let found = markers
                    .0
                    .entry(push.remote.as_str().to_string())
                    .or_default();
                found.known.insert(name);
                if push.pusher.is_some() || age > HOUR {
                    found.clear.push(name);
                }
            }
        }
        markers
    }

    pub(super) fn take(&mut self, remote: &RemoteName) -> Ended {
        self.0.remove(remote.as_str()).unwrap_or_default()
    }
}

impl Ended {
    /// Clears only the pushes seen before a completed drain. Only a newly finished push, never a
    /// surviving marker of one we know, is reason to begin another round.
    pub(super) fn finish(
        self,
        host: &mut impl Host,
        layout: &Layout,
        remote: &RemoteName,
        drained: bool,
    ) -> Option<Self> {
        if drained {
            let dir = format!("{}/events", layout.register());
            for name in self.clear {
                let _ = host.remove_file(&format!("{dir}/{name}"));
            }
        }
        let next = Markers::read(host, layout).take(remote);
        (!next.known.is_subset(&self.known)).then_some(next)
    }
}
