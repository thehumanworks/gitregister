//! What `ls-remote` lists. A pattern also matches the end of a longer name, so a branch `refs/register/ledger` answers to
//! the name of the ledger, and the exit status says nothing about the ledger. Only whole names count here.

use std::collections::{BTreeMap, BTreeSet};

use register_kernel::{hex, names, sha256::Sha256};

use super::{RemoteRef, at_tab, whole_lines};
use crate::event::{RemoteName, Updates};
use crate::ids::CommitId;

const SESSIONS: &str = "refs/register/sessions/*";
const BRANCHES: &str = "refs/heads/*";
const HEADS: &[u8] = b"refs/heads/";
const TAGS: &str = "refs/tags/*";

/// What follows the name of an annotated tag in the line with the object that it stands for.
const PEELED: &[u8] = b"^{}";

/// A thing to look for on a remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// One ref of the register.
    Ref(RemoteRef),
    /// The refs of all sessions.
    Sessions,
    /// The branches and the tags. What they reach is published.
    Heads,
}

impl Ask {
    /// The patterns that stand for it in the arguments of `ls-remote`.
    pub(super) fn patterns(&self) -> Vec<&str> {
        match self {
            Ask::Ref(name) => vec![name.as_str()],
            Ask::Sessions => vec![SESSIONS],
            Ask::Heads => vec![BRANCHES, TAGS],
        }
    }

    /// Whether the answer to it tells of this ref of the register.
    fn is_about(&self, name: &RemoteRef) -> bool {
        match self {
            Ask::Ref(one) => one == name,
            Ask::Sessions => !name.is_ledger(),
            Ask::Heads => false,
        }
    }

    /// What such patterns stand for, if each is known.
    pub(super) fn parse(patterns: &[&str]) -> Option<Vec<Ask>> {
        let mut asked = Vec::new();
        let mut rest = patterns;
        loop {
            let (one, after) = match rest {
                [] => return Some(asked),
                [BRANCHES, TAGS, after @ ..] => (Ask::Heads, after),
                [SESSIONS, after @ ..] => (Ask::Sessions, after),
                [name, after @ ..] => (Ask::Ref(RemoteRef::parse(name)?), after),
            };
            asked.push(one);
            rest = after;
        }
    }
}

/// What a remote has at the moment of a look, of what was asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Seen {
    asked: Vec<Ask>,
    refs: BTreeMap<RemoteRef, CommitId>,
    /// The refs of the register that a branch is called like.
    like_branches: BTreeSet<RemoteRef>,
    heads: Vec<CommitId>,
}

impl Seen {
    /// Reads the output of `ls-remote`: lines of `<id><tab><ref>`. A line that is not whole, that has no valid ID, or
    /// whose name was not asked for is passed over.
    pub fn read(output: &[u8], asked: &[Ask]) -> Seen {
        let mut refs = BTreeMap::new();
        let mut like_branches = BTreeSet::new();
        let mut heads: BTreeMap<&[u8], CommitId> = BTreeMap::new();
        for line in whole_lines(output) {
            let Some((id, name)) = at_tab(line) else {
                continue;
            };
            let Some(id) = std::str::from_utf8(id).ok().and_then(CommitId::new) else {
                continue;
            };
            let branch = name.strip_prefix(HEADS);
            like_branches.extend(branch.and_then(|branch| register_ref(branch, asked)));
            if let Some(name) = register_ref(name, asked) {
                refs.insert(name, id);
            } else if asked.contains(&Ask::Heads) && is_head(name) {
                // An annotated tag has a second line, with the commit. That one counts.
                match name.strip_suffix(PEELED) {
                    Some(tag) => drop(heads.insert(tag, id)),
                    None => drop(heads.entry(name).or_insert(id)),
                }
            }
        }
        Seen {
            asked: asked.to_vec(),
            refs,
            like_branches,
            heads: heads.into_values().collect(),
        }
    }

    /// The commit of a ref of the register, or none when the remote does not have it or was not asked for it.
    pub fn at(&self, name: &RemoteRef) -> Option<&CommitId> {
        self.refs.get(name)
    }

    /// Whether the remote was asked for a ref of the register and does not have it. One that nobody asked for can be there.
    pub fn lacks(&self, name: &RemoteRef) -> bool {
        let is_asked = self.asked.iter().any(|ask| ask.is_about(name));
        is_asked && !self.refs.contains_key(name)
    }

    /// The refs of the register that are there.
    pub fn refs(&self) -> &BTreeMap<RemoteRef, CommitId> {
        &self.refs
    }

    /// Whether the remote has a branch that is called like this whole name, `refs/heads/refs/register/ledger` for the ledger.
    /// Git takes a push to the ref for one to that branch then, or for neither, and the remote refuses it.
    pub fn has_branch_like(&self, name: &RemoteRef) -> bool {
        self.like_branches.contains(name)
    }

