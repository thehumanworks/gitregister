//! Finding out where refs point.

use std::collections::BTreeMap;

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionId};
use register_core::plan::TempRef;
use register_kernel::names::{
    LEDGER_REF, is_remote_name, parse_session_ref, remote_ledger_ref, remote_session_ref,
};

use super::{Damage, ObjectKind, Store, StoreError, failed};
use crate::{Host, Output};

const OPERATION: &str = "for-each-ref";

/// The file that says what the store has checked out, as Git calls it.
pub(super) const HEAD: &str = "HEAD";

/// The most that is read of it.
const HEAD_BYTES: u64 = 4096;

const NAME_AND_ID: &str = "--format=%(refname) %(objectname)";

/// How many names go into one command. The operating system limits the length of a command line.
const NAMES: usize = 500;

/// Where the temporary refs are. No reader asks for one, so a broken one harms none, but it ends every `git gc`.
pub(super) const TEMP_REFS: &str = "refs/register/tmp";

/// Where the refs of the sessions are.
const SESSION_REFS: &str = "refs/register/sessions";

/// Where the refs that keep the ledgers and the sessions of remotes are.
pub(super) const REMOTE_REFS: &str = "refs/register/remotes";

/// Where all refs of the register are.
pub(super) const REFS: &str = "refs/register";

/// Where every ref is, whoever made it.
pub(super) const ALL_REFS: &str = "refs";

/// Where the refs are that this version makes.
pub(super) const OF_REGISTER: [&str; 4] = [LEDGER_REF, SESSION_REFS, REMOTE_REFS, TEMP_REFS];

/// What Git listed.
#[derive(Default)]
pub(super) struct Found {
    /// Refs by name, with their object IDs. Their names are text, and need not be the register's.
    pub(super) refs: BTreeMap<String, CommitId>,
    /// The refs where the temporary ones are whose names this version does not make. They are not among `refs`.
    pub(super) strange: Vec<(Vec<u8>, CommitId)>,
    /// The refs elsewhere whose names are no text. They are not among `refs` either.
    pub(super) not_utf8: Vec<(Vec<u8>, CommitId)>,
    /// The temporary refs of this version that hold no object ID.
    pub(super) broken_temporary: Vec<TempRef>,
}

impl Found {
    /// Takes in a line, and gives none if it is not a name and an ID. Each name is judged by itself, because anybody who
    /// has access to the store can make a ref with any bytes that Git allows.
    fn add(&mut self, line: &[u8]) -> Option<()> {
        let (name, id) = read_ref(line)?;
        let below = name.strip_prefix(TEMP_REFS.as_bytes());
        let is_temporary = below.is_some_and(|below| below.starts_with(b"/"));
        match std::str::from_utf8(name) {
            Ok(name) if !is_temporary || TempRef::parse(name).is_some() => {
                self.refs.insert(name.to_string(), id);
            }
            _ if is_temporary => self.strange.push((name.to_vec(), id)),
            _ => self.not_utf8.push((name.to_vec(), id)),
        }
        Some(())
    }

    pub(super) fn add_all(&mut self, output: &Output) -> Result<(), StoreError> {
        lines(output).try_for_each(|line| {
            self.add(line).ok_or(StoreError::Unexpected {
                operation: OPERATION,
            })
        })?;
        self.broken_temporary
            .extend(warned(output).filter_map(temporary));
        Ok(())
    }
}

/// The temporary ref of this version that has this name.
pub(super) fn temporary(name: &[u8]) -> Option<TempRef> {
    TempRef::parse(std::str::from_utf8(name).ok()?)
}

/// The lines that Git printed.
pub(super) fn lines(output: &Output) -> impl Iterator<Item = &[u8]> {
    let lines = output.stdout.split_inclusive(|byte| *byte == b'\n');
    lines.map(|line| line.strip_suffix(b"\n").unwrap_or(line))
}

/// The name and the object ID in a line. No name has a space.
pub(super) fn read_ref(line: &[u8]) -> Option<(&[u8], CommitId)> {
    let space = line.iter().position(|byte| *byte == b' ')?;
    let (name, id) = (line.get(..space)?, line.get(space + 1..)?);
    Some((name, CommitId::new(std::str::from_utf8(id).ok()?)?))
}

/// The names of the refs that Git left out, because they hold no object ID or have a name that it does not take for one. It
/// warns about each.
pub(super) fn warned(output: &Output) -> impl Iterator<Item = &[u8]> {
    let warnings = output.stderr.split(|byte| *byte == b'\n');
    warnings.filter_map(name_in_warning)
}

/// The name that a warning about a ref ends with. It can have a space, which makes it one that Git does not take.
fn name_in_warning(line: &[u8]) -> Option<&[u8]> {
    let start = line.windows(6).position(|part| part == b" refs/")?;
    line.get(start.checked_add(1)?..)
}

