//! Reading the ledger and its history to find everything that is wrong with them (ARCHITECTURE section 5.8). The other
//! readers stop at the first problem.

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId};
use register_core::ledger::{Content, MODE_FILE};
use register_core::verify::{Change, History, Lost, Structure};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::LEDGER_REF;

use super::ledger::NOT_READ;
use super::objects::{Object, unexpected};
use super::walk::{Entry, Visitor, Walk};
use super::{Damage, ObjectKind, Store, StoreError};
use crate::{Host, HostError};

pub(super) const REV_LIST: &str = "rev-list";
const DIFF_TREE: &str = "diff-tree";

/// Parents may be read from a file that Git keeps beside the commits. The check is about the commits themselves.
pub(super) const COMMITS_ONLY: [&str; 2] = ["-c", "core.commitGraph=false"];

/// How often the refs are read again when somebody wrote meanwhile.
const MAX_RESTARTS: usize = 3;

/// The most pairs of a commit and a parent that one command compares.
const PAIRS: usize = 50_000;

/// Where the refs of the store point, read so that they fit together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heads {
    /// The commit of the ledger, none when nothing was recorded, or why it cannot be read.
    pub ledger: Result<Option<CommitId>, Lost>,
    /// The commits of the sessions.
    pub sessions: BTreeMap<SessionId, CommitId>,
    /// Sessions whose ref holds no object ID.
    pub broken: Vec<SessionId>,
}

/// How an earlier commit stands to the head of the ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Earlier {
    /// It is the head or one of the commits before it.
    Ancestor,
    /// It is in the store, and not one of those.
    Elsewhere,
    /// The store does not have it.
    Absent,
}

/// What is wrong with an object, in the words of the reports.
pub(super) fn lost(damage: Damage) -> Lost {
    match damage {
        Damage::Unreadable => Lost::Ref,
        Damage::Missing => Lost::Missing,
        Damage::Kind { .. } => Lost::Kind,
    }
}

impl Visitor for Structure {
    fn enters(&mut self, directory: &Entry) -> bool {
        self.directory(&directory.path)
    }

    fn unchanged(&mut self, directory: &Entry) {
        // No rule joins a directory with anything.
        Structure::unchanged(self, &directory.path);
    }

    fn lost(&mut self, directory: &Entry, why: Lost) {
        let name = match directory.path.as_slice() {
            [] => LEDGER_REF.as_bytes(),
            path => path,
        };
        Structure::lost(self, name, why);
    }
}