    /// What each branch and each tag stands for, one for one. For an annotated tag it is what the tag is about. It can be
    /// something else than a commit, and nobody has checked that it is here.
    pub fn heads(&self) -> &[CommitId] {
        &self.heads
    }
}

/// The ref of the register with this name, when it was asked for.
fn register_ref(name: &[u8], asked: &[Ask]) -> Option<RemoteRef> {
    let name = RemoteRef::parse(std::str::from_utf8(name).ok()?)?;
    let is_asked = asked.iter().any(|ask| ask.is_about(&name));
    is_asked.then_some(name)
}

/// Whether a name is that of a branch or a tag, or of what a tag stands for.
fn is_head(name: &[u8]) -> bool {
    let is_below = |all: &str| {
        let start = all.trim_end_matches('*').as_bytes();
        name.strip_prefix(start)
            .is_some_and(|rest| !rest.is_empty())
    };
    is_below(BRANCHES) || is_below(TAGS)
}

/// Maximum input accepted as evidence for one pre-push call (ARCHITECTURE 5.5).
pub const MAX_PUSH_BYTES: usize = 65_536;

/// Only the destination of a proposal is a full ref name. The source can be a revision expression.
fn destination(name: &[u8]) -> bool {
    name.starts_with(b"refs/")
        && !name.ends_with(b".")
        && !name.windows(2).any(|part| matches!(part, b".." | b"@{"))
        && !name
            .iter()
            .any(|byte| byte.is_ascii_control() || b" ~^:?*[\\".contains(byte))
        && name
            .split(|b| *b == b'/')
            .all(|part| !part.is_empty() && !part.starts_with(b".") && !part.ends_with(b".lock"))
}

/// A common prefix for the exact destination and object pairs. No credential travels with a
/// reminder or appears in the detached command (FORMATS 6).
fn prefix(remote: &RemoteName, endpoint: &[u8]) -> Sha256 {
    let mut hash = Sha256::new();
    hash.update(b"gitregister push\0");
    hash.update(remote.as_str().as_bytes());
    hash.update(b"\0");
    hash.update(endpoint);
    hash.update(b"\0");
    hash
}

fn update(mut hash: Sha256, name: &[u8], oid: &[u8]) -> String {
    hash.update(name);
    hash.update(b"\0");
    hash.update(oid);
    hex::encode(&hash.finish())
}

/// Reads pre-push input as one bounded set. A partial set or a deletion grants no permission.
pub fn proposed_updates(remote: &RemoteName, endpoint: &[u8], bytes: &[u8]) -> Option<Updates> {
    if bytes.len() > MAX_PUSH_BYTES || endpoint.is_empty() || endpoint.contains(&0) {
        return None;
    }
    let prefix = prefix(remote, endpoint);
    let mut destinations = BTreeSet::new();
    let mut ids = Vec::new();
    let mut width = None;
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        let mut fields = line.strip_suffix(b"\n")?.split(|b| *b == b' ');
        let (local, new, name, old) = (
            fields.next()?,
            fields.next()?,
            fields.next()?,
            fields.next()?,
        );
        let delete = new.iter().all(|b| *b == b'0');
        if fields.next().is_some()
            || local.is_empty()
            || local.iter().any(u8::is_ascii_control)
            || delete != (local == b"(delete)")
            || !destination(name)
            || !destinations.insert(name)
            || !names::is_commit_id(str::from_utf8(old).ok()?)
            || !names::is_commit_id(str::from_utf8(new).ok()?)
            || new.len() != old.len()
            || *width.get_or_insert(new.len()) != new.len()
        {
            return None;
        }
        if !delete && new != old && is_head(name) {
            if ids.len() == Updates::MAX {
                return None;
            }
            ids.push(update(prefix.clone(), name, new));
        }
    }
    ids.sort_unstable();
    Updates::new(ids)
}

/// Whether a complete advertisement confirms a proposed update. A peeled tag describes what
/// the tag reaches, never the object that the push actually proposed.
pub fn advertises_update(
    remote: &RemoteName,
    endpoint: &str,
    output: &[u8],
    updates: &BTreeSet<String>,
) -> bool {
    let prefix = prefix(remote, endpoint.as_bytes());
    let mut seen = BTreeSet::new();
    let mut matches = false;
    let mut width = None;
    for line in output.split_inclusive(|b| *b == b'\n') {
        let Some((id, name)) = line.strip_suffix(b"\n").and_then(at_tab) else {
            return false;
        };
        if !str::from_utf8(id).is_ok_and(names::is_commit_id)
            || *width.get_or_insert(id.len()) != id.len()
            || !destination(name.strip_suffix(PEELED).unwrap_or(name))
            || !seen.insert(name)
        {
            return false;
        }
        if !matches && is_head(name) && !name.ends_with(PEELED) {
            matches = updates.contains(&update(prefix.clone(), name, id));
        }
    }
    matches
}
