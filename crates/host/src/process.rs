//! Running a program to its end.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread::{Builder, JoinHandle, sleep};
use std::time::{Duration, Instant};

use crate::{HostError, Output};

/// The most bytes a program may write to standard output: 256 MiB. The largest limit for a transcript that
/// can be configured is 1 MiB less, which leaves room for what Git prints around it, and the records of a ledger of
/// 100,000 links take about 50 MiB.
pub const MAX_OUTPUT_BYTES: u64 = 256 * 1024 * 1024;

/// How much of standard error is kept.
const MAX_STDERR_BYTES: u64 = 64 * 1024;

/// The signal for a program that writes where nobody reads any more.
const SIGPIPE: i32 = 13;

/// The exit status that a shell gives for a program that this signal ended.
const LOST_ITS_READER: i32 = 128 + SIGPIPE;

/// How often it is asked whether a program has ended that can wait for a person or for ever.
const STEP: Duration = Duration::from_millis(5);

/// The most that is read of the answer of a program that has only some time. It is a few paths.
const MAX_SHORT_BYTES: usize = 64 * 1024;

/// How long it is waited for the end of the programs that were killed. Each that can end does so at once.
const TIME_TO_END: Duration = Duration::from_millis(100);

/// Kills the processes and groups that it is given. Most shells need the `--` before a group. That of busybox takes it for a
/// process that is not there, so the shell is asked first, about itself.
const KILL: &str = "if kill -s 0 -- $$; then kill -s KILL -- \"$@\"; else kill -s KILL \"$@\"; fi";

/// What to do once when a program is still at work after some time.
pub(crate) struct Late<'a> {
    pub(crate) after: Duration,
    pub(crate) tell: &'a mut dyn FnMut(),
}

/// Runs `command` with `stdin` as its input and gives what it wrote. When there is no answer the program
/// is ended before this returns.
pub(crate) fn capture(command: Command, program: &str, stdin: &[u8]) -> Result<Output, HostError> {
    let mut stdout = Vec::new();
    let ended = capture_into(command, program, stdin, Lent::Nothing, None, &mut stdout)?;
    Ok(ended.with(stdout))
}

/// How a program ended whose output is somewhere else.
pub(crate) struct Ended {
    pub(crate) status: i32,
    pub(crate) stderr: Vec<u8>,
}

impl Ended {
    pub(crate) fn with(self, stdout: Vec<u8>) -> Output {
        Output {
            status: self.status,
            stdout,
            stderr: self.stderr,
        }
    }
}

/// An open file that a program gets in the place of one of its streams, to hold it as long as it runs.
pub(crate) enum Lent {
    Nothing,
    /// As its standard input. The file is empty, and the program gets no other input.
    Input(File),
    /// As its standard error. What the program writes there is lost.
    Errors(File),
    /// As its standard output. What the program writes there is in the file, and nobody waits for others that have it too.
    Output(File),
}

/// The same for a program that is lent a file or can wait for a person, and what it writes takes the place of what is in
/// `stdout`.
pub(crate) fn capture_into(
    mut command: Command,
    program: &str,
    stdin: &[u8],
    lent: Lent,
    late: Option<Late<'_>>,
    stdout: &mut Vec<u8>,
) -> Result<Ended, HostError> {
    stdout.clear();
    let given = if stdin.is_empty() {
        Stdio::null()
    } else {
        Stdio::piped()
    };
    let (input, output, errors) = match lent {
        Lent::Nothing => (given, Stdio::piped(), Stdio::piped()),
        Lent::Input(file) => (Stdio::from(file), Stdio::piped(), Stdio::piped()),
        Lent::Errors(file) => (given, Stdio::piped(), Stdio::from(file)),
        Lent::Output(file) => (given, Stdio::from(file), Stdio::piped()),
    };
    let mut child = command
        .stdin(input)
        .stdout(output)
        .stderr(errors)
        .spawn()
        .map_err(HostError::io("start", program))?;
    let ended = converse(&mut child, program, stdin, late, stdout);
    if ended.is_err() {
        // It may have ended already; then there is nothing to do.
        let _ = child.kill();
        let _ = child.wait();
    }
    ended
}