impl<H: Host> Store<'_, H> {
    /// Where the refs point. A writer moves the ledger first, so a ledger that stood still while the sessions were read has
    /// the entries of all of them.
    pub fn heads(&mut self) -> Result<Heads, StoreError> {
        let mut ledger = self.ledger_or_damage()?;
        for _ in 0..MAX_RESTARTS {
            let (sessions, broken) = self.sessions_and_broken()?;
            let now = self.ledger_or_damage()?;
            let is_settled = now == ledger;
            ledger = now;
            if is_settled {
                return Ok(Heads {
                    ledger,
                    sessions,
                    broken,
                });
            }
        }
        // The ledger only grows, so one that is read after the sessions lacks none of their entries either.
        let (sessions, broken) = self.sessions_and_broken()?;
        let ledger = self.ledger_or_damage()?;
        Ok(Heads {
            ledger,
            sessions,
            broken,
        })
    }

    fn ledger_or_damage(&mut self) -> Result<Result<Option<CommitId>, Lost>, StoreError> {
        match self.ledger_head() {
            Ok(head) => Ok(Ok(head)),
            Err(StoreError::Damaged { damage, .. }) => Ok(Err(lost(damage))),
            Err(error) => Err(error),
        }
    }

    /// Everything that is wrong with the tree of the ledger, however large it is, or with what it gained since the commit
    /// `since`. The limit on one record stays.
    pub fn check_ledger(
        &mut self,
        head: &CommitId,
        since: Option<&CommitId>,
    ) -> Result<Structure, StoreError> {
        let commits: Vec<&CommitId> = [head].into_iter().chain(since).collect();
        let mut tops = self.tops(&commits)?.into_iter();
        let top = match tops.next() {
            Some(Ok(top)) => top,
            Some(Err(StoreError::Damaged { damage, .. })) => {
                return Ok(Structure::unreadable(LEDGER_REF, lost(damage)));
            }
            _ => return Ok(Structure::unreadable(LEDGER_REF, Lost::TooLarge)),
        };
        // Without the earlier tree everything is looked at.
        let before = tops.next().and_then(Result::ok);
        let (mut report, mut walk) = match before {
            Some(before) => (Structure::since(), Walk::since(before.tree.id, top.tree.id)),
            None => (Structure::new(), Walk::new([(0, top.tree.id)].into_iter())),
        };
        while let Some(files) = walk.next(self, &mut report)? {
            self.check_files(&files, &mut report)?;
            if report.problems().is_hopeless() {
                break;
            }
        }
        report.finish();
        Ok(report)
    }

    fn check_files(&mut self, files: &[Entry], report: &mut Structure) -> Result<(), StoreError> {
        let is_wanted = |file: &&Entry| !file.is_unchanged || report.unchanged(&file.path);
        let files: Vec<&Entry> = files.iter().filter(is_wanted).collect();
        let ids: Vec<String> = files.iter().map(|file| file.id.clone()).collect();
        let sizes = self.measure(&ids)?;
        let mut judge = |file: &Entry, content: Option<Content<'_>>| match file.is_unchanged {
            true => report.earlier(&file.path, file.mode, content),
            false => report.file(&file.path, file.mode, content),
        };
        let mut wanted: Vec<(&Entry, Object)> = Vec::new();
        let mut of_other_kind = Vec::new();
        for (file, object) in files.into_iter().zip(sizes) {
            match object {
                _ if file.mode != MODE_FILE => judge(file, Some(NOT_READ)),
                None => judge(file, None),
                Some(object) if object.kind != ObjectKind::Blob => {
                    of_other_kind.push(file);
                }
                Some(object) if object.size > MAX_CANONICAL_BYTES as u64 => {
                    judge(file, Some(NOT_READ));
                }
                Some(object) => wanted.push((file, object)),
            }
        }
        let (files, objects): (Vec<&Entry>, Vec<Object>) = wanted.into_iter().unzip();
        self.each(&objects, &mut |number, content| {
            if let Some(file) = files.get(number) {
                judge(file, content.map(Content::Bytes));
            }
        })?;
        for file in of_other_kind {
            Structure::lost(report, &file.path, Lost::Kind);
        }
        Ok(())
    }

    /// Whether the store has a commit with this ID.
    pub fn has_commit(&mut self, commit: &CommitId) -> Result<bool, StoreError> {
        let found = self.measure(&[commit.as_str().to_string()])?.pop();
        let is_commit = |object: Object| object.kind == ObjectKind::Commit;
        Ok(found.flatten().is_some_and(is_commit))
    }

    /// How `commit` stands to `head`, which is in the store.
    pub fn earlier(&mut self, commit: &CommitId, head: &CommitId) -> Result<Earlier, StoreError> {
        if !self.has_commit(commit)? {
            return Ok(Earlier::Absent);
        }
        // Prints a commit unless all that lead to `commit` lead to the head too.
        let without = format!("^{}", head.as_str());
        let ask = [REV_LIST, "--max-count=1", commit.as_str(), &without];
        let output = self.git(&[&COMMITS_ONLY[..], &ask].concat(), b"")?;
        // A history that is damaged gives no answer, and then all of it is looked at.
        Ok(match output.status == 0 && output.stdout.is_empty() {
            true => Earlier::Ancestor,
            false => Earlier::Elsewhere,
        })
    }

    /// Whether every commit from `since` (without it) to `head` has everything that each of its parents has.
    pub fn check_history(
        &mut self,
        head: &CommitId,
        since: Option<&CommitId>,
    ) -> Result<History, StoreError> {
        let mut report = History::new();
        let without = since.map(|since| format!("^{}", since.as_str()));
        let ask = [REV_LIST, "--parents", head.as_str()];
        let mut args = [&COMMITS_ONLY[..], &ask].concat();
        args.extend(without.as_deref());
        let output = self.git(&args, b"")?;
        let mut pairs = Vec::new();
        let mut first = Vec::new();
        // Git may have ended early, and what it printed before that is right.
        for line in output.stdout.split_inclusive(|byte| *byte == b'\n') {
            let ids = line.strip_suffix(b"\n").map(read_ids);
            let ids = match ids {
                Some(Some(ids)) => ids,
                None if output.status != 0 => break,
                _ => return Err(unexpected(REV_LIST)),
            };
            report.commit();
            let mut ids = ids.into_iter();
            let Some(commit) = ids.next() else {
                return Err(unexpected(REV_LIST));
            };
            let before = pairs.len();
            pairs.extend(ids.map(|parent| (commit.clone(), parent)));
            if pairs.len() == before {
                first.push(commit);
            }
        }
        if output.status != 0 {
            report.unreadable(LEDGER_REF, head);
        }
        self.check_first(&first, &mut report)?;
        self.compare(&pairs, &mut report)?;
        Ok(report)
    }

    /// Checks that commits for which Git names no parent have none. Git leaves them out when a file in the store says so
    /// (`shallow`, `info/grafts`), and then commits before them were not looked at.
    fn check_first(
        &mut self,
        commits: &[CommitId],
        report: &mut History,
    ) -> Result<(), StoreError> {
        let names: Vec<String> = commits.iter().map(|one| one.as_str().to_string()).collect();
        let found = self.measure(&names)?;
        let (commits, objects): (Vec<&CommitId>, Vec<Object>) = commits
            .iter()
            .zip(found)
            .filter_map(|(commit, object)| Some((commit, object?)))
            .unzip();
        self.each(&objects, &mut |number, content| {
            let mut lines = content
                .unwrap_or_default()
                .split(|byte| *byte == b'\n')
                .take_while(|line| !line.is_empty());
            if let Some(commit) = commits.get(number)
                && lines.any(|line| line.starts_with(b"parent "))
            {
                report.unreadable(LEDGER_REF, commit);
            }
        })
    }

    /// Compares each commit with a parent of it.
    fn compare(
        &mut self,
        pairs: &[(CommitId, CommitId)],
        report: &mut History,
    ) -> Result<(), StoreError> {
        // Additions are what a commit is for, and are not printed.
        let args = [
            DIFF_TREE,
            "--stdin",
            "--always",
            "-r",
            "-z",
            "--no-renames",
            "--name-status",
            "--diff-filter=a",
        ];
        let mut done = 0;
        let mut at_once = PAIRS;
        while let Some(rest) = pairs.get(done..).filter(|rest| !rest.is_empty()) {
            if report.problems().is_hopeless() {
                break;
            }
            let now = rest.get(..at_once).unwrap_or(rest);
            let mut input = String::new();
            for (commit, parent) in now {
                input.push_str(&format!("{} {}\n", commit.as_str(), parent.as_str()));
            }
            let output = match self.git(&args, input.as_bytes()) {
                Err(StoreError::Host(HostError::OutputTooLarge { .. })) if now.len() > 1 => {
                    at_once = now.len() / 2;
                    continue;
                }
                Err(StoreError::Host(HostError::OutputTooLarge { .. })) => {
                    report.unreadable(LEDGER_REF, &now[0].0);
                    done += 1;
                    continue;
                }
                output => output?,
            };
            let read = read_changes(&output.stdout, now, report).ok_or(unexpected(DIFF_TREE))?;
            done += read;
            if read < now.len() {
                // Git says nothing about the pair that it cannot compare, and ends there.
                if output.status == 0 {
                    return Err(unexpected(DIFF_TREE));
                }
                report.unreadable(LEDGER_REF, &now[read].0);
                done += 1;
            }
        }
        Ok(())
    }
}

