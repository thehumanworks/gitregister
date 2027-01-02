//! Looking at paths that somebody else wrote: those in a transcript, and those that an agent names.
//!
//! Such a path can lead into a file system that never answers, as that of a network that is gone. The system then holds the
//! thread that looks, for no signal and no limit, and a process with such a thread keeps its open files, and so the lock of
//! the store, after it was ended (tried on Linux). So another process looks: this program, called with [`LOOK_AT_PATHS`].
//! It is given nothing of this one but its end of a socket. When it does not answer in time it is killed and left to the
//! system, and another one goes on with the paths behind.

use std::collections::BTreeSet;
use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Condvar, Mutex};
use std::thread;
use std::time::Duration;

use crate::process::kill_all;
use crate::{Look, files};

/// The argument with which this program looks at paths and does nothing else. It is no command: nobody types it.
pub const LOOK_AT_PATHS: &str = "look-at-paths";

/// The first line that it writes. Whatever else is started in its place does not write it.
const READY: &[u8] = b"gitregister looks 1";

/// In how many steps the first path that does not answer is waited for. A wait is counted in steps and not by a clock, so
/// that a program that was stopped with this one, by Ctrl-Z, is not late when both go on. An answer within one step costs nothing.
const STEPS: u32 = 20;

/// The most bytes that are asked before the answers are read, so that they fit into every socket and the two never wait for
/// each other.
const MAX_QUESTIONS: usize = 4 * 1024;

/// No system looks at a path as long as this.
const MAX_PATH: usize = 4096;

/// How long an answer is kept back, so that many go out together. Most go out before, when no other question is there.
const PAUSE: Duration = Duration::from_millis(5);

/// Answers for each line, which is a path, what is there, until there are no more.
pub fn answer_looks(questions: impl Read, answers: impl Write + Send) -> io::Result<()> {
    answer(questions, answers, look)
}

/// The same with another way to look. Every answer goes out while the next look goes on, however long that takes: whoever
/// asked has to see at which path it stays.
fn answer(
    questions: impl Read,
    answers: impl Write + Send,
    look: impl Fn(&str) -> Look,
) -> io::Result<()> {
    let out = Mutex::new(Out {
        lines: [READY, b"\n"].concat(),
        answers,
        is_over: false,
    });
    let is_more = Condvar::new();
    let locked = || out.lock().map_err(|_| io::Error::from(ErrorKind::Other));
    thread::scope(|scope| {
        scope.spawn(|| {
            while let Ok(out) = locked() {
                let is_idle = |out: &mut Out<_>| out.lines.is_empty() && !out.is_over;
                match is_more.wait_while(out, is_idle) {
                    Ok(out) if !out.is_over => drop(out),
                    _ => return,
                }
                thread::sleep(PAUSE);
                if !locked().is_ok_and(|mut out| out.flush().is_ok()) {
                    return;
                }
            }
        });
        let answered = answer_all(questions, look, |line| {
            let mut out = locked()?;
            match line {
                Some(line) if out.lines.is_empty() => {
                    out.lines = line;
                    is_more.notify_one();
                }
                Some(mut line) => out.lines.append(&mut line),
                None => out.flush()?,
            }
            Ok(())
        });
        if let Ok(mut out) = out.lock() {
            out.is_over = true;
        }
        is_more.notify_one();
        answered
    })
}

/// Gives each answer to `say`, and none when it is time to send them because the next question is not there yet.
fn answer_all(
    questions: impl Read,
    look: impl Fn(&str) -> Look,
    mut say: impl FnMut(Option<Vec<u8>>) -> io::Result<()>,
) -> io::Result<()> {
    let mut questions = BufReader::new(questions);
    let mut question = Vec::new();
    loop {
        if questions.buffer().is_empty() {
            say(None)?;
        }
        question.clear();
        if questions.read_until(b'\n', &mut question)? == 0 {
            return Ok(());
        }
        let path = question.strip_suffix(b"\n").unwrap_or(&question);
        say(Some(match look(&unescape(path)) {
            Look::At(found) => line("@", &found),
            Look::Link(target) => line(">", &target),
            Look::Missing | Look::Silent => line("-", ""),
        }))?;
    }
}

