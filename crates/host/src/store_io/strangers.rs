//! Which refs of the store are gitregister's, and which are of somebody else (ARCHITECTURE section 5.6).

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId};
use register_core::plan::TempRef;
use register_kernel::names::{LEDGER_REF, parse_session_ref};

use super::refs::{
    ALL_REFS, Found, HEAD, REFS, TEMP_REFS, is_in_the_way, lines, read_ref, temporary, warned,
};
use super::remotes::{OfRemote, place_of_remote};
use super::unreached::entries_of;
use super::{Store, StoreError};
use crate::{EntryKind, Host, MAX_OUTPUT_BYTES};

/// The most that is read of the file of a ref.
const REF_BYTES: u64 = 4096;

/// What a ref that is not the register's holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holds {
    /// The name of an object. Whether the store has that was not looked at.
    Object(CommitId),
    /// The name of a ref that is not there.
    Nowhere,
    /// Nothing that Git can read. It lists no such ref, and every `git gc` ends with an error beside it.
    Nothing,
    /// The same, because the ref has a name that Git does not take for one.
    BadName,
}

/// A ref of the store that gitregister neither reads nor deletes (DECISIONS D101).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stranger {
    /// Git allows any bytes but a few in it.
    pub name: Vec<u8>,
    pub holds: Holds,
    /// Whether Git cannot have it beside every ref that this version writes.
    pub is_in_the_way: bool,
    /// Whether it is among the temporary refs, where only a newer version or a person can have made it.
    pub is_temporary: bool,
    /// Whether it is one that keeps something of a remote, which this version makes and reads.
    pub is_copy: bool,
    /// Whether it has a file of its own. Git keeps others in the file `packed-refs`.
    pub has_file: bool,
}

/// Where the refs of the register point, read at once. What they name was not looked at.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Overview {
    pub ledger: Option<CommitId>,
    pub sessions: BTreeMap<SessionId, CommitId>,
    /// What is kept of each remote, by its name.
    pub remotes: BTreeMap<String, OfRemote>,
    /// The temporary refs of sessions: those of writers that were killed, or that are at work where there are no locks.
    pub drafts: Vec<(SessionId, CommitId)>,
}

impl Overview {
    /// Takes in a ref. False when it is none that this version makes.
    fn add(&mut self, name: &str, commit: &CommitId) -> bool {
        if name == LEDGER_REF {
            self.ledger = Some(commit.clone());
        } else if let Some(session) = parse_session_ref(name).and_then(SessionId::new) {
            self.sessions.insert(session, commit.clone());
        } else if let Some(place) = TempRef::parse(name) {
            let session = place.session().cloned();
            self.drafts
                .extend(session.map(|session| (session, commit.clone())));
        } else if let Some((remote, session)) = place_of_remote(name) {
            let of_remote = self.remotes.entry(remote.to_string()).or_default();
            match session {
                Some(session) => {
                    of_remote.sessions.insert(session, commit.clone());
                }
                None => of_remote.ledger = Some(commit.clone()),
            }
        } else {
            return false;
        }
        true
    }

    /// The commits of a session that temporary refs name.
    pub fn drafts_of(&self, session: &SessionId) -> impl Iterator<Item = CommitId> {
        let drafts = self.drafts.iter().filter(move |(of, _)| of == session);
        drafts.map(|(_, commit)| commit.clone())
    }

    /// The commits that hold content of a session, each with its session.
    pub fn of_sessions(&self) -> impl Iterator<Item = (&SessionId, &CommitId)> {
        let kept = self.remotes.values().flat_map(|kept| &kept.sessions);
        let drafts = self
            .drafts
            .iter()
            .map(|(session, commit)| (session, commit));
        self.sessions.iter().chain(kept).chain(drafts)
    }
}

impl Found {
    /// The names of the refs that this version neither reads nor deletes, with what they name, and the objects that the
    /// others name.
    pub(super) fn strangers(self) -> (Vec<(Vec<u8>, CommitId)>, Vec<CommitId>) {
        let (mut strangers, mut ours) = (Vec::new(), Vec::new());
        let mut known = Overview::default();
        for (name, id) in self.refs {
            match known.add(&name, &id) {
                true => ours.push(id),
                false => strangers.push((name.into_bytes(), id)),
            }
        }
        strangers.extend(self.strange.into_iter().chain(self.not_utf8));
        (strangers, ours)
    }
}

