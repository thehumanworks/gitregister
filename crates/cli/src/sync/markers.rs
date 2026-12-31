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
pub(super) struct Markers {
    by_remote: BTreeMap<String, Ended>,
    incomplete: bool,
}

/// Even a marker that cannot safely be cleared can have been handled already.
#[derive(Default)]
pub(super) struct Ended {
    known: BTreeSet<EventName>,
    clear: Vec<EventName>,
    incomplete: bool,
    /// Only the proposals of pushes newly ended since the preceding round (D110).
    pub(super) fresh: BTreeSet<String>,
}

impl Markers {
    /// All remotes are read together, including those of deletions that a drain can add.
    pub(super) fn read(host: &mut impl Host, layout: &Layout) -> Self {
        Self::since(host, layout, None)
    }

    fn since(
        host: &mut impl Host,
        layout: &Layout,
        previous: Option<(&RemoteName, &BTreeSet<EventName>)>,
    ) -> Self {
        let mut markers = Self::default();
        let dir = format!("{}/events", layout.register());
        let mut names = Vec::new();
        let listed = host.visit_dir(&dir, &mut |name, kind| {
            if name.is_none() {
                markers.incomplete = true;
            }
            if let Some(name) = name.and_then(EventName::parse) {
                if kind == EntryKind::File {
                    names.push(name);
                } else {
                    markers.incomplete = true;
                }
            }
            true
        });
        if listed.is_err() {
            markers.incomplete = true;
            return markers;
        }
        let now = host.now() / 1_000_000_000;
        let mut gone = BTreeMap::new();
        for name in names {
            let path = format!("{dir}/{name}");
            let Ok(bytes) = host.read_file(&path, MAX_CANONICAL_BYTES as u64) else {
                markers.incomplete = true;
                continue;
            };
            let Ok(Parsed::Known(event)) = event::parse(&bytes) else {
                markers.incomplete = true;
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
                    .by_remote
                    .entry(push.remote.as_str().to_string())
                    .or_default();
                found.known.insert(name);
                if let Some((remote, known)) = previous
                    && remote == &push.remote
                    && !known.contains(&name)
                    && let Some(ids) = &push.updates
                {
                    found.fresh.extend(ids.as_slice().iter().cloned());
                }
                if push.pusher.is_some() || age > HOUR {
                    found.clear.push(name);
                }
            }
        }
        markers
    }

    pub(super) fn take(&mut self, remote: &RemoteName) -> Ended {
        let mut ended = self.by_remote.remove(remote.as_str()).unwrap_or_default();
        ended.incomplete = self.incomplete;
        ended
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
        // Even a perfectly matching *old* marker can reappear after a failed read. That
        // snapshot establishes no difference. A new push still has its own worker.
        if self.incomplete {
            return None;
        }
        let next = Markers::since(host, layout, Some((remote, &self.known))).take(remote);
        (!next.known.is_subset(&self.known)).then_some(next)
    }
}

/// During repair, combine reminders that a sync could clear, for remotes that
/// have no sharing setting or explicitly share nothing (AutoSyncMarkers.Look).
/// A missing or unreadable setting file must not turn a failed read into permission.
pub(crate) fn combine_pushes(host: &mut impl Host, layout: &Layout) -> u64 {
    let markers = Markers::read(host, layout);
    let mut repeated = markers
        .by_remote
        .into_iter()
        .filter(|(_, ended)| ended.clear.len() >= 2)
        .peekable();
    if repeated.peek().is_none() {
        return 0;
    }
    let Ok(settings) = super::settings::Settings::for_status(host) else {
        return 0;
    };
    let dir = format!("{}/events", layout.register());
    let mut removed = 0u64;
    for (remote, ended) in repeated {
        if let Some(name) = RemoteName::new(&remote)
            && settings.of(&name).level == Ok(register_core::sync::Level::None)
        {
            removed = removed.saturating_add(ended.combine(host, &dir, &name));
        }
    }
    removed
}

impl Ended {
    /// An earlier sync can still remove every name it saw, including one of
    /// these. A fresh name keeps later pushes visible even if sharing changes
    /// again. Preserve age and pusher, but a new name cannot attest an old update.
    fn combine(&self, host: &mut impl Host, dir: &str, remote: &RemoteName) -> u64 {
        let copy = self.clear.iter().find_map(|name| {
            let path = format!("{dir}/{name}");
            let bytes = host.read_file(&path, MAX_CANONICAL_BYTES as u64).ok()?;
            let Parsed::Known(event) = event::parse(&bytes).ok()? else {
                return None;
            };
            let Body::Pushed(push) = event.body() else {
                return None;
            };
            if &push.remote != remote {
                return None;
            }
            let reminder = event::Pushed {
                updates: None,
                ..push.clone()
            };
            event::Event::new(Body::Pushed(reminder)).ok()
        });
        let Some(reminder) = copy else {
            return 0;
        };

        // Write before Take. An occupied name, a full disk or a cut before
        // publication costs only a retry on a later repair.
        let name = super::purging::stamp(host);
        let fresh = format!("{dir}/{name}");
        if self.known.contains(&name)
            || host.exchange(&fresh, None, reminder.encode(), 0o600) != Ok(true)
        {
            return 0;
        }
        let mut taken = 0u64;
        for name in &self.clear {
            if host.remove_if_present(&format!("{dir}/{name}")) == Ok(true) {
                taken = taken.saturating_add(1);
            }
        }
        // Finish. If every original is already gone or could not be
        // removed, the replacement does not stand for any push of ours.
        if taken == 0 {
            let _ = host.remove_file(&fresh);
        }
        taken.saturating_sub(1)
    }
}