/// What the program that looks has to say.
struct Out<W> {
    /// The answers that are not written yet.
    lines: Vec<u8>,
    answers: W,
    /// Whether there are no more questions.
    is_over: bool,
}

impl<W: Write> Out<W> {
    fn flush(&mut self) -> io::Result<()> {
        self.answers.write_all(&self.lines)?;
        self.lines.clear();
        self.answers.flush()
    }
}

fn look(path: &str) -> Look {
    let at = Path::new(path);
    match files::resolve(at, path) {
        Ok(found) => Look::At(found),
        Err(_) => files::read_link(at, path).map_or(Look::Missing, Look::Link),
    }
}

/// What an answer says, or none for one that this program does not write.
fn read(answer: &[u8]) -> Option<Look> {
    match answer {
        [b'@', found @ ..] => Some(Look::At(unescape(found))),
        [b'>', target @ ..] => Some(Look::Link(unescape(target))),
        b"-" => Some(Look::Missing),
        _ => None,
    }
}

/// A line with this sign at its start and then a path, which has no other line end in it.
fn line(sign: &str, path: &str) -> Vec<u8> {
    let mut line = Vec::with_capacity(sign.len() + path.len() + 1);
    line.extend_from_slice(sign.as_bytes());
    for byte in path.bytes() {
        match byte {
            b'\n' => line.extend_from_slice(b"\\n"),
            b'\\' => line.extend_from_slice(b"\\\\"),
            byte => line.push(byte),
        }
    }
    line.push(b'\n');
    line
}

fn unescape(line: &[u8]) -> String {
    let mut path = Vec::with_capacity(line.len());
    let mut bytes = line.iter();
    while let Some(byte) = bytes.next() {
        path.push(match byte {
            b'\\' if bytes.next() == Some(&b'n') => b'\n',
            byte => *byte,
        });
    }
    // Both ends write text.
    String::from_utf8_lossy(&path).into_owned()
}

/// The looks of one command.
#[derive(Debug)]
pub(crate) struct Looks {
    helper: Option<Helper>,
    /// Whether a helper has answered in this command.
    had_helper: bool,
    /// Whether none can be started. Then this process looks itself.
    is_alone: bool,
    /// How many steps the command waits at most from here on, for all paths together.
    left: u32,
    /// The places that did not answer. Nothing there or below is looked at again.
    silent: Vec<String>,
    /// The directories in which a name was answered.
    lively: BTreeSet<String>,
}

impl Default for Looks {
    fn default() -> Looks {
        Looks {
            helper: None,
            had_helper: false,
            is_alone: false,
            left: 2 * STEPS,
            silent: Vec::new(),
            lively: BTreeSet::new(),
        }
    }
}

impl Looks {
    /// Looks at each of the paths. The first that does not answer is waited for for `time`, and every further one for half of
    /// the time that is left of twice as much. So a command waits for no more than that, a second place that is gone has its
    /// time too, and what is asked after them is still answered. `program` is this program with [`LOOK_AT_PATHS`].
    pub(crate) fn ask(
        &mut self,
        paths: &[&str],
        time: Duration,
        program: impl Fn() -> Command,
    ) -> Vec<Look> {
        let mut looks = Vec::with_capacity(paths.len());
        // Each turn adds a look, but for the one that finds out that this process is alone.
        while let Some(&path) = paths.get(looks.len()) {
            if self.left == 0 || self.is_silent(path) {
                looks.push(Look::Silent);
                continue;
            }
            if path.len() >= MAX_PATH {
                looks.push(Look::Missing);
                continue;
            }
            if self.is_alone {
                looks.push(look(path));
                continue;
            }
            let helper = match self.helper.take() {
                Some(helper) => Ok(helper),
                None => Helper::start(program(), time / STEPS, &mut self.left),
            };
            let mut helper = match helper {
                Ok(helper) => helper,
                Err(End::Gone) if !self.had_helper => {
                    self.is_alone = true;
                    continue;
                }
                // There can be a place that does not answer, so this process does not look itself.
                Err(_) => {
                    self.left = 0;
                    continue;
                }
            };
            self.had_helper = true;

            let from = looks.len();
            let can_be_asked = |path: &&str| path.len() < MAX_PATH && !self.is_silent(path);
            let mut questions = Vec::new();
            let mut count = 0;
            for path in paths[from..].iter().take_while(|path| can_be_asked(path)) {
                let mut question = line("", path);
                if count > 0 && questions.len() + question.len() > MAX_QUESTIONS {
                    break;
                }
                questions.append(&mut question);
                count += 1;
            }
            let end = helper.converse(&questions, count, &mut self.left, &mut looks);
            for path in &paths[from..looks.len()] {
                let above = above(path);
                if !self.lively.contains(above) {
                    self.lively.insert(above.to_string());
                }
            }
            match end {
                End::Answered => self.helper = Some(helper),
                End::Late => self.close(paths[looks.len()]),
                // Something ended it at this path, which is not known then. The next one goes on behind it.
                End::Gone => {
                    self.left = self.left.saturating_sub(1);
                    looks.push(Look::Silent);
                }
            }
        }
        looks
    }

