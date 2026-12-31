//! Reading what the messages of commits say, in parts, so that what is held at once does not grow with them.

use register_core::ids::CommitId;
use register_core::message::{Said, is_agent};
use register_host::{Host, HostError, Repo};

use super::message::{self, Group, Subject};
use super::{Code, Commit, Known, NO_FETCH, ONLY_ID, Told, ids, not_understood};
use crate::advice;

/// What is asked about a commit, for [`told`].
const WITH_MESSAGE: &str = "--format=%H%x00%s%x00%B%x00";
const WITH_MARKS: &str = "--format=%H%x00%s%x00%ae%x00%ce%x00%B%x00";

/// What came of a question about messages.
enum Answer {
    Told(Vec<Told>),
    /// The answer is larger than any may be.
    TooLarge,
    /// Git failed with this status.
    Failed(i32),
}

impl<H: Host> Code<'_, H> {
    /// Lowercase `%ae` and `%ce` give the original addresses, unaffected by a mailmap.
    fn with_message(&self) -> &'static str {
        if self.agents.is_some() {
            WITH_MARKS
        } else {
            WITH_MESSAGE
        }
    }

    /// The first of these commits, up to one that is not here.
    pub fn told(&mut self, ids: &[CommitId]) -> Result<Vec<Told>, String> {
        let mut here = ids.len();
        if self.can_fetch {
            // `cat-file` would fetch one that is not here.
            let found = self.here(ids)?;
            here = ids.iter().zip(&found).take_while(|(a, b)| a == b).count();
        }
        let asked = ids.iter().take(here).map(|id| id.as_str().to_string());
        let sizes = self.headers(asked)?.into_iter();
        let sizes: Vec<u64> = sizes.map_while(|header| Some(header?.1)).collect();
        let mut rest = ids;
        let mut found = Vec::with_capacity(sizes.len());
        for Group { count, bytes } in message::groups(&sizes) {
            let (group, after) = rest.split_at(count);
            let told = self.told_at_once(group, bytes)?;
            let is_whole = told.len() == count;
            found.extend(told);
            if !is_whole {
                break;
            }
            rest = after;
        }
        Ok(found)
    }

    /// The same for commits whose messages are read together, unless their answer is too large all the same. It is expected
    /// to have at most so many bytes.
    fn told_at_once(&mut self, ids: &[CommitId], bytes: u64) -> Result<Vec<Told>, String> {
        let asked: String = ids.iter().map(|id| format!("{}\n", id.as_str())).collect();
        let args = [
            "rev-list",
            "--no-walk=unsorted",
            "--ignore-missing",
            NO_FETCH,
            "--no-commit-header",
            "--encoding=UTF-8",
            self.with_message(),
            "--stdin",
        ];
        let mut found = match self.messages(&args, asked.as_bytes(), bytes)? {
            Answer::Told(found) => found,
            Answer::Failed(status) => return Err(self.failed("rev-list", status)),
            Answer::TooLarge => {
                if let [id] = ids {
                    return Ok(vec![unread(id.clone())]);
                }
                let (first, rest) = ids.split_at(ids.len() / 2);
                let mut found = self.told_at_once(first, bytes)?;
                if found.len() == first.len() {
                    found.extend(self.told_at_once(rest, bytes)?);
                }
                return Ok(found);
            }
        };
        let pairs = found.iter().zip(ids);
        let here = pairs
            .take_while(|(told, id)| told.commit.id == **id)
            .count();
        found.truncate(here);
        Ok(found)
    }

    /// The one commit that a name leads to, which is no range, or none when it leads to none.
    pub(super) fn told_by_name(&mut self, name: &str) -> Result<Option<Told>, String> {
        let options = ["rev-list", "--no-walk", NO_FETCH, "--no-commit-header"];
        let with_message = ["--encoding=UTF-8", self.with_message()];
        let names = ["--end-of-options", name, "--"];
        let args = [&options[..], &with_message, &names].concat();
        let found = match self.messages(&args, b"", 0)? {
            Answer::Told(found) => found,
            Answer::Failed(_) => Vec::new(),
            Answer::TooLarge => {
                let args = [&options[..], &[ONLY_ID], &names].concat();
                match self.ask(&args, b"")? {
                    (0, printed) => ids(&printed)?.into_iter().map(unread).collect(),
                    _ => Vec::new(),
                }
            }
        };
        let mut found = found.into_iter();
        // A name with `^` before it stands for no commit.
        Ok(found.next().filter(|_| found.len() == 0))
    }

    /// Runs a `rev-list` that prints messages in at most so many bytes, if that is known, and keeps nothing else of its answer
    /// than what is kept of these.
    fn messages(&mut self, args: &[&str], stdin: &[u8], bytes: u64) -> Result<Answer, String> {
        message::make_room(&mut self.printed, bytes);
        let printed = &mut self.printed;
        let answer = match self.machine.git_into(Repo::Code, args, stdin, printed) {
            Ok(0) => {
                let found = told(printed, self.agents).ok_or_else(|| not_understood("rev-list"));
                found.map(Answer::Told)
            }
            Ok(status) => Ok(Answer::Failed(status)),
            Err(HostError::OutputTooLarge { .. }) => Ok(Answer::TooLarge),
            Err(error) => Err(advice::of_host(&error, self.program)),
        };
        message::make_small(printed);
        answer
    }
}

/// A commit whose message is larger than any answer of Git may be.
fn unread(id: CommitId) -> Told {
    let known = Known::Unread;
    Told {
        commit: Commit { id, known },
        said: Said::default(),
        agents: Default::default(),
    }
}

/// Reads the commits that `rev-list` prints in the format above, and keeps of each message what is kept. Only a NUL separates
/// them for certain: a subject line has no line feed, but it can have what other programs take for the end of a line, and a
/// message can have anything.
fn told(printed: &[u8], more: Option<&[String]>) -> Option<Vec<Told>> {
    let mut found = Vec::new();
    let mut rest = printed;
    while !rest.is_empty() {
        let mut fields = rest.splitn(if more.is_some() { 6 } else { 4 }, |byte| *byte == 0);
        let (id, subject) = (fields.next()?, fields.next()?);
        let agents = match more {
            Some(more) => [fields.next()?, fields.next()?].map(|address| {
                std::str::from_utf8(address)
                    .ok()
                    .filter(|address| is_agent(address, more))
                    .unwrap_or_default()
                    .to_string()
            }),
            None => Default::default(),
        };
        let (message, after) = (fields.next()?, fields.next()?);
        let subject = Subject::new(subject);
        let commit = Commit {
            id: CommitId::new(std::str::from_utf8(id).ok()?)?,
            known: Known::Here { subject },
        };
        let said = message::read(message);
        found.push(Told {
            commit,
            said,
            agents,
        });
        rest = after.strip_prefix(b"\n")?;
    }
    Some(found)
}