/// Writes the input and reads both outputs at the same time, so that no full pipe can stop both sides.
/// The threads own what they use: after a failure nobody waits for them.
fn converse(
    child: &mut Child,
    program: &str,
    stdin: &[u8],
    late: Option<Late<'_>>,
    stdout: &mut Vec<u8>,
) -> Result<Ended, HostError> {
    let failed = |operation| HostError::io(operation, program);

    let writer = match child.stdin.take() {
        Some(mut pipe) => {
            let input = stdin.to_vec();
            Some(start(move || pipe.write_all(&input)).map_err(failed("start a thread for"))?)
        }
        None => None,
    };
    let reader = match child.stderr.take() {
        Some(pipe) => Some(start(move || read_start(pipe)).map_err(failed("start a thread for"))?),
        None => None,
    };

    if let Some(late) = late {
        tell_when_late(child, late).map_err(failed("wait for"))?;
    }
    if let Some(pipe) = child.stdout.take() {
        pipe.take(MAX_OUTPUT_BYTES.saturating_add(1))
            .read_to_end(stdout)
            .map_err(failed("read the output of"))?;
    }
    if stdout.len() as u64 > MAX_OUTPUT_BYTES {
        return Err(HostError::OutputTooLarge {
            program: program.to_string(),
            limit: MAX_OUTPUT_BYTES,
        });
    }

    let status = child.wait().map_err(failed("wait for"))?;
    let status = number_of(status, program)?;
    match finish(writer) {
        // A program may end without reading all of its input. Its status is then the answer.
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {}
        written => written.map_err(failed("write the input of"))?,
    }
    Ok(Ended {
        status,
        stderr: finish(reader).map_err(failed("read the errors of"))?,
    })
}

/// The exit status of a program that has read and written all that it was to.
fn number_of(status: ExitStatus, program: &str) -> Result<i32, HostError> {
    match status.signal() {
        // The reader that went is not this process, which has read all of the output. It is a program that this one talked
        // to, such as Git's helper for a remote. So this one failed, and what was written as errors says why.
        Some(SIGPIPE) => Ok(LOST_ITS_READER),
        Some(signal) => Err(HostError::Killed {
            program: program.to_string(),
            signal,
        }),
        None => Ok(status.code().unwrap_or(-1)),
    }
}

/// Runs the commands beside each other, without an input, and gives what each wrote to standard output, in their order. They
/// have `time` together: whichever has not ended by then has failed, and is ended with what it started.
///
/// A program can be where no signal reaches it, in a directory of a network that is gone, and it may never end. So nothing
/// here waits for one without a limit, or leaves a thread behind that does. A command must not name a working directory that
/// can be such a place, because to start it waits until it is there: the program is to go there itself. Then it has no file
/// of this process open but its own end of the socket.
pub(crate) fn capture_each(
    commands: Vec<Command>,
    program: &str,
    time: Duration,
) -> Vec<Result<Output, HostError>> {
    let end = Instant::now() + time;
    let start = |command| Timed::start(command, program);
    let mut started: Vec<_> = commands.into_iter().map(start).collect();
    // To wait for one costs the others nothing: they go on, and one that has ended by the end of the time has answered.
    let answer = |timed: &mut Result<Timed, HostError>| match timed {
        Ok(timed) => timed.answer(program, end),
        Err(error) => Err(error.clone()),
    };
    let answers = started.iter_mut().map(answer).collect();
    end_all(started.into_iter().flatten().map(|timed| timed.child));
    answers
}

/// A program at work that has only some time.
struct Timed {
    child: Child,
    /// Its standard output. A pipe cannot be read with a limit of time, and a socket can.
    output: UnixStream,
}

/// What there was to read.
#[derive(PartialEq, Eq)]
enum Got {
    Something,
    Nothing,
    TheEnd,
}

impl Timed {
    /// Starts it in a group of its own, so that it can be ended with what it started.
    fn start(mut command: Command, program: &str) -> Result<Timed, HostError> {
        let sockets = || {
            let (output, written) = UnixStream::pair()?;
            output.set_read_timeout(Some(STEP))?;
            Ok((output, OwnedFd::from(written)))
        };
        let (output, written) = sockets().map_err(HostError::io("make a socket for", program))?;
        // The other end goes with the command here, so that the output ends with the program.
        let child = command
            .stdin(Stdio::null())
            .stdout(written)
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(HostError::io("start", program))?;
        Ok(Timed { child, output })
    }

    /// What it wrote and how it ended, if it has ended by `end`. A program that it left behind can hold the output open:
    /// nobody waits for that one.
    fn answer(&mut self, program: &str, end: Instant) -> Result<Output, HostError> {
        let failed = |operation| HostError::io(operation, program);
        let mut stdout = Vec::new();
        let mut pause = Duration::from_micros(50);
        let status = loop {
            if let Some(status) = self.child.try_wait().map_err(failed("wait for"))? {
                break status;
            }
            if Instant::now() >= end {
                return Err(failed("wait for")(ErrorKind::TimedOut.into()));
            }
            // Mostly it ends with its output, a moment later.
            if self.read(program, &mut stdout)? == Got::TheEnd {
                sleep(pause);
                pause = STEP.min(pause * 2);
            }
        };
        // All that it wrote is there now.
        let all = self.output.set_nonblocking(true);
        all.map_err(failed("read the output of"))?;
        while self.read(program, &mut stdout)? == Got::Something {}
        Ok(Output {
            status: number_of(status, program)?,
            stdout,
            stderr: Vec::new(),
        })
    }