/// Whether Git cannot have a ref with this name beside every ref that this version writes.
pub(super) fn is_in_the_way(name: &[u8]) -> bool {
    let name = String::from_utf8_lossy(name);
    if [REFS, TEMP_REFS, REMOTE_REFS].contains(&&*name) {
        return true;
    }
    let below = |start: &str| name.strip_prefix(start)?.strip_prefix('/');
    let Some(of_remote) = below(REMOTE_REFS) else {
        return below(REFS).is_some_and(is_beside_ours);
    };
    // What is kept of a remote has the same names below that of the remote.
    match of_remote.split_once('/') {
        Some((remote, below)) => is_remote_name(remote) && is_beside_ours(below),
        None => is_remote_name(of_remote),
    }
}

/// The same for the ledger and the sessions of one place, by the rest of the name.
fn is_beside_ours(below: &str) -> bool {
    let Some(session) = below.strip_prefix("sessions/") else {
        return below == "sessions" || below.starts_with("ledger/");
    };
    // `<ss>/<session id>`
    match session.match_indices('/').nth(1) {
        Some((end, _)) => {
            let own = session.get(..end).unwrap_or_default();
            parse_session_ref(&format!("{SESSION_REFS}/{own}")).is_some()
        }
        None => {
            let is_hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
            session.len() == 2 && session.bytes().all(is_hex)
        }
    }
}

