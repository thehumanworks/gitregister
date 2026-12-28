//! `log`: the commits of a range, each with its sessions (REQ-QUERY-002). It writes while it reads, so the first lines of a
//! long history do not wait for the last, and a reader that has seen enough ends it.

pub mod column;
mod page;

use std::io::{self, ErrorKind, Write};

use register_core::ids::CommitId;
use register_host::Host;

use crate::advice;
use crate::blame::head;
use crate::code::Code;
use crate::machine::Machine;
use crate::output::{Answer, Status};
use crate::place::{enter_store, no_register};
use crate::show::{Depth, Entries, Sessions, read, why_cut};
use page::Page;

/// How many commits are read before what is known of them is written.
const AT_ONCE: usize = 1_000;

/// The range when none is given.
pub const DEFAULT: &str = "HEAD";

/// What is said when `HEAD` names a branch that has no commit.
const NO_COMMIT: &str = "There is no commit on this branch yet";

/// The arguments.
pub struct Asked<'a> {
    pub range: &'a str,
    /// How many commits are shown at most.
    pub most: Option<usize>,
    pub keep: Keep,
    pub as_json: bool,
    pub has_colour: bool,
    /// Whether the events that waited were handled before.
    pub is_queue_read: bool,
}

/// Which commits are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    All,
    /// Those with a session that is linked or named.
    WithSessions,
    /// Those without one.
    WithoutSessions,
}

impl Keep {
    fn takes(self, sessions: &Sessions) -> bool {
        let has_one = !sessions.answer.sessions.is_empty() || !sessions.named.is_empty();
        match self {
            Keep::All => true,
            Keep::WithSessions => has_one,
            Keep::WithoutSessions => !has_one,
        }
    }
}

/// The count that `-n` or `--max-count` was given.
pub fn count(short: Option<&str>, long: Option<&str>) -> Result<Option<usize>, String> {
    let count = match (short, long) {
        (Some(_), Some(_)) => return Err("-n and --max-count were both given.".to_string()),
        (None, None) => return Ok(None),
        (Some(count), None) | (None, Some(count)) => count,
    };
    count.parse().map(Some).map_err(|_| {
        format!(
            "'{}' is no number of commits, such as 20.",
            crate::words::repeated(count)
        )
    })
}

/// Why a log ends before its end.
enum Stop {
    /// Its reader has gone, or cannot be written to. [`Out`] knows which.
    Output,
    Problem(String),
}

impl From<String> for Stop {
    fn from(problem: String) -> Stop {
        Stop::Problem(problem)
    }
}

/// What is known at the end of a log.
#[derive(Default)]
struct End {
    cut: Option<&'static str>,
    /// Whether there are more commits than were asked for. The text form does not look for them.
    has_more: bool,
    may_be_incomplete: bool,
    has_unknown_classes: bool,
    /// Whether the filter left out a commit that a record of a newer format is on.
    is_unsure: bool,
    /// The commits that it left out though their messages could not be read, and so may name a session.
    unread: Vec<CommitId>,
    /// Whether the branch has no commit yet, so that the default range has none.
    has_no_commit: bool,
}

/// Writes the log, and gives the answer that is left to print: what was not possible, and the exit status.
pub fn run(
    machine: &mut impl Machine,
    asked: &Asked<'_>,
    out: &mut Out<'_>,
    program: &str,
) -> Answer {
    let mut page = Page::new(asked, out, program);
    let ended = list(machine, asked, &mut page, program);
    let problem = match ended.and_then(|end| Ok(page.end(&end)?)) {
        Ok(()) | Err(Stop::Output) => None,
        Err(Stop::Problem(problem)) => {
            // It is in what is written too, so `place::with_register` would come too late.
            let problem = no_register(machine, program).unwrap_or(problem);
            if !page.has_begun() {
                return Answer::failed(problem);
            }
            // When this cannot be written either, `Out` keeps it.
            let _ = page.break_off(&problem);
            out.has_problem = true;
            Some(problem)
        }
    };
    let status = match problem {
        None => Status::Done,
        Some(_) => Status::Failed,
    };
    Answer {
        // All that goes to standard output is there.
        page: Some(Box::new(|_| Ok(()))),
        problem,
        status,
        ..Answer::done(Vec::new())
    }
}

impl From<io::Error> for Stop {
    fn from(_: io::Error) -> Stop {
        Stop::Output
    }
}

