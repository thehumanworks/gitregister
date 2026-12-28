//! What the user's Git says of the signatures of published commits (ARCHITECTURE section 5.8).

use std::collections::{BTreeMap, BTreeSet};

use register_core::check::{History, RemoteLedger, Signature};
use register_core::ids::CommitId;
use register_core::sync::sign::has_signature;

use super::check::{COMMITS_ONLY, REV_LIST, read_ids};
use super::objects::{Object, unexpected};
use super::walk::COMMIT_BYTES;
use super::{ObjectKind, Store, StoreError};
use crate::code_commands::CHECK_SIGNATURE;
use crate::{Host, Repo};

/// How Git begins a line that says that it could not start a program. Its versions differ in both words.
const NOT_STARTED: [&[u8]; 4] = [
    b"error: cannot exec ",
    b"error: cannot run ",
    b"fatal: cannot exec ",
    b"fatal: cannot run ",
];

/// How Git begins to say that what stands in the place of a signature has the form of none. It ends with 128 then.
const NO_SIGNATURE: &[u8] = b"fatal: bad/incompatible signature ";

/// The published ledgers, each with all of its history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub ledgers: Vec<RemoteLedger>,
    /// The commits that an earlier check accepted. Git was not asked about them again, and they stand as accepted.
    pub accepted_earlier: BTreeSet<CommitId>,
}

/// What the text of a commit says.
struct Text {
    parents: Vec<CommitId>,
    has_signature: bool,
}