impl<H: Host> Store<'_, H> {
    /// The commit that a ref points to, or none when there is no such ref.
    pub(super) fn resolve(&mut self, name: &str) -> Result<Option<CommitId>, StoreError> {
        let format = "--format=%(objectname) %(objecttype)";
        let output = self.git(&[OPERATION, format, &exactly(name)], b"")?;
        if output.status != 0 {
            // Without the kind Git does not need the object, and says which one it is.
            let id = self.find(&[name])?.refs.remove(name);
            return Err(match id {
                Some(id) => damaged(name, Some(id.as_str()), Damage::Missing),
                None => failed(OPERATION, output.status),
            });
        }
        if output.stdout.is_empty() {
            return check_absent(name, &output).map(|()| None);
        }
        let unexpected = StoreError::Unexpected {
            operation: OPERATION,
        };
        let text = std::str::from_utf8(&output.stdout).ok();
        let line = text.and_then(|text| text.strip_suffix('\n')?.split_once(' '));
        let parsed =
            line.and_then(|(id, kind)| Some((CommitId::new(id)?, ObjectKind::parse(kind)?)));
        match parsed {
            Some((id, ObjectKind::Commit)) => Ok(Some(id)),
            Some((id, found)) => {
                let expected = ObjectKind::Commit;
                let damage = Damage::Kind { found, expected };
                Err(damaged(name, Some(id.as_str()), damage))
            }
            None => Err(unexpected),
        }
    }

    /// The commit that the store keeps as the ledger of a remote, or none when nothing was accepted from it. Whether the store
    /// still has that commit was not looked at ([`Store::has_commit`]).
    pub fn remote_ledger(&mut self, remote: &RemoteName) -> Result<Option<CommitId>, StoreError> {
        // Every name of a remote gives one.
        let Some(name) = remote_ledger_ref(remote.as_str()) else {
            return Ok(None);
        };
        Ok(self.find(&[&name])?.refs.remove(&name))
    }

    /// The local value of this remote's session ref. A reader takes this before looking at the remote and compares
    /// again in the hold. As with `remote_ledger`, reading the name does not establish that the commit is whole.
    pub fn remote_session(
        &mut self,
        remote: &RemoteName,
        session: &SessionId,
    ) -> Result<Option<CommitId>, StoreError> {
        let Some(name) = remote_session_ref(remote.as_str(), session.as_str()) else {
            return Ok(None);
        };
        Ok(self.find(&[&name])?.refs.remove(&name))
    }

    /// Where the refs of all sessions point, read at once. A ref that holds no object ID is not there, and what the ID
    /// names was not looked at.
    pub fn session_refs(&mut self) -> Result<BTreeMap<SessionId, CommitId>, StoreError> {
        Ok(self.sessions_and_broken()?.0)
    }

    /// The same, and the sessions that have a ref without an object ID.
    pub(super) fn sessions_and_broken(
        &mut self,
    ) -> Result<(BTreeMap<SessionId, CommitId>, Vec<SessionId>), StoreError> {
        let of = |name: &[u8]| {
            let name = std::str::from_utf8(name).ok()?;
            SessionId::new(parse_session_ref(name)?)
        };
        let output = self.find_some(&[SESSION_REFS])?;
        let mut found = Found::default();
        found.add_all(&output)?;
        let sessions: BTreeMap<SessionId, CommitId> = found
            .refs
            .into_iter()
            .filter_map(|(name, id)| Some((of(name.as_bytes())?, id)))
            .collect();
        let named = warned(&output).filter_map(of);
        let broken = named.filter(|session| !sessions.contains_key(session));
        let broken = broken.collect();
        Ok((sessions, broken))
    }

    /// What every ref of the store names, whoever made it, and its `HEAD`. None when one of them holds no object ID.
    pub(super) fn everything_named(&mut self) -> Result<Option<Vec<CommitId>>, StoreError> {
        let (ids, is_broken) = self.named()?;
        Ok((!is_broken).then_some(ids))
    }

    /// What those name that hold an object ID, and whether one of them holds none.
    pub(super) fn named(&mut self) -> Result<(Vec<CommitId>, bool), StoreError> {
        let output = self.find_some(&[ALL_REFS])?;
        let is_broken = warned(&output).next().is_some();
        let ids = lines(&output).map(|line| Some(read_ref(line)?.1));
        let ids: Option<Vec<CommitId>> = ids.collect();
        let mut ids = ids.ok_or(StoreError::Unexpected {
            operation: OPERATION,
        })?;
        let head = self.host.read_file(&self.path(HEAD), HEAD_BYTES)?;
        let head = std::str::from_utf8(&head).unwrap_or_default().trim_end();
        // The name of a ref, which was among the others when it is there.
        let is_name = head
            .strip_prefix("ref:")
            .is_some_and(|name| name.trim_start().starts_with("refs/"));
        match CommitId::new(head) {
            Some(id) => ids.push(id),
            None if is_name => {}
            None => return Ok((ids, true)),
        }
        Ok((ids, is_broken))
    }

    /// What the ledger and the sessions name. None when one of these refs holds no object ID, or the ledger leads to none.
    pub(super) fn register_names(&mut self) -> Result<Option<Vec<CommitId>>, StoreError> {
        let ledger = match self.ledger_head() {
            Ok(ledger) => ledger,
            Err(StoreError::Damaged { .. }) => return Ok(None),
            Err(error) => return Err(error),
        };
        let (sessions, broken) = self.sessions_and_broken()?;
        let named = ledger.into_iter().chain(sessions.into_values());
        Ok(broken.is_empty().then(|| named.collect()))
    }

    /// The refs that have one of these names or are below one of them. A strange name among them is no error.
    pub(super) fn find(&mut self, names: &[&str]) -> Result<Found, StoreError> {
        let mut found = Found::default();
        for names in names.chunks(NAMES) {
            let output = self.find_some(names)?;
            found.add_all(&output)?;
            if output.stderr.is_empty() {
                continue;
            }
            // Git complains about some ref. It matters only when it is one of these.
            for name in names.iter().filter(|name| !found.refs.contains_key(**name)) {
                if ![TEMP_REFS, SESSION_REFS, REMOTE_REFS, ALL_REFS].contains(name) {
                    let alone = self.find_some(&[&exactly(name)])?;
                    check_absent(name, &alone)?;
                }
            }
        }
        Ok(found)
    }

    pub(super) fn find_some(&mut self, names: &[&str]) -> Result<Output, StoreError> {
        let output = self.git(&[&[OPERATION, NAME_AND_ID], names].concat(), b"")?;
        match output.status {
            0 => Ok(output),
            status => Err(failed(OPERATION, status)),
        }
    }
}

/// The pattern for `for-each-ref` that matches the ref with this name alone. The name itself also matches every ref below
/// it. No name of the register has a character that means something in a pattern.
fn exactly(name: &str) -> String {
    let mut pattern = name.to_string();
    if let Some(last) = pattern.pop() {
        pattern.extend(['[', last, ']']);
    }
    pattern
}

/// Refuses a ref that is there and holds no object ID. Git leaves such a ref out and only warns, and a damaged ledger
/// must not look like none. Git also warns about others whose names begin in the same way.
fn check_absent(name: &str, alone: &Output) -> Result<(), StoreError> {
    let is_of_another =
        |line: &[u8]| name_in_warning(line).is_some_and(|named| named != name.as_bytes());
    let mut lines = alone.stderr.split(|byte| *byte == b'\n');
    if alone.stdout.is_empty() && !lines.all(|line| line.is_empty() || is_of_another(line)) {
        return Err(damaged(name, None, Damage::Unreadable));
    }
    Ok(())
}

pub(super) fn damaged(name: &str, id: Option<&str>, damage: Damage) -> StoreError {
    StoreError::Damaged {
        name: name.to_string(),
        id: id.map(str::to_string),
        damage,
    }
}
