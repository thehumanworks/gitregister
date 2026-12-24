//! The Git that tells about the objects of the store and is kept open for the next question. Most of the time that a read
//! took was the start of a process for each question.
//!
//! It is Git's `cat-file`, which only reads. It is not given the lock of the store. It ends before this process starts a
//! program that can change the store (a Git that writes there, a fetch, a push, this program in the background), before this
//! process makes or removes the store, and at the latest with the host. When this process is killed its input ends, and so
//! it ends by itself.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread::Builder;

use register_core::ids::CommitId;

use crate::{GitVersion, HostError, MAX_OUTPUT_BYTES, Output};

/// Asks for the kind and the size of objects.
pub(crate) const FACTS: [&str; 3] = ["cat-file", "--batch-check", "--buffer"];
/// Asks for their content too.
pub(crate) const CONTENT: [&str; 3] = ["cat-file", "--batch", "--buffer"];

/// From here on one Git answers both questions, and many of them at once. Before, there is one for each, and it writes
/// every answer by itself.
const BATCH_COMMAND: GitVersion = GitVersion {
    major: 2,
    minor: 36,
};

/// What can be asked about objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Question {
    Facts,
    Content,
}

impl Question {
    /// The question that a command of Git asks, if it is one of the two.
    pub(crate) fn of(args: &[&str]) -> Option<Question> {
        if args == FACTS {
            Some(Question::Facts)
        } else if args == CONTENT {
            Some(Question::Content)
        } else {
            None
        }
    }
}

/// The readers that are open: one for both questions, or one for each.
#[derive(Debug, Default)]
pub(crate) struct Readers {
    first: Option<Reader>,
    of_content: Option<Reader>,
}

impl Readers {
    /// Answers as the command of the question would with `names` as its input, a name in each line. `command` is a Git on
    /// the store without a subcommand. It is started when no reader is open for the question.
    pub(crate) fn ask(
        &mut self,
        git: GitVersion,
        command: Command,
        question: Question,
        names: &[u8],
    ) -> Result<Output, HostError> {
        let answers_both = git >= BATCH_COMMAND;
        let place = match question {
            Question::Content if !answers_both => &mut self.of_content,
            _ => &mut self.first,
        };
        // Whatever goes wrong below ends the reader, because nobody would know where its next answer begins.
        let mut reader = match place.take() {
            Some(reader) => reader,
            None => Reader::start(command, question, answers_both)?,
        };
        let input = reader.input(question, names);
        let (stdout, is_whole) = reader.converse(input, question, count(names))?;
        let status = if is_whole { 0 } else { reader.end()? };
        // Without its input it could answer everything and then end. It takes no other question.
        if is_whole && reader.stdin.is_some() {
            *place = Some(reader);
        }
        Ok(Output {
            status,
            stdout,
            stderr: Vec::new(),
        })
    }
}

#[derive(Debug)]
struct Reader {
    child: Child,
    /// None after a question that Git did not take whole.
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
    answers_both: bool,
}

impl Reader {
    fn start(
        mut command: Command,
        question: Question,
        answers_both: bool,
    ) -> Result<Reader, HostError> {
        match question {
            _ if answers_both => command.args(["cat-file", "--batch-command", "--buffer"]),
            // With `--buffer` this one would keep its answers until it ends.
            Question::Facts => command.args(["cat-file", "--batch-check"]),
            Question::Content => command.args(["cat-file", "--batch"]),
        };
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(HostError::io("start", "git"))?;
        Ok(Reader {
            stdin: child.stdin.take(),
            stdout: child.stdout.take().map(BufReader::new),
            child,
            answers_both,
        })
    }

    /// The question in the words of this reader.
    fn input(&self, question: Question, names: &[u8]) -> Vec<u8> {
        let word: &[u8] = match question {
            _ if !self.answers_both => b"",
            Question::Facts => b"info ",
            Question::Content => b"contents ",
        };
        let mut input = Vec::new();
        for name in lines(names) {
            input.extend_from_slice(word);
            input.extend_from_slice(name);
            input.push(b'\n');
        }
        if self.answers_both {
            input.extend_from_slice(b"flush\n");
        }
        input
    }

    /// Asks and reads the answers at the same time, so that no full pipe can stop both sides. False when Git ended before
    /// the last answer was whole.
    fn converse(
        &mut self,
        input: Vec<u8>,
        question: Question,
        count: usize,
    ) -> Result<(Vec<u8>, bool), HostError> {
        let (Some(mut stdin), Some(stdout)) = (self.stdin.take(), self.stdout.as_mut()) else {
            // The pipes are there from the start, and a reader without them is not asked again.
            let error = ErrorKind::BrokenPipe.into();
            return Err(HostError::io("write the input of", "git")(error));
        };
        // It owns the pipe. After a failure the pipe is closed and nobody waits for the thread: Git ends then.
        let writer = Builder::new()
            .spawn(move || stdin.write_all(&input).ok().map(|()| stdin))
            .map_err(HostError::io("start a thread for", "git"))?;
        let answers = read_answers(stdout, question, count, MAX_OUTPUT_BYTES)?;
        if answers.1 {
            self.stdin = writer.join().ok().flatten();
        }
        Ok(answers)
    }