impl<H: Host> Store<'_, H> {
    /// Where every ref of the register points.
    pub fn overview(&mut self) -> Result<Overview, StoreError> {
        let mut overview = Overview::default();
        for (name, commit) in self.find(&super::refs::OF_REGISTER)?.refs {
            overview.add(&name, &commit);
        }
        Ok(overview)
    }

    /// Every ref of the store that is not the register's, those that keep something of a remote, and its `HEAD` when that names an
    /// object by itself. Not the ledger and the sessions, of which more is said ([`Store::heads`]), nor what a killed writer left
    /// ([`Store::tidy`]). One that leads nowhere is given only when it is in the way: everybody else passes over it.
    pub fn strangers(&mut self) -> Result<Vec<Stranger>, StoreError> {
        let output = self.find_some(&[ALL_REFS])?;
        let mut known = Overview::default();
        let mut found = BTreeMap::new();
        let mut listed = Vec::new();
        for line in lines(&output) {
            let (name, id) = read_ref(line).ok_or(StoreError::Unexpected {
                operation: "for-each-ref",
            })?;
            listed.push(name);
            let is_ours = |name| place_of_remote(name).is_none() && known.add(name, &id);
            if !std::str::from_utf8(name).is_ok_and(is_ours) {
                found.insert(name.to_vec(), Holds::Object(id));
            }
        }
        for name in warned(&output) {
            let is_told_of = |name: &str| name == LEDGER_REF || parse_session_ref(name).is_some();
            listed.push(name);
            if temporary(name).is_none() && !std::str::from_utf8(name).is_ok_and(is_told_of) {
                // Git has two warnings, one for each.
                let holds = match self.is_name(name)? {
                    true => Holds::Nothing,
                    false => Holds::BadName,
                };
                found.insert(name.to_vec(), holds);
            }
        }
        // Git says nothing at all of these.
        for name in self.symbolic_in_the_way()? {
            if !listed.contains(&name.as_bytes()) {
                found.insert(name.into_bytes(), Holds::Nowhere);
            }
        }
        let head = self.host.read_file(&self.path(HEAD), REF_BYTES)?;
        let head = std::str::from_utf8(&head).ok();
        if let Some(id) = head.and_then(|head| CommitId::new(head.trim_end())) {
            found.insert(HEAD.into(), Holds::Object(id));
        }
        let mut strangers = Vec::new();
        for (name, holds) in found {
            strangers.push(Stranger {
                is_in_the_way: is_in_the_way(&name),
                is_temporary: name
                    .strip_prefix(TEMP_REFS.as_bytes())
                    .is_some_and(|below| below.starts_with(b"/")),
                is_copy: std::str::from_utf8(&name)
                    .is_ok_and(|name| place_of_remote(name).is_some()),
                has_file: self.has_file(&name)?,
                name,
                holds,
            });
        }
        Ok(strangers)
    }

    /// Whether Git takes this for the name of a ref.
    fn is_name(&mut self, name: &[u8]) -> Result<bool, StoreError> {
        // It cannot be given to Git as it is when it is no text, and then only the bytes that are text can be wrong.
        let name = String::from_utf8_lossy(name);
        Ok(self.git(&["check-ref-format", &name], b"")?.status == 0)
    }

    /// Whether a ref has a file. Nobody can ask for one whose name is no text, so such a ref has one when it is not in `packed-refs`.
    fn has_file(&mut self, name: &[u8]) -> Result<bool, StoreError> {
        let Ok(name) = std::str::from_utf8(name) else {
            let packed = match self
                .host
                .read_file(&self.path("packed-refs"), MAX_OUTPUT_BYTES)
            {
                Err(error) if error.is_not_found() => return Ok(true),
                packed => packed?,
            };
            // `<id> <name>`
            let mut lines = packed.split(|byte| *byte == b'\n');
            return Ok(!lines.any(|line| line.splitn(2, |byte| *byte == b' ').nth(1) == Some(name)));
        };
        match self.host.metadata(&self.path(name)) {
            Ok(found) => Ok(found.kind != EntryKind::Dir),
            Err(error) if error.is_not_found() => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// The refs of the register's own place that have a file, a name in the way, and hold the name of another ref.
    fn symbolic_in_the_way(&mut self) -> Result<Vec<String>, StoreError> {
        let mut directories = Vec::new();
        let mut names = Vec::new();
        match self.has_file(REFS.as_bytes())? {
            true => names.push(REFS.to_string()),
            false => directories.push(REFS.to_string()),
        }
        while let Some(directory) = directories.pop() {
            for entry in entries_of(self.host.list_dir(&self.path(&directory)))? {
                let name = format!("{directory}/{}", entry.name);
                match entry.kind {
                    EntryKind::Dir => directories.push(name),
                    // Such a file is a lock.
                    EntryKind::File if !name.ends_with(".lock") => names.push(name),
                    _ => {}
                }
            }
        }
        names.retain(|name| {
            is_in_the_way(name.as_bytes())
                && self
                    .host
                    .read_file(&self.path(name), REF_BYTES)
                    .is_ok_and(|content| content.starts_with(b"ref:"))
        });
        Ok(names)
    }
}
