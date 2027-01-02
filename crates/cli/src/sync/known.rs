//! What this clone knows of its remotes without asking one, for `status` and `doctor`: what was agreed to and whether that still
//! stands, what the state files say, and what the store's copy of the ledger of the remote lacks.

use std::collections::{BTreeMap, BTreeSet};

use register_core::event::RemoteName;
use register_core::ids::{CommitId, Time};
use register_core::sync::consent::Changed;
use register_core::sync::{Level, Parsed, RemoteError, Trusted};
use register_host::transport::TransportError;
use register_host::{EntryKind, Host, HostError, Layout, OfRemote as Copy};
use register_kernel::names::FORMAT_PATH;

use super::gate::{Agreed, agreed, place_of};
use super::purging::Notes;
use super::settings::Settings;
use super::state::{Files, Name};
use crate::machine::Machine;
use crate::place::{StoreState, list, open};

/// What a state file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum File<T> {
    Absent,
    Known(T),
    /// It is damaged, or a newer version wrote it.
    Unreadable,
}

/// What is known of a remote.
#[derive(Debug, Clone)]
pub struct Known {
    pub remote: RemoteName,
    /// The level that holds now: the lower one of the configuration's and of what was agreed to.
    pub level: Level,
    pub agreed: Agreed,
    /// Why nothing may be pushed to it whatever was agreed to, when something is to be shared with it.
    pub refusal: Option<String>,
    pub is_auto: bool,
    /// When its ledger was accepted last.
    pub fetched: File<Time>,
    /// Why the last run did not finish there.
    pub error: File<RemoteError>,
    /// The path of a symbolic link among its state files. Nothing in them is read then.
    pub link: Option<String>,
    /// How many records of this clone the copy of its ledger lacks. None when that cannot be told.
    pub lacks: Option<usize>,
    /// Whether a run of this clone waits for the key to sign its ledger.
    pub is_key_awaited: bool,
    /// How many deletions are not finished there.
    pub purging: usize,
}

/// What is known of every remote that gitregister has something to do with, in the order of their names: those with a setting that
/// shares or fetches, those with state files, and those where a deletion waits.
pub fn all(
    machine: &mut impl Machine,
    layout: &Layout,
    settings: &Settings,
    store: StoreState,
    purging: &Notes,
) -> Result<Vec<Known>, HostError> {
    let waiting = purging.remotes();
    let mut remotes = settings.synced();
    remotes.extend(with_files(machine, layout)?);
    remotes.extend(waiting.iter().map(|(remote, _)| remote.clone()));
    remotes.sort_by(|one, other| one.as_str().cmp(other.as_str()));
    remotes.dedup();
    if remotes.is_empty() {
        return Ok(Vec::new());
    }
    let ledgers = match store {
        StoreState::Present => Ledgers::read(machine, layout),
        StoreState::Absent => Some(Ledgers::default()),
        StoreState::Broken => None,
    };
    let mut all = Vec::new();
    for remote in remotes {
        let purging = waiting.iter().find(|(one, _)| *one == remote);
        let purging = purging.map_or(0, |(_, count)| *count);
        let mut known = of_remote(machine, layout, remote, settings)?;
        known.purging = purging;
        if let Some(ledgers) = &ledgers {
            known.lacks = ledgers.lacks(machine, layout, &known.remote);
        }
        if store == StoreState::Present {
            let is_awaited = open(machine, layout).is_key_awaited(&known.remote);
            known.is_key_awaited = is_awaited.unwrap_or(false);
        }
        all.push(known);
    }
    Ok(all)
}

/// The remotes that have a directory with state files.
fn with_files(host: &mut impl Host, layout: &Layout) -> Result<Vec<RemoteName>, HostError> {
    let listing = list(host, &format!("{}/state/remotes", layout.register()))?;
    let entries = listing.map_or(Vec::new(), |listing| listing.entries);
    let directories = entries.iter().filter(|entry| entry.kind == EntryKind::Dir);
    Ok(directories
        .filter_map(|entry| RemoteName::new(&entry.name))
        .collect())
}

