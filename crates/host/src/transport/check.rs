//! What is looked at here before a push, and after a fetch: whether the store has a commit whole by itself, and whether Git
//! can have a reason to fetch.

use std::slice::from_ref;

use register_core::ids::CommitId;
use register_core::sync::transport::{Change, RemoteRef};

use super::{Transport, TransportError, failed};
use crate::{Host, HostError, Limits, Object, ObjectKind, Repo, Store};

/// The keys of the configuration that only a partial clone has.
pub const PARTIAL: &str = r"^(extensions\.partialclone|remote\..*\.(promisor|partialclonefilter))$";

/// Whether the code repository is a partial clone: only such a one lacks objects that Git could fetch by itself.
pub fn is_partial_clone(host: &mut impl Host) -> Result<bool, HostError> {
    let output = host.git(Repo::Code, &["config", "--get-regexp", PARTIAL], b"")?;
    match output.status {
        0 => Ok(true),
        // There is no such key.
        1 => Ok(false),
        status => Err(failed("config", status)),
    }
}

/// How Git goes through commits, their trees and their files, and ends with an error at the first that is missing. A
/// commit-graph would answer for commits that are gone, so it is not asked.
const WALK: [&str; 5] = [
    "-c",
    "core.commitGraph=false",
    "rev-list",
    "--objects",
    "--quiet",
];

/// The options of `rev-list` for what came after `tip`.
fn after(tip: Option<&CommitId>) -> Vec<&str> {
    tip.map_or(Vec::new(), |tip| vec!["--not", tip.as_str()])
}

impl<H: Host> Transport<'_, H> {
    /// Checks what a push needs of the store: the commit that each ref is moved from, and all of each new one by itself. A
    /// ref that goes needs nothing.
    pub(super) fn check(&mut self, changes: &[Change]) -> Result<(), TransportError> {
        let written = || {
            let is_written = |change: &&Change| change.new_value().is_some();
            changes.iter().filter(is_written)
        };
        let old = written().filter_map(|change| Some((change.name(), change.expected()?)));
        let old: Vec<(&RemoteRef, &CommitId)> = old.collect();
        let new = written().filter_map(|change| Some((change.name(), change.new_value()?)));
        let new: Vec<(&RemoteRef, &CommitId)> = new.collect();
        let mut found = self.find(old.iter().chain(&new).map(|(_, id)| *id))?;
        let found_new = found.split_off(old.len());
        // An old value can be of any kind: the caller replaces whatever the remote has.
        if let Some(((name, expected), _)) = old.iter().zip(found).find(|(_, old)| old.is_none()) {
            return Err(TransportError::NotInStore {
                name: (*name).clone(),
                expected: (*expected).clone(),
            });
        }
        for ((name, id), found) in new.into_iter().zip(found_new) {
            let (name, id) = (name.clone(), id.clone());
            match found.map(|object| object.kind) {
                Some(ObjectKind::Commit) => {}
                Some(_) => return Err(TransportError::NotCommit { name, id }),
                None => {
                    return Err(TransportError::NotWhole {
                        name,
                        missing: Some(id.as_str().to_string()),
                        commit: id,
                    });
                }
            }
        }

        // A session has no history, so all of them are gone through at once. Each is looked at by itself only when
        // something is missing: that can be something that its old value leads to, which the remote has.
        let (ledger, sessions): (Vec<&Change>, Vec<&Change>) =
            written().partition(|change| change.name().is_ledger());
        let all: Vec<&CommitId> = sessions.iter().filter_map(|one| one.new_value()).collect();
        if !all.is_empty() && !self.has_all(&all, None)? {
            for change in sessions {
                self.check_new(change)?;
            }
        }
        for change in ledger {
            self.check_new(change)?;
            self.check_parent(change)?;
        }
        Ok(())
    }

    /// Checks that the store has all that is new with a change.
    fn check_new(&mut self, change: &Change) -> Result<(), TransportError> {
        let Some(new) = change.new_value() else {
            return Ok(());
        };
        let tip = change.expected();
        if self.has_all(&[new], tip)? {
            return Ok(());
        }
        let args = [
            &WALK[..],
            &["--missing=print", new.as_str()],
            &after(tip)[..],
        ]
        .concat();
        let listed = self.host.git(Repo::Store, &args, b"")?;
        let text = String::from_utf8_lossy(&listed.stdout);
        let missing = text.lines().find_map(|line| line.strip_prefix('?'));
        Err(TransportError::NotWhole {
            name: change.name().clone(),
            commit: new.clone(),
            missing: missing.map(str::to_string),
        })
    }

    /// Checks that the commit for the ledger has the expected one as a parent.
    fn check_parent(&mut self, change: &Change) -> Result<(), TransportError> {
        let (Some(new), Some(expected)) = (change.new_value(), change.expected()) else {
            return Ok(());
        };
        let args = ["rev-list", "--max-count=1", "--parents", new.as_str()];
        let output = self.host.git(Repo::Store, &args, b"")?;
        let line = output.stdout.trim_ascii_end();
        // The first is the commit itself. To push what the remote has already changes nothing.
        let mut ids = line.split(|byte| *byte == b' ');
        if output.status == 0 && ids.any(|id| id == expected.as_str().as_bytes()) {
            return Ok(());
        }
        let expected = expected.clone();
        Err(TransportError::NotAfter { expected })
    }

    /// Whether the store alone has the commit of a ref with its history, trees and files. Git goes through all of them, or
    /// through those that came after `tip`, which the store has. It would go through a file, a tree or a tag as well and
    /// end well, so the kind is asked first; the error is that it is no commit.
    pub(super) fn is_whole(
        &mut self,
        name: &RemoteRef,
        commit: &CommitId,
        tip: Option<&CommitId>,
    ) -> Result<bool, TransportError> {
        let found = self.find([commit])?.pop().flatten();
        match found.map(|object| object.kind) {
            None => Ok(false),
            Some(ObjectKind::Commit) => self.has_all(from_ref(&commit), tip),
            Some(_) => Err(TransportError::NotCommit {
                name: name.clone(),
                id: commit.clone(),
            }),
        }
    }

    /// What the store alone has under each of these IDs.
    fn find<'a>(
        &mut self,
        ids: impl IntoIterator<Item = &'a CommitId>,
    ) -> Result<Vec<Option<Object>>, TransportError> {
        let ids: Vec<&CommitId> = ids.into_iter().collect();
        let names: Vec<String> = ids.iter().map(|id| id.as_str().to_string()).collect();
        let found = Store::new(self.host, self.layout, Limits::default()).measure(&names)?;
        // Git takes an ID of the other object format for the start of a longer one, or takes only its start.
        let same = |(found, id): (Option<Object>, &CommitId)| {
            found.filter(|object| object.id == id.as_str())
        };
        Ok(found.into_iter().zip(ids).map(same).collect())
    }

    /// Whether the store alone has all that the commits lead to and `tip` does not.
    fn has_all(
        &mut self,
        commits: &[&CommitId],
        tip: Option<&CommitId>,
    ) -> Result<bool, TransportError> {
        let commits: Vec<&str> = commits.iter().map(|commit| commit.as_str()).collect();
        let args = [&WALK, &commits[..], &after(tip)].concat();
        Ok(self.host.git(Repo::Store, &args, b"")?.status == 0)
    }
}
