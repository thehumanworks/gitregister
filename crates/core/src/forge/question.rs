//! What a forge is asked about a merged request, and what its answers say (REQ-LINEAGE-004).
//!
//! An answer is untrusted (ARCHITECTURE section 7.2). Only commit IDs, numbers and whether a request is merged are read out
//! of it, and one that has another shape makes the whole answer useless: nothing is guessed. No text of an answer is kept.

use std::collections::BTreeMap;

use register_kernel::limits::MAX_INT;

use super::Project;
use crate::ids::CommitId;
use crate::json::{Json, Limits, parse};
use crate::record::Forge;

/// The most bytes of one answer: 16 MiB.
pub const MAX_ANSWER_BYTES: usize = 16 * 1024 * 1024;

/// How many entries a page of a list has. Both forges give no more.
pub const PAGE: usize = 100;

/// The most pages of one list.
pub const MAX_PAGES: usize = 100;

const ANSWER: Limits = Limits {
    max_bytes: MAX_ANSWER_BYTES,
    max_depth: 64,
};

impl Project {
    /// The question whether the project is there for whoever asks.
    pub fn about(&self) -> String {
        match self.forge() {
            Forge::GitHub => format!("repos/{}", self.path()),
            // The path is one name in the address, and has no other sign that needs to be written otherwise.
            Forge::GitLab => format!("projects/{}", self.path().replace('/', "%2F")),
        }
    }

    /// The question for a page of the requests that the forge associates with a commit.
    pub fn requests_of(&self, commit: &CommitId, page: usize) -> String {
        let (about, commit) = (self.about(), commit.as_str());
        let list = match self.forge() {
            Forge::GitHub => format!("{about}/commits/{commit}/pulls"),
            Forge::GitLab => format!("{about}/repository/commits/{commit}/merge_requests"),
        };
        paged(&list, page)
    }

    /// The question about one request.
    pub fn request(&self, number: u64) -> String {
        let requests = match self.forge() {
            Forge::GitHub => "pulls",
            Forge::GitLab => "merge_requests",
        };
        format!("{}/{requests}/{number}", self.about())
    }

    /// The question for a page of the commits of a request.
    pub fn commits_of(&self, number: u64, page: usize) -> String {
        paged(&format!("{}/commits", self.request(number)), page)
    }
}

/// Whether a list goes on after a page with so many entries, of the `size` that were asked for. `has_next` is what the answer
/// says of a next page, or none when it says nothing of pages. A forge leaves out of a page what the account may not read, so
/// a page that is not full is no sign of the end by itself (DECISIONS D81).
pub fn goes_on(has_next: Option<bool>, entries: usize, size: usize) -> bool {
    has_next.unwrap_or(entries >= size)
}

pub(super) fn paged(list: &str, page: usize) -> String {
    format!("{list}?per_page={PAGE}&page={page}")
}

/// An answer that does not have what was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotUnderstood;

/// A pull request or a merge request, as far as it says where its commits went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub number: u64,
    pub is_merged: bool,
    /// The commit that the merge made: a merge commit, or on GitHub also a squash commit or the last one of a rebase.
    pub merge: Option<CommitId>,
    /// The squash commit, which only GitLab names.
    pub squash: Option<CommitId>,
    /// The last commit of the request itself.
    pub head: Option<CommitId>,
    /// How many commits of its own it has. Only GitHub says so.
    pub commits: Option<u64>,
}

impl Request {
    /// How many commits it has, when these are known. GitHub's list ends after 250 without a word.
    pub fn commit_count(&self, listed: &[CommitId]) -> u64 {
        let listed = u64::try_from(listed.len()).unwrap_or(u64::MAX);
        self.commits.unwrap_or_default().max(listed)
    }
}

/// Reads what a forge says of the project. Both give it a number, so what has none does not show that the project is there.
pub fn read_project(answer: &[u8]) -> Result<(), NotUnderstood> {
    let project = parse(answer, ANSWER).map_err(|_| NotUnderstood)?;
    number(project.get("id")).map(|_| ())
}

/// Reads the numbers in a page of GitHub's requests of a commit. What else a request has there is not in the documentation, so
/// each is asked for by its number.
pub fn read_numbers(answer: &[u8]) -> Result<Vec<u64>, NotUnderstood> {
    let items = list(answer)?;
    let numbers = items.iter().map(|item| number(item.get("number")));
    numbers.collect()
}

