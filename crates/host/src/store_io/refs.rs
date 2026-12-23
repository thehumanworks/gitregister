//! Finding out where refs point.

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId};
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

/// Refs by name, with their object IDs.
pub(super) type Found = BTreeMap<String, CommitId>;

impl<H: Host> Store<'_, H> {
    /// The commit that a ref points to, or none when there is no such ref.
    pub(super) fn resolve(&mut self, name: &str) -> Result<Option<CommitId>, StoreError> {
        let format = "--format=%(objectname) %(objecttype)";
        let output = self.git(&[OPERATION, format, name], b"")?;
        if output.status != 0 {
            // Without the kind Git does not need the object, and says which one it is.
            let id = self.find(&[name])?.remove(name);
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
        let sessions = found.into_iter();
        Ok(sessions
            .filter_map(|(name, id)| Some((of(&name)?, id)))
            .collect())
    }

    /// The refs that have one of these names or are below one of them.
    pub(super) fn find(&mut self, names: &[&str]) -> Result<Found, StoreError> {
        let mut found = Found::new();
        for names in names.chunks(NAMES) {
            let output = self.find_some(names)?;
            let refs = std::str::from_utf8(&output.stdout).ok().and_then(|text| {
                let one = |line: &str| {
                    let (name, id) = line.split_once(' ')?;
                    Some((name.to_string(), CommitId::new(id)?))
                };
                text.lines().map(one).collect::<Option<Vec<_>>>()
            });
            found.extend(refs.ok_or(StoreError::Unexpected {
                operation: OPERATION,
            })?);
            if output.stderr.is_empty() {
                continue;
            }
            // Git complains about some ref. It matters only when it is one of these.
            for name in names.iter().filter(|name| !found.contains_key(**name)) {
                if ![TEMP_REFS, SESSION_REFS].contains(name) {
                    let alone = self.find_some(&[name])?;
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

/// Refuses a ref that is there and holds no object ID. Git leaves such a ref out and only warns, and a damaged ledger
/// must not look like none.
fn check_absent(name: &str, alone: &Output) -> Result<(), StoreError> {
    if alone.stdout.is_empty() && !alone.stderr.is_empty() {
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
