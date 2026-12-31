//! The state files `state/purging/<session id>`: the deletions that are not finished, on every remote and in this clone
//! (ARCHITECTURE section 5.6).

use std::collections::BTreeMap;
use std::process;
use std::sync::atomic::{AtomicU32, Ordering};

use register_core::event::{EventName, RemoteName};
use register_core::ids::{CommitId, SessionId};
use register_core::sync::Parsed;
use register_core::sync::purge::{Ending, Kind, Purging};
use register_host::{EntryKind, Host, HostError, Layout};

use crate::advice;
use crate::machine::Machine;
use crate::place::{list, open, take_lock, there};

/// The most that is read of a state file.
const MOST_READ: u64 = 1024 * 1024;

/// The number of the next stamp of this program.
static NEXT: AtomicU32 = AtomicU32::new(0);

/// A stamp that no entry had before: the time, this program, and a number that it counts.
pub fn stamp(host: &impl Host) -> EventName {
    loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        if let Some(stamp) = EventName::new(host.now(), process::id(), number) {
            return stamp;
        }
        // The number has no more digits. The time is another one by now.
        NEXT.store(0, Ordering::Relaxed);
    }
}

/// What the file of a session says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    Known(Purging),
    /// It is damaged, or no file. A purge of its session replaces it.
    Damaged,
    /// A newer version wrote it. It stays as it is, and nothing is purged beside it.
    Newer,
}

impl Note {
    /// What an earlier deletion left to do, for one that writes the file now. The error is the path of a file that may not be
    /// replaced. Of a damaged one nothing is known.
    pub fn earlier(
        note: Option<Note>,
        layout: &Layout,
        session: &SessionId,
    ) -> Result<Option<Purging>, String> {
        match note {
            Some(Note::Known(purging)) => Ok(Some(purging)),
            Some(Note::Damaged) | None => Ok(None),
            Some(Note::Newer) => Err(path(layout, session)),
        }
    }
}

/// All of them.
#[derive(Debug, Default)]
pub struct Notes {
    pub known: Vec<(SessionId, Purging)>,
    /// The paths of those that this version cannot read.
    pub unreadable: Vec<String>,
}

impl Notes {
    /// The remotes that are named in them, each once and in the order of their names, with how many deletions wait there.
    pub fn remotes(&self) -> Vec<(RemoteName, usize)> {
        let mut remotes: BTreeMap<&str, (RemoteName, usize)> = BTreeMap::new();
        for one in self.known.iter().flat_map(|(_, note)| note.remotes()) {
            let (_, count) = remotes
                .entry(one.remote.as_str())
                .or_insert_with(|| (one.remote.clone(), 0));
            *count += 1;
        }
        remotes.into_values().collect()
    }

    /// How many purges are not known to be finished in this clone.
    pub fn here(&self) -> usize {
        let here = self.known.iter();
        let here = here.filter(|(_, note)| note.is_open_here());
        here.count()
    }

    /// A sentence for each deletion that waits and that this version cannot read.
    pub fn unreadable(&self, program: &str) -> impl Iterator<Item = String> {
        self.unreadable.iter().map(move |path| {
            format!(
                "a deletion is waiting that cannot be read: {path:?} is damaged, or a newer gitregister wrote it, and it stays as it is. Update gitregister if there is a newer one; otherwise purge the session again with '{program} purge <session>', which writes the file anew."
            )
        })
    }

    /// How many are not finished on every remote. What cannot be read counts here, because a sync does nothing for it.
    pub fn elsewhere(&self) -> usize {
        let known = self.known.iter();
        let elsewhere = known.filter(|(_, note)| !note.remotes().is_empty());
        elsewhere.count() + self.unreadable.len()
    }
}

fn directory(layout: &Layout) -> String {
    format!("{}/state/purging", layout.register())
}

/// The path of the file of a session.
pub fn path(layout: &Layout, session: &SessionId) -> String {
    format!("{}/{}", directory(layout), session.as_str())
}

/// Reads all of them.
pub fn all(host: &mut impl Host, layout: &Layout) -> Result<Notes, HostError> {
    let directory = directory(layout);
    let Some(listing) = list(host, &directory)? else {
        return Ok(Notes::default());
    };
    let mut notes = Notes::default();
    for entry in listing.entries {
        let session = SessionId::new(&entry.name);
        let session = session.filter(|_| entry.kind == EntryKind::File);
        let note = match &session {
            Some(session) => read(host, layout, session)?,
            None => Some(Note::Damaged),
        };
        match (note, session) {
            (Some(Note::Known(purging)), Some(session)) => notes.known.push((session, purging)),
            // It was finished meanwhile.
            (None, _) => {}
            _ => notes.unreadable.push(format!("{directory}/{}", entry.name)),
        }
    }
    Ok(notes)
}

