//! What `ls-remote` lists. A pattern also matches the end of a longer name, so a branch `refs/register/ledger` answers to
//! the name of the ledger, and the exit status says nothing about the ledger. Only whole names count here.

use std::collections::{BTreeMap, BTreeSet};

use super::{RemoteRef, at_tab, whole_lines};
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