fn list(
    machine: &mut impl Machine,
    asked: &Asked<'_>,
    page: &mut Page<'_, '_>,
    program: &str,
) -> Result<End, Stop> {
    let layout = enter_store(machine, program)?;
    let mut code = Code::new(machine, &layout, program)?;
    let mut walk = match code.walk(asked.range) {
        Ok(walk) => walk,
        Err(problem) if !is_unborn(&mut code)? => return Err(problem.into()),
        Err(_) if asked.range == DEFAULT => {
            return Ok(End {
                has_no_commit: true,
                ..End::default()
            });
        }
        Err(problem) => return Err(format!("{problem} {NO_COMMIT}.").into()),
    };
    let is_shallow = code.is_shallow()?;
    let mut end = End::default();
    let mut left = asked.most.unwrap_or(usize::MAX);
    let mut entries = Entries::default();
    'walk: while !walk.is_over {
        // A document says whether there are more, so one more is looked for.
        let wanted = left.saturating_add(usize::from(asked.as_json));
        if wanted == 0 {
            break;
        }
        let most = match asked.keep {
            Keep::All => wanted,
            // Nobody knows how many of them the filter keeps.
            _ => usize::MAX,
        };
        let ids = code.next(&mut walk, most)?;
        for ids in ids.chunks(AT_ONCE) {
            let commits = code.read(&mut walk, ids)?;
            // A line has the number of the sessions and their kinds, for which nothing of them has to be read.
            let depth = match asked.as_json {
                true => Depth::Document(&mut entries),
                false => Depth::Keys,
            };
            let answers = read(code.machine(), &layout, &commits, false, depth);
            let answers = answers.map_err(|error| advice::of_store(&error, program))?;
            end.has_unknown_classes |= answers.has_unknown_classes;
            for (told, sessions) in commits.iter().zip(&answers.commits) {
                if !asked.keep.takes(sessions) {
                    // A message with more names than are read has named one for certain.
                    end.is_unsure |= sessions.answer.newer_format;
                    if sessions.is_unread && asked.keep == Keep::WithSessions {
                        end.unread.push(told.commit.id.clone());
                    }
                    continue;
                }
                if left == 0 {
                    end.has_more = true;
                    break;
                }
                left -= 1;
                end.may_be_incomplete |= sessions.may_miss_something();
                page.add(&told.commit, sessions, &answers);
            }
            page.write()?;
            if end.has_more || (left == 0 && !asked.as_json) {
                break 'walk;
            }
            // One was not here, and the walk goes on in another way.
            if commits.len() < ids.len() {
                break;
            }
        }
    }
    end.cut = why_cut(is_shallow, walk.is_cut);
    Ok(end)
}

/// Whether `HEAD` names a branch that has no commit yet. One whose ref is damaged leads to none either, and then Git refuses
/// to go through all refs.
fn is_unborn(code: &mut Code<'_, impl Host>) -> Result<bool, String> {
    if head(code)?.is_some() {
        return Ok(false);
    }
    let any = ["rev-list", "--max-count=1", "--all"];
    let (status, _) = code.ask(&any, b"")?;
    Ok(status == 0)
}

/// Standard output for a command that writes to it before its answer is printed. An error of the system comes again with
/// everything that is written after it, so that whoever prints the answer sees it too.
pub struct Out<'o> {
    to: &'o mut dyn Write,
    failed: Option<ErrorKind>,
    /// Whether the command found a problem. It is said, and a reader that has gone changes nothing about it.
    has_problem: bool,
}

impl<'o> Out<'o> {
    pub fn new(to: &'o mut dyn Write) -> Out<'o> {
        Out {
            to,
            failed: None,
            has_problem: false,
        }
    }

    fn pass<T>(
        &mut self,
        instead: T,
        act: impl FnOnce(&mut dyn Write) -> io::Result<T>,
    ) -> io::Result<T> {
        match self.failed {
            Some(ErrorKind::BrokenPipe) if self.has_problem => return Ok(instead),
            Some(kind) => return Err(kind.into()),
            None => {}
        }
        let done = act(self.to);
        if let Err(error) = &done
            && error.kind() != ErrorKind::Interrupted
        {
            self.failed = Some(error.kind());
        }
        done
    }
}

impl Write for Out<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.pass(bytes.len(), |to| to.write(bytes))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.pass((), |to| to.flush())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place that takes nothing and says why.
    struct Refuses(ErrorKind, usize);

    impl Write for Refuses {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            self.1 += 1;
            Err(self.0.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    // REQ-QUERY-002, ARCHITECTURE section 7.5: an error is not forgotten, but for a reader that has gone beside a problem.
    #[test]
    fn an_error_of_the_output_is_kept() {
        let (gone, full) = (ErrorKind::BrokenPipe, ErrorKind::StorageFull);
        for (kind, has_problem, later) in [
            (gone, false, Some(gone)),
            (gone, true, None),
            (full, false, Some(full)),
            (full, true, Some(full)),
        ] {
            let mut refuses = Refuses(kind, 0);
            let mut out = Out::new(&mut refuses);
            assert!(out.flush().is_ok());
            assert_eq!(out.write_all(b"x").unwrap_err().kind(), kind);
            out.has_problem = has_problem;
            assert_eq!(out.write_all(b"x").err().map(|e| e.kind()), later);
            assert_eq!(out.flush().err().map(|e| e.kind()), later);
            assert_eq!(refuses.1, 1, "it is not asked again");
        }
    }

    // REQ-QUERY-002
    #[test]
    fn the_count() {
        assert_eq!(count(None, None), Ok(None));
        assert_eq!(count(Some("0"), None), Ok(Some(0)));
        assert_eq!(count(None, Some("12")), Ok(Some(12)));
        for wrong in ["", "-1", "two", "1.5", "99999999999999999999999"] {
            assert!(count(Some(wrong), None).is_err(), "{wrong}");
        }
        assert!(count(Some("1"), Some("1")).is_err());
    }
}