    /// The status of a Git that ended by itself.
    fn end(&mut self) -> Result<i32, HostError> {
        let status = self
            .child
            .wait()
            .map_err(HostError::io("wait for", "git"))?;
        match status.signal() {
            Some(signal) => Err(HostError::Killed {
                program: "git".to_string(),
                signal,
            }),
            None => Ok(status.code().unwrap_or(-1)),
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // One that has nothing to do ends when its input does. Any other one is in the middle of an answer that nobody
        // wants. It writes nothing, so nothing can be left half done.
        if self.stdin.take().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

/// The lines of an input. The last one can lack its line feed.
fn lines(names: &[u8]) -> impl Iterator<Item = &[u8]> {
    let lines = names.split_inclusive(|byte| *byte == b'\n');
    lines.map(|line| line.strip_suffix(b"\n").unwrap_or(line))
}

fn count(names: &[u8]) -> usize {
    lines(names).count()
}

/// Reads as many answers: a line for each, and for an object whose content was asked for the content and a line feed after
/// it. False when the output ended before the last answer was whole.
fn read_answers(
    from: &mut impl BufRead,
    question: Question,
    count: usize,
    limit: u64,
) -> Result<(Vec<u8>, bool), HostError> {
    let failed = |error| HostError::io("read the output of", "git")(error);
    let too_large = || HostError::OutputTooLarge {
        program: "git".to_string(),
        limit,
    };
    let mut printed = Vec::new();
    for _ in 0..count {
        let start = printed.len();
        let room = limit.saturating_sub(start as u64);
        let mut some = from.by_ref().take(room.saturating_add(1));
        let line = some.read_until(b'\n', &mut printed).map_err(failed)? as u64;
        let room = room.checked_sub(line).ok_or_else(too_large)?;
        let line = printed.get(start..).unwrap_or_default();
        let Some(line) = line.strip_suffix(b"\n") else {
            return Ok((printed, false));
        };
        let size = content_after(line).filter(|_| question == Question::Content);
        let size = size.map_or(0, |size| size.saturating_add(1));
        if size > room {
            return Err(too_large());
        }
        let mut content = from.by_ref().take(size);
        if (content.read_to_end(&mut printed).map_err(failed)? as u64) < size {
            return Ok((printed, false));
        }
    }
    Ok((printed, true))
}

/// The size in `<id> <kind> <size>`. Any other line says that there is no object, and it can have the name that was asked
/// for in it, so all of it has to fit.
fn content_after(line: &[u8]) -> Option<u64> {
    let mut words = std::str::from_utf8(line).ok()?.split(' ');
    let (id, kind, size) = (words.next()?, words.next()?, words.next()?);
    let is_object =
        CommitId::new(id).is_some() && ["blob", "commit", "tag", "tree"].contains(&kind);
    let is_all = words.next().is_none();
    size.parse().ok().filter(|_| is_object && is_all)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789012345678901234567890123456789";

    fn read(
        question: Question,
        printed: &str,
        count: usize,
        limit: u64,
    ) -> Result<(usize, bool), HostError> {
        let mut from = printed.as_bytes();
        let (answers, is_whole) = read_answers(&mut from, question, count, limit)?;
        assert!(printed.as_bytes().starts_with(&answers));
        assert_eq!(from.len() + answers.len(), printed.len(), "nothing is lost");
        Ok((answers.len(), is_whole))
    }

    // REQ-NFR-005, REQ-NFR-008: an answer ends where its object ends, whatever is in the object, and a name that is asked for
    // can look like an answer.
    #[test]
    fn an_answer_ends_where_the_next_one_begins() {
        let object = format!("{ID} blob 4\na\n{{}}\n");
        let missing = format!("{ID} blob 5 missing\n");
        let two = format!("{object}{missing}{object}");
        let content = |count| read(Question::Content, &two, count, 1_000).unwrap();
        assert_eq!(content(0), (0, true));
        assert_eq!(content(1), (object.len(), true));
        assert_eq!(content(2), ((object + &missing).len(), true));
        assert_eq!(content(3), (two.len(), true));
        // Git ended before the last answer, or within one.
        assert_eq!(content(4), (two.len(), false));
        for end in 1..two.len() {
            let answers = read(Question::Content, &two[..end], 3, 1_000).unwrap();
            assert_eq!(answers, (end, false));
        }
        // Without the content an answer is a line.
        let line = format!("{ID} blob 5\n");
        let facts = read(Question::Facts, &line.repeat(3), 2, 1_000).unwrap();
        assert_eq!(facts, (2 * line.len(), true));
        for other in [
            "x blob 5\n".to_string(),
            format!("{ID} word 5\n"),
            format!("{ID} blob x\n"),
            format!("{ID} submodule\n"),
        ] {
            let answers = read(Question::Content, &format!("{other}abcde\n"), 1, 1_000);
            assert_eq!(answers.unwrap(), (other.len(), true));
        }
    }

    // REQ-NFR-008: no more is kept than a program may write, however it is spread over the answers, and an object that is
    // larger is not begun.
    #[test]
    fn the_answers_together_have_a_limit() {
        let one = format!("{ID} blob 5\nabcde\n");
        let two = one.repeat(2);
        let all = two.len() as u64;
        assert_eq!(
            read(Question::Content, &two, 2, all).unwrap(),
            (two.len(), true)
        );
        // Too little for the content, for the line feed after it, or for the line of the second.
        for limit in [all - 1, all - 6, all - 7, all - 20, 0] {
            let error = read(Question::Content, &two, 2, limit).unwrap_err();
            let program = "git".to_string();
            assert_eq!(error, HostError::OutputTooLarge { program, limit });
        }
        let huge = format!("{ID} blob {}\n", u64::MAX);
        assert!(read(Question::Content, &huge, 1, 1_000).is_err());
    }
}
