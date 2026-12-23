//! Finding out where refs point.

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId};
use register_core::plan::TempRef;
use register_kernel::names::parse_session_ref;

use super::{Damage, ObjectKind, Store, StoreError, failed};
use crate::{Host, Output};

const OPERATION: &str = "for-each-ref";
const NAME_AND_ID: &str = "--format=%(refname) %(objectname)";

/// How many names go into one command. The operating system limits the length of a command line.
const NAMES: usize = 500;

/// Where the temporary refs are. A broken one is harmless, because nothing reads it.
pub(super) const TEMP_REFS: &str = "refs/register/tmp";

/// Where the refs of the sessions are.
const SESSION_REFS: &str = "refs/register/sessions";

/// What Git listed.
#[derive(Default)]
pub(super) struct Found {
    /// Refs by name, with their object IDs. Their names are text, and need not be the register's.
    pub(super) refs: BTreeMap<String, CommitId>,
    /// The refs where the temporary ones are whose names this version does not make. They are not among `refs`.
    pub(super) strange: Vec<(Vec<u8>, CommitId)>,
}

impl Found {
    /// Takes in a line, and gives none if it is not a name and an ID. Each name is judged by itself, because anybody who
    /// has access to the store can make a ref with any bytes that Git allows.
    fn add(&mut self, line: &[u8]) -> Option<()> {
        let space = line.iter().position(|byte| *byte == b' ')?;
        let (name, id) = (line.get(..space)?, line.get(space + 1..)?);
        let id = CommitId::new(std::str::from_utf8(id).ok()?)?;
        let below = name.strip_prefix(TEMP_REFS.as_bytes());
        let is_temporary = below.is_some_and(|below| below.starts_with(b"/"));
        match std::str::from_utf8(name) {
            Ok(name) if !is_temporary || TempRef::parse(name).is_some() => {
                self.refs.insert(name.to_string(), id);
            }
            _ if is_temporary => self.strange.push((name.to_vec(), id)),
            _ => {}
        }
        Some(())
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

    /// Where the refs of all sessions point, read at once. A ref that holds no object ID is not there, and what the ID
    /// names was not looked at.
    pub fn session_refs(&mut self) -> Result<BTreeMap<SessionId, CommitId>, StoreError> {
        let found = self.find(&[SESSION_REFS])?;
        let of = |name: &str| SessionId::new(parse_session_ref(name)?);
        let sessions = found.refs.into_iter();
        Ok(sessions
            .filter_map(|(name, id)| Some((of(&name)?, id)))
            .collect())
    }

    /// The refs that have one of these names or are below one of them. A strange name among them is no error.
    pub(super) fn find(&mut self, names: &[&str]) -> Result<Found, StoreError> {
        let mut found = Found::default();
        for names in names.chunks(NAMES) {
            let output = self.find_some(names)?;
            for line in output.stdout.split_inclusive(|byte| *byte == b'\n') {
                let line = line.strip_suffix(b"\n").unwrap_or(line);
                found.add(line).ok_or(StoreError::Unexpected {
                    operation: OPERATION,
                })?;
            }
            if output.stderr.is_empty() {
                continue;
            }
            // Git complains about some ref. It matters only when it is one of these.
            for name in names.iter().filter(|name| !found.refs.contains_key(**name)) {
                if ![TEMP_REFS, SESSION_REFS].contains(name) {
                    let alone = self.find_some(&[&exactly(name)])?;
                    check_absent(name, &alone)?;
                }
            }
        }
        Ok(found)
    }

    fn find_some(&mut self, names: &[&str]) -> Result<Output, StoreError> {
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
/// must not look like none. Git also warns about others whose names begin in the same way, and names them last.
fn check_absent(name: &str, alone: &Output) -> Result<(), StoreError> {
    let is_of_another = |line: &[u8]| {
        let last = line.rsplit(|byte| *byte == b' ').next();
        last.is_some_and(|last| last.starts_with(b"refs/") && last != name.as_bytes())
    };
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
