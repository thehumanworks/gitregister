//! What a forge is asked about the comments of a request, and what its answers say (REQ-FORGE-001, REQ-FORGE-002).
//!
//! An answer is untrusted, as in [`super::question`]. Of a comment its text is read too, to find gitregister's own; it is
//! compared and never shown. Of a commit's message only the sessions that it names are kept.

use super::mark::number as digits;
use super::question::{NotUnderstood, list, number, paged, value};
use super::{Project, host_name, server_host};
use crate::ids::CommitId;
use crate::json::Json;
use crate::message::{self, Said};
use crate::record::Forge;

/// The question whose the login or the token is.
pub const ACCOUNT: &str = "user";

/// The same in the other API of GitHub, for a token that `user` is refused to.
pub const GRAPHQL: &str = "graphql";
/// What is sent there.
pub const VIEWER: &str = r#"{"query":"query { viewer { databaseId } }"}"#;

impl Project {
    /// The question for a page of the comments of a request, the oldest first.
    pub fn comments_of(&self, number: u64, page: usize) -> String {
        let list = self.new_comment(number);
        match self.forge() {
            // Its order is that of the IDs and cannot be changed.
            Forge::GitHub => paged(&list, page),
            // By itself it begins with the newest.
            Forge::GitLab => paged(&list, page) + "&sort=asc&order_by=created_at",
        }
    }

    /// Where a new comment of a request is sent.
    pub fn new_comment(&self, number: u64) -> String {
        match self.forge() {
            Forge::GitHub => format!("{}/issues/{number}/comments", self.about()),
            Forge::GitLab => format!("{}/notes", self.request(number)),
        }
    }

    /// Where a comment of a request is changed or deleted.
    pub fn comment(&self, number: u64, id: u64) -> String {
        match self.forge() {
            Forge::GitHub => format!("{}/issues/comments/{id}", self.about()),
            Forge::GitLab => format!("{}/{id}", self.new_comment(number)),
        }
    }
}

/// The body of a request that writes a comment.
pub fn sent(body: &str) -> String {
    let body = Json::String(body.to_string());
    crate::json::write(&Json::Object(vec![("body".to_string(), body)]))
}

/// The number of a request, as a person or a pipeline writes it.
pub fn request_number(given: &str) -> Option<u64> {
    digits(given).filter(|number| *number > 0)
}

/// What the environment of a pipeline says of the request that it runs for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pipeline<'a> {
    /// The server: `GITHUB_SERVER_URL`, an address, or `CI_SERVER_HOST`, a host.
    pub server: Option<&'a str>,
    /// The project that the request is in: `GITHUB_REPOSITORY` or `CI_MERGE_REQUEST_PROJECT_PATH`.
    pub project: Option<&'a str>,
    /// `GITHUB_REF` or `CI_MERGE_REQUEST_IID`.
    pub number: Option<&'a str>,
}

/// Why the number of a pipeline is not that of a request of a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoNumber {
    /// It runs for no request.
    None,
    /// It does not say that its request is in this project. The number names another request here.
    OfAnotherProject,
}

impl Project {
    /// The number of the request that a pipeline runs for, when that is one of this project.
    pub fn number_in(&self, pipeline: &Pipeline<'_>) -> Result<u64, NoNumber> {
        let number = pipeline.number.and_then(match self.forge {
            Forge::GitHub => number_in_ref,
            Forge::GitLab => request_number,
        });
        let number = number.ok_or(NoNumber::None)?;
        let server = pipeline.server.and_then(match self.forge {
            Forge::GitHub => server_host,
            Forge::GitLab => host_name,
        });
        let is_here = server.as_ref() == Some(&self.host);
        let project = pipeline.project.unwrap_or_default();
        match is_here && project.eq_ignore_ascii_case(&self.path) {
            true => Ok(number),
            false => Err(NoNumber::OfAnotherProject),
        }
    }
}

/// The number of the pull request in `GITHUB_REF`, which is `refs/pull/<n>/merge` in the pipeline of one.
fn number_in_ref(name: &str) -> Option<u64> {
    let (number, _) = name.strip_prefix("refs/pull/")?.split_once('/')?;
    request_number(number)
}

/// A comment of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub id: u64,
    /// The account that wrote it. None when the forge names none, as for one that was deleted.
    pub author: Option<u64>,
    /// Whether the forge wrote it itself, in the name of somebody.
    pub is_system: bool,
    pub body: String,
}

/// A commit of a request, as the forge lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: CommitId,
    /// What its message says of sessions.
    pub said: Said,
}

/// Reads whose the login or the token is: the number of the account.
pub fn read_account(answer: &[u8]) -> Result<u64, NotUnderstood> {
    number(value(answer)?.get("id"))
}

/// The same from the answer to [`VIEWER`].
pub fn read_viewer(answer: &[u8]) -> Result<u64, NotUnderstood> {
    let answer = value(answer)?;
    let viewer = answer.get("data").and_then(|data| data.get("viewer"));
    number(viewer.and_then(|viewer| viewer.get("databaseId")))
}

/// Reads a page of the comments of a request.
pub fn read_comments(forge: Forge, answer: &[u8]) -> Result<Vec<Comment>, NotUnderstood> {
    let items = list(answer)?;
    let comments = items.iter().map(|item| {
        let (author, is_system) = match forge {
            Forge::GitHub => (item.get("user"), Some(false)),
            Forge::GitLab => (
                item.get("author"),
                item.get("system").and_then(Json::as_bool),
            ),
        };
        let author = match author {
            None | Some(Json::Null) => None,
            Some(author) => Some(number(author.get("id"))?),
        };
        let body = match item.get("body") {
            None | Some(Json::Null) => "",
            Some(body) => body.as_str().ok_or(NotUnderstood)?,
        };
        Ok(Comment {
            id: number(item.get("id"))?,
            author,
            is_system: is_system.ok_or(NotUnderstood)?,
            body: body.to_string(),
        })
    });
    comments.collect()
}

/// Reads the number of the comment that a write was answered with.
pub fn read_comment(answer: &[u8]) -> Result<u64, NotUnderstood> {
    number(value(answer)?.get("id"))
}

/// Reads a page of the commits of a request with what their messages name. An ID has as many digits as `digits` says.
pub fn read_listed(
    forge: Forge,
    answer: &[u8],
    digits: usize,
) -> Result<Vec<Listed>, NotUnderstood> {
    let items = list(answer)?;
    let commits = items.iter().map(|item| {
        let (id, message) = match forge {
            Forge::GitHub => {
                let commit = item.get("commit");
                (
                    item.get("sha"),
                    commit.and_then(|commit| commit.get("message")),
                )
            }
            Forge::GitLab => (item.get("id"), item.get("message")),
        };
        let message = message.and_then(Json::as_str).ok_or(NotUnderstood)?;
        let id = id.and_then(Json::as_str).filter(|id| id.len() == digits);
        Ok(Listed {
            id: id.and_then(CommitId::new).ok_or(NotUnderstood)?,
            said: message::read(message.as_bytes()),
        })
    });
    commits.collect()
}

/// Reads how many commits a pull request of GitHub has. Its list can have fewer.
pub fn read_commit_count(answer: &[u8]) -> Result<u64, NotUnderstood> {
    let count = value(answer)?.get("commits").and_then(Json::as_u64);
    count.ok_or(NotUnderstood)
}