    fn is_silent(&self, path: &str) -> bool {
        let is_there = |place: &String| {
            let below = path.strip_prefix(place.as_str());
            below.is_some_and(|below| below.is_empty() || below.starts_with('/'))
        };
        self.silent.iter().any(is_there)
    }

    /// Notes that a path did not answer. When it is the second one in a directory in which none has, the directory is what is
    /// silent: every other name in it would have to be waited for too. A name that did answer shows that only the paths
    /// themselves are, as places where something else is mounted.
    fn close(&mut self, path: &str) {
        let directory = above(path);
        let is_second = self.silent.iter().any(|one| above(one) == directory);
        if is_second && !directory.is_empty() && !self.lively.contains(directory) {
            self.silent.push(directory.to_string());
        }
        self.silent.push(path.to_string());
    }
}

/// The directory of an absolute path. It is empty for a name in the root.
fn above(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(above, _)| above)
}

/// How a conversation with the helper ended.
#[derive(Debug, PartialEq, Eq)]
enum End {
    /// Every path has its answer.
    Answered,
    /// The next one gave none in time.
    Late,
    /// The helper ended, or wrote what it never writes.
    Gone,
}

/// The process that looks.
#[derive(Debug)]
struct Helper {
    child: Child,
    socket: UnixStream,
    /// What it wrote and nobody has read yet, from `at` on.
    written: Vec<u8>,
    at: usize,
}

impl Helper {
    /// Starts it, and waits at most `left` steps until it is ready to look, which are taken from `left`. It is `Gone` when it
    /// cannot be started or is another program.
    fn start(command: Command, step: Duration, left: &mut u32) -> Result<Helper, End> {
        let mut helper = Helper::spawn(command, step).map_err(|_| End::Gone)?;
        let (line, waited) = helper.next(*left)?;
        *left = left.saturating_sub(waited);
        match line == READY {
            true => Ok(helper),
            false => Err(End::Gone),
        }
    }

