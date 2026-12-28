//! Running a program to its end.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, Stdio};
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

/// How often it is asked whether a program has ended that can wait for a person.
const STEP: Duration = Duration::from_millis(5);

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
    let status = match status.signal() {
        // The reader that went is not this process, which has read all of the output. It is a program that this one talked
        // to, such as Git's helper for a remote. So this one failed, and what was written as errors says why.
        Some(SIGPIPE) => LOST_ITS_READER,
        Some(signal) => {
            return Err(HostError::Killed {
                program: program.to_string(),
                signal,
            });
        }
        None => status.code().unwrap_or(-1),
    };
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