/// Reads one request of GitHub. Its commit IDs have the length of `like`.
pub fn read_request(answer: &[u8], like: &CommitId) -> Result<Request, NotUnderstood> {
    let request = parse(answer, ANSWER).map_err(|_| NotUnderstood)?;
    // It says twice whether it was merged: by a word, and by the time or null.
    let is_merged = match (request.get("merged"), request.get("merged_at")) {
        (Some(Json::Bool(true)), Some(Json::String(_))) => true,
        (Some(Json::Bool(false)), Some(Json::Null)) => false,
        _ => return Err(NotUnderstood),
    };
    let head = request.get("head").and_then(|head| head.get("sha"));
    let commits = request.get("commits").and_then(Json::as_u64);
    Ok(Request {
        number: number(request.get("number"))?,
        is_merged,
        merge: commit(request.get("merge_commit_sha"), like)?,
        squash: None,
        head: commit(head, like)?,
        commits: Some(commits.ok_or(NotUnderstood)?),
    })
}

/// Reads a page of GitLab's requests of a commit. Its commit IDs have the length of `like`.
pub fn read_requests(answer: &[u8], like: &CommitId) -> Result<Vec<Request>, NotUnderstood> {
    let items = list(answer)?;
    let requests = items.iter().map(|item| {
        let id = |name| commit(item.get(name), like);
        Ok(Request {
            // The number in the project. `id` is that on the whole forge.
            number: number(item.get("iid"))?,
            is_merged: match item.get("state") {
                Some(Json::String(state)) => state == "merged",
                _ => return Err(NotUnderstood),
            },
            merge: id("merge_commit_sha")?,
            squash: id("squash_commit_sha")?,
            head: id("sha")?,
            commits: None,
        })
    });
    requests.collect()
}

/// Reads a page of the commits of a request. The IDs have the length of `like`.
pub fn read_commits(
    forge: Forge,
    answer: &[u8],
    like: &CommitId,
) -> Result<Vec<CommitId>, NotUnderstood> {
    let key = match forge {
        Forge::GitHub => "sha",
        Forge::GitLab => "id",
    };
    let items = list(answer)?;
    let commits = items
        .iter()
        .map(|item| commit(item.get(key), like)?.ok_or(NotUnderstood));
    commits.collect()
}

/// The value that an answer is.
pub(super) fn value(answer: &[u8]) -> Result<Json, NotUnderstood> {
    parse(answer, ANSWER).map_err(|_| NotUnderstood)
}

pub(super) fn list(answer: &[u8]) -> Result<Vec<Json>, NotUnderstood> {
    match value(answer)? {
        Json::Array(items) => Ok(items),
        _ => Err(NotUnderstood),
    }
}

/// A number that a record can hold.
pub(super) fn number(value: Option<&Json>) -> Result<u64, NotUnderstood> {
    let number = value.and_then(Json::as_u64);
    let number = number.filter(|number| (1..=MAX_INT).contains(number));
    number.ok_or(NotUnderstood)
}

/// A commit ID, or none where the forge has none.
fn commit(value: Option<&Json>, like: &CommitId) -> Result<Option<CommitId>, NotUnderstood> {
    let text = match value {
        None | Some(Json::Null) => return Ok(None),
        Some(value) => value.as_str().ok_or(NotUnderstood)?,
    };
    let id = CommitId::new(text).filter(|id| id.as_str().len() == like.as_str().len());
    id.map(Some).ok_or(NotUnderstood)
}

/// The merged requests that name `commit` as their merge or squash commit, each once, by number. That a request has something
/// to do with the commit is not enough: so has it with every commit of a rebase, and with its own.
pub fn merged_by<'r>(requests: &'r [Request], commit: &CommitId) -> Vec<&'r Request> {
    let is_its = |one: &&Request| {
        let made = [&one.merge, &one.squash];
        one.is_merged && made.into_iter().flatten().any(|id| id == commit)
    };
    let its: BTreeMap<u64, &Request> = requests
        .iter()
        .filter(is_its)
        .map(|one| (one.number, one))
        .collect();
    its.into_values().collect()
}

/// Which commits of a request the commit was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// None: it is one of them. The branch was put on the target as it is, and no merge made anything.
    Itself,
    /// All of them: it is a merge commit or a squash commit.
    Every,
    /// The last one: the request was merged by a rebase, and the commits before it are others (DECISIONS D53 point 11).
    Last,
    /// GitHub names the commit of a squash and the last one of a rebase in the same way. Of a rebase the commit before it is
    /// associated with the same request, and of a squash it is not.
    AskParent,
}

/// Which commits of a merged request `commit` was made from, when it has this many parents and these commits of the request are
/// known.
pub fn part(
    forge: Forge,
    request: &Request,
    commit: &CommitId,
    parents: usize,
    listed: &[CommitId],
) -> Part {
    // The list can end before the last one.
    if listed.contains(commit) || request.head.as_ref() == Some(commit) {
        return Part::Itself;
    }
    let commits = request.commit_count(listed);
    if parents != 1 || commits <= 1 || request.squash.as_ref() == Some(commit) {
        return Part::Every;
    }
    match forge {
        Forge::GitHub => Part::AskParent,
        Forge::GitLab => Part::Last,
    }
}