    fn spawn(mut command: Command, step: Duration) -> io::Result<Helper> {
        let (socket, other) = UnixStream::pair()?;
        // A pipe cannot be read with a limit of time, and a socket can.
        socket.set_read_timeout(Some(step))?;
        socket.set_write_timeout(Some(step * STEPS))?;
        // The other end goes with the command here, so that it is noticed when the program ends.
        let child = command
            .current_dir("/")
            .stdin(OwnedFd::from(other.try_clone()?))
            .stdout(OwnedFd::from(other))
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Helper {
            child,
            socket,
            written: Vec::new(),
            at: 0,
        })
    }

    /// Asks the questions and adds the answers, `count` of both, to `looks`. It waits at most `left` steps for all of them,
    /// and for one at most half of what is left, and takes from `left` what it waited.
    fn converse(
        &mut self,
        questions: &[u8],
        count: usize,
        left: &mut u32,
        looks: &mut Vec<Look>,
    ) -> End {
        if self.socket.write_all(questions).is_err() {
            return End::Gone;
        }
        for _ in 0..count {
            let most = left.div_ceil(2);
            match self.next(most) {
                Ok((answer, waited)) => {
                    let Some(look) = read(&answer) else {
                        return End::Gone;
                    };
                    looks.push(look);
                    *left = left.saturating_sub(waited);
                }
                Err(end) => {
                    *left = left.saturating_sub(most);
                    return end;
                }
            }
        }
        End::Answered
    }

    /// The next line that it writes, without its end, and in how many steps it came, which are fewer than `most`.
    fn next(&mut self, most: u32) -> Result<(Vec<u8>, u32), End> {
        let mut waited = 0;
        let mut part = [0; 16 * 1024];
        loop {
            let written = &self.written[self.at..];
            if let Some(length) = written.iter().position(|byte| *byte == b'\n') {
                let line = written[..length].to_vec();
                self.at += length + 1;
                return Ok((line, waited));
            }
            self.written.drain(..self.at);
            self.at = 0;
            match self.socket.read(&mut part) {
                Ok(0) => return Err(End::Gone),
                Ok(length) => self.written.extend_from_slice(&part[..length]),
                Err(error) => match error.kind() {
                    ErrorKind::Interrupted => {}
                    ErrorKind::WouldBlock | ErrorKind::TimedOut => {
                        waited += 1;
                        if waited >= most {
                            return Err(End::Late);
                        }
                    }
                    _ => return Err(End::Gone),
                },
            }
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        // It writes nothing but answers, so nothing can be left half done.
        kill_all([&mut self.child].into_iter());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};

    use super::*;

    // REQ-PRIV-004: a name can hold every character, and a line only one name.
    #[test]
    fn a_line_has_every_name() {
        for path in [
            "",
            "/",
            "/a b",
            "/\n",
            "/\\",
            "/\\n\n\\\n",
            "/\u{fc}/\r\t\\\\n",
            "\n\n",
        ] {
            let line = line("@", path);
            let (end, rest) = line.split_last().unwrap();
            assert_eq!(*end, b'\n');
            assert!(!rest.contains(&b'\n'), "{path:?}");
            assert_eq!(read(rest), Some(Look::At(path.to_string())));
        }
        assert_eq!(read(b">x\\ny"), Some(Look::Link("x\ny".to_string())));
        assert_eq!(read(b"-"), Some(Look::Missing));
        for other in [&b""[..], b"-x", b"x", b"gitregister looks 1"] {
            assert_eq!(read(other), None);
        }
    }

    /// An end of a stream that gives what is written to the test.
    struct Written(Sender<Vec<u8>>);

    impl Write for Written {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let _ = self.0.send(bytes.to_vec());
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// What is written until there are so many lines.
    fn lines(written: &Receiver<Vec<u8>>, count: usize) -> String {
        let mut bytes = Vec::new();
        while bytes.iter().filter(|byte| **byte == b'\n').count() < count {
            bytes.extend(written.recv_timeout(Duration::from_secs(60)).unwrap());
        }
        String::from_utf8(bytes).unwrap()
    }

    // REQ-CAPTURE-008: the answers before a look that does not end are there while it goes on, although all questions came at once.
    #[test]
    fn what_was_answered_is_said_while_a_look_goes_on() {
        let (sender, written) = channel();
        let (end, is_over) = channel::<()>();
        let is_over = Mutex::new(is_over);
        thread::scope(|scope| {
            let answering = scope.spawn(|| {
                let look = |path: &str| match path {
                    "/dead" => is_over
                        .lock()
                        .unwrap()
                        .recv()
                        .map_or(Look::Silent, |()| Look::Missing),
                    path => Look::At(path.to_string()),
                };
                answer(&b"/a\n/b\n/dead\n/c"[..], Written(sender), look)
            });
            assert_eq!(lines(&written, 3), "gitregister looks 1\n@/a\n@/b\n");
            end.send(()).unwrap();
            assert_eq!(lines(&written, 2), "-\n@/c\n");
            assert!(answering.join().unwrap().is_ok());
        });
    }
}