impl<H: Host> Store<'_, H> {
    /// What Git says of the signature of every commit in the history of each remote's ledger, by the keys and the trust of
    /// this user. `heads` is what [`Store::published_ledgers`] gives.
    ///
    /// The caller names in `accepted` the commits whose signatures an earlier check accepted, with those of all commits
    /// before them, and Git is not asked about these again. What was accepted can have become untrue with the user's keys,
    /// so a verdict for others is asked for with none. Nothing is read here but the store.
    ///
    /// One Git runs for each commit that has a signature.
    pub fn signatures(
        &mut self,
        heads: &BTreeMap<String, Option<CommitId>>,
        accepted: &BTreeSet<CommitId>,
    ) -> Result<Published, StoreError> {
        let accepted_earlier = self.reached(accepted)?;
        let mut known: BTreeMap<CommitId, Signature> = BTreeMap::new();
        let mut ledgers = Vec::new();
        for (remote, head) in heads {
            let commits = match head {
                Some(head) => self.whole_history(head, &accepted_earlier)?,
                None => None,
            };
            let history = match commits {
                None => History::NotRead,
                Some(commits) => {
                    let mut judged = Vec::with_capacity(commits.len());
                    for (commit, has_signature) in commits {
                        let signature = match known.get(&commit) {
                            _ if accepted_earlier.contains(&commit) => Signature::Accepted,
                            Some(signature) => *signature,
                            None if has_signature => self.signature(&commit)?,
                            None => Signature::NotSigned,
                        };
                        known.insert(commit.clone(), signature);
                        judged.push((commit, signature));
                    }
                    History::Whole(judged)
                }
            };
            ledgers.push(RemoteLedger {
                remote: remote.clone(),
                history,
            });
        }
        Ok(Published {
            ledgers,
            accepted_earlier,
        })
    }

    /// These commits and all before them. One that is gone counts for nothing, and neither do all when Git cannot list them.
    fn reached(&mut self, commits: &BTreeSet<CommitId>) -> Result<BTreeSet<CommitId>, StoreError> {
        let names: Vec<String> = commits.iter().map(|id| id.as_str().to_string()).collect();
        let found = self.measure(&names)?;
        let is_commit = |object: &Object| object.kind == ObjectKind::Commit;
        let there = names.iter().zip(found);
        let there = there.filter(|(_, object)| object.as_ref().is_some_and(is_commit));
        let there: Vec<&str> = there.map(|(name, _)| name.as_str()).collect();
        if there.is_empty() {
            return Ok(BTreeSet::new());
        }
        let args = [&COMMITS_ONLY[..], &[REV_LIST], &there].concat();
        let output = self.git(&args, b"")?;
        if output.status != 0 {
            return Ok(BTreeSet::new());
        }
        let lines = read_lines(&output.stdout).ok_or(unexpected(REV_LIST))?;
        Ok(lines.into_iter().flatten().collect())
    }

    /// Every commit of a history, newest first, and whether it has a signature. None when Git cannot list all of them, or
    /// leaves out a parent that a commit names, as it does when a file in the store says so (`shallow`, `info/grafts`). The
    /// text of a commit in `accepted` is not read again, and it counts as signed.
    fn whole_history(
        &mut self,
        head: &CommitId,
        accepted: &BTreeSet<CommitId>,
    ) -> Result<Option<Vec<(CommitId, bool)>>, StoreError> {
        let ask = [REV_LIST, "--parents", head.as_str()];
        let output = self.git(&[&COMMITS_ONLY[..], &ask].concat(), b"")?;
        if output.status != 0 {
            return Ok(None);
        }
        let lines = read_lines(&output.stdout).ok_or(unexpected(REV_LIST))?;
        let is_new = |line: &&Vec<CommitId>| line.first().is_some_and(|id| !accepted.contains(id));
        let new: Vec<&CommitId> = lines
            .iter()
            .filter(is_new)
            .flat_map(|line| line.first())
            .collect();
        let Some(texts) = self.texts(&new)? else {
            return Ok(None);
        };
        let mut commits = Vec::with_capacity(lines.len());
        for line in &lines {
            let Some((commit, parents)) = line.split_first() else {
                return Err(unexpected(REV_LIST));
            };
            let has_signature = match texts.get(commit) {
                Some(text) if text.parents.iter().any(|one| !parents.contains(one)) => {
                    return Ok(None);
                }
                Some(text) => text.has_signature,
                None => true,
            };
            commits.push((commit.clone(), has_signature));
        }
        Ok(Some(commits))
    }

    /// What the texts of commits say, or none when one of them cannot be read.
    fn texts(
        &mut self,
        commits: &[&CommitId],
    ) -> Result<Option<BTreeMap<CommitId, Text>>, StoreError> {
        let names: Vec<String> = commits.iter().map(|id| id.as_str().to_string()).collect();
        let is_read =
            |object: &Object| object.kind == ObjectKind::Commit && object.size <= COMMIT_BYTES;
        let objects = self.measure(&names)?.into_iter();
        let objects: Option<Vec<Object>> = objects.map(|one| one.filter(is_read)).collect();
        let Some(objects) = objects else {
            return Ok(None);
        };
        let mut texts = BTreeMap::new();
        self.each(&objects, &mut |number, content| {
            if let (Some(commit), Some(content)) = (commits.get(number), content) {
                texts.insert((*commit).clone(), read_text(commit, content));
            }
        })?;
        Ok((texts.len() == commits.len()).then_some(texts))
    }

    /// Whether a commit has a signature, good or bad.
    pub fn is_signed(&mut self, commit: &CommitId) -> Result<bool, StoreError> {
        let texts = self.texts(&[commit])?;
        let text = texts.as_ref().and_then(|texts| texts.get(commit));
        Ok(text.is_some_and(|text| text.has_signature))
    }

    /// What Git says of the signature of a commit that has one.
    fn signature(&mut self, commit: &CommitId) -> Result<Signature, StoreError> {
        let args = [&CHECK_SIGNATURE[..], &[commit.as_str()]].concat();
        let output = self.host.git(Repo::Code, &args, b"")?;
        let says = |start: &[u8]| {
            let mut lines = output.stderr.split(|byte| *byte == b'\n');
            lines.any(|line| line.starts_with(start))
        };
        Ok(match output.status {
            0 => Signature::Accepted,
            1 if !NOT_STARTED.into_iter().any(says) => Signature::NotAccepted,
            128 if says(NO_SIGNATURE) => Signature::NotAccepted,
            // A configuration that Git cannot use ends it with 128.
            _ => Signature::CannotVerify,
        })
    }
}

fn read_text(commit: &CommitId, content: &[u8]) -> Text {
    let headers = content.split(|byte| *byte == b'\n');
    let headers = headers.take_while(|line| !line.is_empty());
    let parents = headers.filter_map(|line| {
        let id = std::str::from_utf8(line.strip_prefix(b"parent ")?).ok()?;
        CommitId::new(id)
    });
    Text {
        parents: parents.collect(),
        has_signature: has_signature(commit, content),
    }
}

/// The object IDs in each line.
fn read_lines(printed: &[u8]) -> Option<Vec<Vec<CommitId>>> {
    let lines = printed.split_inclusive(|byte| *byte == b'\n');
    lines
        .map(|line| read_ids(line.strip_suffix(b"\n")?))
        .collect()
}