/// Reads the one of a session, if there is one.
pub fn read(
    host: &mut impl Host,
    layout: &Layout,
    session: &SessionId,
) -> Result<Option<Note>, HostError> {
    let path = path(layout, session);
    match there(host.metadata(&path))? {
        None => return Ok(None),
        Some(found) if found.kind != EntryKind::File => return Ok(Some(Note::Damaged)),
        Some(_) => {}
    }
    let bytes = match there(host.read_file(&path, MOST_READ)) {
        Ok(None) => return Ok(None),
        Ok(Some(bytes)) => bytes,
        Err(HostError::FileTooLarge { .. }) => return Ok(Some(Note::Damaged)),
        Err(error) => return Err(error),
    };
    Ok(Some(match Purging::parse(&bytes) {
        // One that names another session was put there by nobody of ours.
        Ok(Parsed::Known(purging)) => match purging.session() {
            Some(of) if of.id() != session => Note::Damaged,
            _ => Note::Known(purging),
        },
        Ok(Parsed::Newer) => Note::Newer,
        Err(_) => Note::Damaged,
    }))
}

/// Writes the one of a session, or removes it when nothing is left to do. The caller has the lock of the store.
pub fn write(
    host: &mut impl Host,
    layout: &Layout,
    session: &SessionId,
    purging: &Purging,
    program: &str,
) -> Result<(), String> {
    let path = path(layout, session);
    let written = match purging.encode().map_err(|error| error.to_string())? {
        Some(bytes) => host.write_file_atomic(&path, &bytes),
        None => there(host.remove_file(&path)).map(|_| ()),
    };
    written.map_err(|error| advice::of_host(&error, program))
}

/// What a look at a remote rests on. When any of it is something else once the look is over, the look says nothing any more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    /// The stamp that the remote had in the file before.
    pub noted: Option<EventName>,
    /// What the store has as the ledger of the remote when nobody but this run has looked there meanwhile.
    pub copy: Option<CommitId>,
}

/// The stamp of a remote in the file of a session, or none when nothing waits there.
pub fn noted(
    host: &mut impl Host,
    layout: &Layout,
    session: &SessionId,
    remote: &RemoteName,
) -> Result<Option<EventName>, HostError> {
    Ok(match read(host, layout, session)? {
        Some(Note::Known(purging)) => purging.at_remote(remote).and_then(|one| one.noted),
        Some(Note::Damaged | Note::Newer) | None => None,
    })
}

/// Notes how a try at a remote ended. Another command can have changed the file since, so it is read again, with the lock. A
/// remote leaves it only when what the look rests on still holds: false says that it has to be looked at again. The error is
/// that this could not be noted: the remote is then tried again, which does no harm.
pub fn settle<M: Machine>(
    machine: &mut M,
    layout: &Layout,
    session: &SessionId,
    remote: &RemoteName,
    ending: Ending,
    look: &Look,
    program: &str,
) -> Result<bool, String> {
    let lock = take_lock(machine, layout, program)?;
    let settled = settle_locked(
        machine,
        layout,
        session,
        remote,
        ending,
        look,
        (lock, program),
    );
    let _ = machine.unlock(&layout.lock());
    settled
}

fn settle_locked<M: Machine>(
    machine: &mut M,
    layout: &Layout,
    session: &SessionId,
    remote: &RemoteName,
    ending: Ending,
    look: &Look,
    (lock, program): (register_host::Locked, &str),
) -> Result<bool, String> {
    let note = read(machine, layout, session);
    let mut purging = match note.map_err(|error| advice::of_host(&error, program))? {
        Some(Note::Known(purging)) => purging,
        // Nothing waits in it that this version could take out.
        Some(Note::Damaged | Note::Newer) | None => return Ok(true),
    };
    if ending.is_over() {
        let copy = open(machine, layout).remote_ledger(remote);
        let copy = copy.map_err(|error| advice::of_store(&error, program))?;
        let entry = purging.at_remote(remote);
        // Another command that took it out has looked for itself.
        if entry.is_some_and(|one| one.noted != look.noted || copy != look.copy) {
            return Ok(false);
        }
    }
    let before = purging.clone();
    purging.end(remote, ending);
    if purging.kind() == Kind::Scrub
        && purging != before
        && (purging.is_open_here() || purging.remotes().is_empty() && !purging.held().is_empty())
    {
        // The last remote stays in the file until the held transcripts and the objects are gone too.
        if !before.is_open_here()
            && let Some(key) = before.session().cloned()
        {
            let opened =
                Purging::scrub(&key, before.at(), vec![], Some(before), Default::default())
                    .ok_or("A purge has taken over the scrub.")?;
            write(machine, layout, session, &opened, program)?;
        }
        super::scrubbing::finish(machine, layout, &mut purging, lock, program)?;
    } else if purging != before {
        write(machine, layout, session, &purging, program)?;
    }
    Ok(true)
}