/// The object IDs in a line.
pub(super) fn read_ids(line: &[u8]) -> Option<Vec<CommitId>> {
    let text = std::str::from_utf8(line).ok()?;
    text.split(' ').map(CommitId::new).collect()
}

/// Reads for each pair the commit and then, for each path, a letter and the path, each with a NUL after it. Gives how many
/// pairs were there.
fn read_changes(
    printed: &[u8],
    pairs: &[(CommitId, CommitId)],
    report: &mut History,
) -> Option<usize> {
    let mut parts = printed.split_inclusive(|byte| *byte == 0);
    let mut parts = std::iter::from_fn(|| parts.next()?.strip_suffix(b"\0"));
    let mut read = 0;
    let mut current: Option<&(CommitId, CommitId)> = None;
    while let Some(part) = parts.next() {
        let change = match part {
            b"A" => Change::Added,
            b"D" => Change::Removed,
            b"T" => Change::TypeChanged,
            [_] => Change::Changed,
            id => {
                let pair = pairs.get(read)?;
                if pair.0.as_str().as_bytes() != id {
                    return None;
                }
                current = Some(pair);
                read += 1;
                continue;
            }
        };
        let (commit, parent) = current?;
        report.step(commit, parent, parts.next()?, change);
    }
    Some(read)
}