    /// Adds the next part of what it wrote to `stdout`, and waits for it no longer than the socket says.
    fn read(&mut self, program: &str, stdout: &mut Vec<u8>) -> Result<Got, HostError> {
        let mut part = [0; 4096];
        match self.output.read(&mut part) {
            Ok(0) => return Ok(Got::TheEnd),
            Ok(length) => stdout.extend_from_slice(&part[..length]),
            Err(error) => match error.kind() {
                ErrorKind::WouldBlock | ErrorKind::TimedOut => return Ok(Got::Nothing),
                // Somebody asks again.
                ErrorKind::Interrupted => {}
                _ => return Err(HostError::io("read the output of", program)(error)),
            },
        }
        match stdout.len() > MAX_SHORT_BYTES {
            true => Err(HostError::OutputTooLarge {
                program: program.to_string(),
                limit: MAX_SHORT_BYTES as u64,
            }),
            false => Ok(Got::Something),
        }
    }
}

/// Ends those of the programs that are still at work, each with its group. One that cannot end is left to the system, which
/// ends it as soon as it can.
fn end_all(children: impl Iterator<Item = Child>) {
    let mut children: Vec<Child> = children.collect();
    children.retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_))));
    if children.is_empty() {
        return;
    }
    // Nobody asks for the status of one before its group was killed: until then its number is given to no other process.
    let mut groups = Vec::new();
    for child in &mut children {
        let _ = child.kill();
        groups.push(format!("-{}", child.id()));
    }
    let mut kill = Command::new("/bin/sh");
    kill.args(["-c", KILL, "sh"]).args(groups);
    kill.env_clear().current_dir("/");
    kill.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut kill = kill.spawn();
    let end = Instant::now() + TIME_TO_END;
    for child in kill.iter_mut().chain(&mut children) {
        while matches!(child.try_wait(), Ok(None)) && Instant::now() < end {
            sleep(Duration::from_millis(1));
        }
    }
}

/// Waits for the end of `child`, but no longer than until it is late, which is told then. Nothing is told of one that has
/// ended.
fn tell_when_late(child: &mut Child, late: Late<'_>) -> io::Result<()> {
    let start = Instant::now();
    loop {
        // The time is taken first: whoever is late is asked once more whether it has ended.
        let left = late.after.saturating_sub(start.elapsed());
        if child.try_wait()?.is_some() {
            return Ok(());
        }
        if left.is_zero() {
            (late.tell)();
            return Ok(());
        }
        sleep(left.min(STEP));
    }
}

/// The start of what `pipe` gives. The rest is read and dropped, so that the program is not stopped.
fn read_start(mut pipe: impl Read) -> io::Result<Vec<u8>> {
    let mut start = Vec::new();
    pipe.by_ref()
        .take(MAX_STDERR_BYTES)
        .read_to_end(&mut start)?;
    io::copy(&mut pipe, &mut io::sink())?;
    Ok(start)
}

type Job<T> = JoinHandle<io::Result<T>>;

fn start<T: Send + 'static>(
    job: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<Job<T>> {
    Builder::new().spawn(job)
}

fn finish<T: Default>(job: Option<Job<T>>) -> io::Result<T> {
    match job {
        Some(job) => job
            .join()
            .unwrap_or_else(|_| Err(io::ErrorKind::Other.into())),
        None => Ok(T::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-LEDGER-004: it is told of a program at work, once, and never of one that has ended, however late that was.
    #[test]
    fn only_a_program_at_work_is_late() {
        let count = |child: &mut Child, after| {
            let mut told = 0;
            let tell = &mut || told += 1;
            tell_when_late(child, Late { after, tell }).unwrap();
            told
        };
        let start = |program: &str| {
            let mut command = Command::new(program);
            command.stdin(Stdio::piped()).stdout(Stdio::null());
            command.spawn().unwrap()
        };
        // It ends with its input.
        let mut child = start("cat");
        assert_eq!(count(&mut child, Duration::ZERO), 1);
        assert_eq!(count(&mut child, STEP * 3), 1);
        drop(child.stdin.take());
        let hour = Duration::from_secs(3600);
        assert_eq!(count(&mut child, hour), 0);
        assert_eq!(count(&mut child, Duration::ZERO), 0);
        assert!(child.wait().unwrap().success());
    }
}
