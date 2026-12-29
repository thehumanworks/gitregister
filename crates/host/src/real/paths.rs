//! A transcript can name a mount that never answers. Keep a single worker for real names. It owns
//! only its questions and the channel, never the host, a lock or a file on which it can write.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::thread::Builder;
use std::time::Duration;

use crate::HostError;

/// A single lookup, normally local. After one timeout no further lookup in this command waits.
const LIMIT: Duration = Duration::from_millis(500);

type Answer = Result<String, HostError>;
type Lookup = fn(&Path, &str) -> Answer;

#[derive(Debug, Default)]
pub(super) enum Paths {
    #[default]
    New,
    Working(Sender<Question>),
    Late,
}

pub(super) struct Question {
    at: PathBuf,
    path: String,
    lookup: Lookup,
    reply: Sender<Answer>,
}

impl Paths {
    fn start() -> Paths {
        let (send, questions) = channel::<Question>();
        let worker = Builder::new().spawn(move || {
            for question in questions {
                let answer = (question.lookup)(&question.at, &question.path);
                if question.reply.send(answer).is_err() {
                    break;
                }
            }
        });
        if worker.is_ok() {
            Paths::Working(send)
        } else {
            Paths::Late
        }
    }

    pub(super) fn ask(&mut self, at: PathBuf, path: &str, lookup: Lookup) -> Answer {
        if matches!(self, Paths::New) {
            *self = Self::start();
        }
        if let Paths::Working(send) = self {
            let (reply, answers) = channel();
            let question = Question {
                at,
                path: path.to_string(),
                lookup,
                reply,
            };
            if send.send(question).is_ok()
                && let Ok(answer) = answers.recv_timeout(LIMIT)
            {
                return answer;
            }
        }
        // Drop the sender so that a late worker ends. Never start a second one.
        *self = Paths::Late;
        Err(HostError::io("resolve", path)(ErrorKind::TimedOut.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files;

    // REQ-NFR-008. A mount that never answers does not keep a drain, or take another thread at each name.
    #[test]
    fn one_stuck_request_ends_lookups_until_the_next_command() {
        // The worker accepts a request but never replies.
        let (send, pending) = channel();
        let mut paths = Paths::Working(send);
        let late = |result| {
            matches!(
                result,
                Err(HostError::Io {
                    kind: ErrorKind::TimedOut,
                    ..
                })
            )
        };
        let at = PathBuf::from("/");
        assert!(late(paths.ask(at.clone(), "/", files::resolve)));
        assert!(late(paths.ask(at.clone(), "/", files::read_link)));
        let ignored = pending.recv().unwrap();
        assert_eq!(ignored.path, "/");
        assert!(pending.try_recv().is_err());
        assert!(ignored.reply.send(Ok("/".to_string())).is_err());
        let mut fresh = Paths::default();
        assert_eq!(fresh.ask(at, "/", files::resolve).unwrap(), "/");
    }
}