fn of_remote(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: RemoteName,
    settings: &Settings,
) -> Result<Known, HostError> {
    let set = settings.of(&remote);
    let files = Files::find(machine, layout, &remote)?;
    let link = files.link(machine)?;
    let (mut consent, mut fetched, mut error) = (None, File::Absent, File::Absent);
    if link.is_none() {
        consent = files.consent(machine)?;
        fetched = read(machine, &files, Name::Trusted, |bytes| {
            Trusted::parse(bytes).ok().and_then(Parsed::known)
        })?;
        error = read(machine, &files, Name::Error, |bytes| {
            RemoteError::parse(bytes).ok().and_then(Parsed::known)
        })?;
    }
    let fetched = match fetched {
        File::Known(trusted) => File::Known(trusted.at),
        File::Unreadable => File::Unreadable,
        File::Absent => File::Absent,
    };
    let (mut now, mut refusal) = (Agreed::Never, None);
    // Of a remote that nothing is shared with nobody asks where it is.
    if set.level != Ok(Level::None) {
        let place = match place_of(machine, layout, &remote) {
            Ok(place) => place,
            Err(TransportError::Host(error)) => return Err(error),
            Err(error) => Err((None, error.to_string())),
        };
        let place = match place {
            Ok(place) => Some(place),
            Err((place, why)) => {
                refusal = Some(why);
                place
            }
        };
        now = match place {
            Some(place) => agreed(&remote, &set, consent.as_ref(), &place),
            // Wherever it was agreed to send something, it is not there.
            None => Agreed::Again(
                Changed {
                    urls: consent.is_some(),
                    level: consent.is_none(),
                    commits: false,
                },
                "it cannot be told where the remote is".to_string(),
            ),
        };
    }
    let level = consent.map_or(Level::None, |consent| consent.level());
    Ok(Known {
        level: set.level.unwrap_or(Level::None).min(level),
        agreed: now,
        refusal,
        is_auto: set.is_auto,
        fetched,
        error,
        link,
        lacks: None,
        is_key_awaited: false,
        purging: 0,
        remote,
    })
}

fn read<T>(
    host: &mut impl Host,
    files: &Files,
    name: Name,
    parse: impl FnOnce(&[u8]) -> Option<T>,
) -> Result<File<T>, HostError> {
    Ok(match files.read(host, name)? {
        None => File::Absent,
        Some(bytes) => parse(&bytes).map_or(File::Unreadable, File::Known),
    })
}

/// The ledger of this clone by the paths of its records, and the copies of the ledgers of the remotes.
#[derive(Default)]
struct Ledgers {
    own: BTreeSet<String>,
    head: Option<CommitId>,
    copies: BTreeMap<String, Copy>,
}

impl Ledgers {
    /// Reads them. None when the store does not give them, which `status` says of the store already.
    fn read(machine: &mut impl Machine, layout: &Layout) -> Option<Ledgers> {
        let mut store = open(machine, layout);
        let head = store.ledger_head().ok()?;
        let own = match &head {
            Some(head) => store.ledger_paths(head).ok()?,
            None => Vec::new(),
        };
        let copies = store.remotes().ok()?;
        Some(Ledgers {
            own: own.into_iter().filter(|path| path != FORMAT_PATH).collect(),
            head,
            copies,
        })
    }

    /// How many records the copy of a remote lacks, by the names of their files: a record never changes.
    fn lacks(
        &self,
        machine: &mut impl Machine,
        layout: &Layout,
        remote: &RemoteName,
    ) -> Option<usize> {
        let copy = self.copies.get(remote.as_str());
        let Some(copy) = copy.and_then(|copy| copy.ledger.as_ref()) else {
            return Some(self.own.len());
        };
        if Some(copy) == self.head.as_ref() {
            return Some(0);
        }
        let theirs = open(machine, layout).ledger_paths(copy).ok()?;
        let theirs: BTreeSet<String> = theirs.into_iter().collect();
        Some(self.own.difference(&theirs).count())
    }
}
