//! Running a program to its end.

mod fetch;
#[cfg(test)]
mod fetch_tests;
mod reflog;
mod summaries;

use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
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

/// How long the caller waits for programs that were killed.
const TIME_TO_END: Duration = Duration::from_millis(100);

/// A killed program can take several turns of the scheduler to exit under load. Only the
/// background thread has this extra time. It too must stop if a mount never answers.
const TIME_TO_REAP: Duration = Duration::from_secs(1);

const REAP_STEP: Duration = Duration::from_millis(1);

/// What to do once when a program is still at work after some time.
pub(crate) struct Late<'a> {
    pub(crate) after: Duration,
    pub(crate) tell: &'a mut dyn FnMut(),
}

/// A bound only on fetching into the store. Never take the terminal away from an interactive Git.
pub(crate) struct Fetch {
    pub(crate) time: Duration,
    pub(crate) foreground: bool,
}

/// Runs `command` with `stdin` as its input and gives what it wrote. When there is no answer the program
/// is ended before this returns.
pub(crate) fn capture(command: Command, program: &str, stdin: &[u8]) -> Result<Output, HostError> {
    let mut stdout = Vec::new();
    let ended = capture_into(
        command,
        program,
        stdin,
        Lent::Nothing,
        None,
        (Capture::All, &mut stdout),
        None,
    )?;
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
    /// A complete stream on standard input, with the store lock, when held, on standard error (D31).
    Import {
        input: File,
        lock: Option<File>,
    },
    /// As its standard error. What the program writes there is lost.
    Errors(File),
    /// As its standard output. What the program writes there is in the file, and nobody waits for others that have it too.
    Output(File),
}

/// Only these two Git outputs contain repeated first lines of commit messages that we can discard as we read.
pub(crate) enum Capture {
    All,
    Blame,
    Actions,
}

/// The same for a program that is lent a file or can wait for a person, and what it writes takes the place of what is in
/// `stdout`.
pub(crate) fn capture_into(
    mut command: Command,
    program: &str,
    stdin: &[u8],
    lent: Lent,
    late: Option<Late<'_>>,
    (capture, stdout): (Capture, &mut Vec<u8>),
    fetch: Option<Fetch>,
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
        Lent::Import { input, lock } => (
            Stdio::from(input),
            Stdio::piped(),
            lock.map_or_else(Stdio::piped, Stdio::from),
        ),
        Lent::Errors(file) => (given, Stdio::piped(), Stdio::from(file)),
        Lent::Output(file) => (given, Stdio::from(file), Stdio::piped()),
    };
    command.stdin(input).stdout(output).stderr(errors);
    if let Some(bound) = fetch {
        return fetch::run(command, stdin, stdout, bound);
    }
    let mut child = command.spawn().map_err(HostError::io("start", program))?;
    let ended = converse(&mut child, program, stdin, late, capture, stdout);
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
    capture: Capture,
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
    let mut count = 0;
    if let Some(pipe) = child.stdout.take() {
        let mut input = pipe.take(MAX_OUTPUT_BYTES.saturating_add(1));
        count = match capture {
            Capture::All => input.read_to_end(stdout),
            Capture::Blame => summaries::skip(input, stdout),
            Capture::Actions => reflog::actions(input, stdout),
        }
        .map_err(failed("read the output of"))?;
    }
    if count as u64 > MAX_OUTPUT_BYTES {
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

/// Runs the commands beside each other, without an input, and gives what each wrote to standard output, in their order. All
/// run at once: the caller limits how many. They have `time` together: whichever has not ended by then has failed, and is
/// killed.
///
/// A program can be where no signal reaches it, in a directory of a network that is gone, and it may never end. So nothing
/// here waits for one without a limit, or leaves a thread behind that does. A command must not name a working directory that
/// can be such a place, because to start it waits until it is there: the program is to go there itself. Then it has no file
/// of this process open but its own end of the socket.
///
/// They stay in the process group of this process, so that whoever ends that ends them too. What one of them started itself
/// is not killed. A `git rev-parse` starts nothing.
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
    kill_all(started.into_iter().flatten().map(|timed| timed.child));
    answers
}

/// A program at work that has only some time.
struct Timed {
    child: Child,
    /// Its standard output. A pipe cannot be read with a limit of time, and a socket can.
    output: UnixStream,
}

impl Timed {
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
            .spawn()
            .map_err(HostError::io("start", program))?;
        Ok(Timed { child, output })
    }

    /// What it wrote and how it ended, if it has ended by `end`.
    fn answer(&mut self, program: &str, end: Instant) -> Result<Output, HostError> {
        let failed = |operation| HostError::io(operation, program);
        let mut stdout = Vec::new();
        let mut part = [0; 4096];
        let mut pause = Duration::from_micros(50);
        loop {
            let status = self.child.try_wait().map_err(failed("wait for"))?;
            if status.is_some() {
                // All that it wrote is there now. A program that it left behind can hold the output open: nobody waits
                // for that one.
                let at_once = self.output.set_nonblocking(true);
                at_once.map_err(failed("read the output of"))?;
            } else if Instant::now() >= end {
                return Err(failed("wait for")(ErrorKind::TimedOut.into()));
            }
            let length = match self.output.read(&mut part) {
                Ok(length) => Some(length),
                Err(error) => match error.kind() {
                    ErrorKind::Interrupted => continue,
                    ErrorKind::WouldBlock | ErrorKind::TimedOut => None,
                    _ => return Err(failed("read the output of")(error)),
                },
            };
            match (length, status) {
                (Some(length @ 1..), _) => stdout.extend_from_slice(&part[..length]),
                (_, Some(status)) => {
                    return Ok(Output {
                        status: number_of(status, program)?,
                        stdout,
                        stderr: Vec::new(),
                    });
                }
                // Mostly it ends with its output, a moment later.
                (Some(_), None) => {
                    sleep(pause);
                    pause = STEP.min(pause * 2);
                }
                (None, None) => {}
            }
            if stdout.len() > MAX_SHORT_BYTES {
                return Err(HostError::OutputTooLarge {
                    program: program.to_string(),
                    limit: MAX_SHORT_BYTES as u64,
                });
            }
        }
    }
}

/// Ends a program started with `process_group(0)` whose status has not been taken, and anything still in
/// its group. Until that status is taken nobody else can get its number. The shell first has to join that
/// group (or it fails to start), then signals only its own group, even if it has meanwhile been delayed.
/// If the shell cannot start or does not answer we can still end the leader.
pub(crate) fn end_group(leader: Child) {
    let shell = join_group(&leader);
    finish_group(leader, shell);
}

fn join_group(leader: &Child) -> Option<Child> {
    use std::os::unix::process::CommandExt;

    let join = |group| {
        Command::new("/bin/sh")
            .process_group(group)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .args(["-c", "kill -s KILL 0"])
            .spawn()
            .ok()
    };
    i32::try_from(leader.id())
        .ok()
        .filter(|&id| id > 1)
        .and_then(join)
}

fn finish_group(leader: Child, shell: Option<Child>) {
    let mut joined: Vec<_> = shell.into_iter().collect();
    let start = Instant::now();
    reap_by(&mut joined, start + STEP, REAP_STEP);
    if !joined.is_empty() {
        // A shell may have joined but not run yet. Start the backup early so both have the
        // rest of the same deadline, then the time we spend ending the leader.
        joined.extend(join_group(&leader));
        reap_by(&mut joined, start + TIME_TO_END, REAP_STEP);
    }
    stop(std::iter::once(leader), joined);
}

/// Kills those of the programs that are still at work, and takes their status.
fn kill_all(children: impl Iterator<Item = Child>) {
    stop(children, Vec::new());
}

fn stop(children: impl Iterator<Item = Child>, mut pending: Vec<Child>) {
    for mut child in children {
        if matches!(child.try_wait(), Ok(None)) {
            let _ = child.kill();
            pending.push(child);
        }
    }
    reap_by(&mut pending, Instant::now() + TIME_TO_END, REAP_STEP);
    if !pending.is_empty() {
        let late = LateChildren(pending);
        let _ = Builder::new().spawn(move || late.finish());
    }
}

struct LateChildren(Vec<Child>);

impl LateChildren {
    fn finish(mut self) {
        // A joined shell can still signal its own group safely. Reserve half the time for
        // taking its status if we must kill it ourselves.
        let start = Instant::now();
        reap_by(&mut self.0, start + TIME_TO_REAP / 2, TIME_TO_END);
        self.kill();
        reap_by(&mut self.0, start + TIME_TO_REAP, TIME_TO_END);
    }

    fn kill(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
        }
    }
}

impl Drop for LateChildren {
    fn drop(&mut self) {
        // Even if the thread cannot start, never abandon a joined shell without a signal.
        self.kill();
    }
}

fn reap_by(children: &mut Vec<Child>, end: Instant, longest: Duration) {
    let mut pause = REAP_STEP;
    while !children.is_empty() {
        // Check the clock first, so a delay across the deadline still gets a final sweep.
        let left = end.saturating_duration_since(Instant::now());
        children.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
        if left.is_zero() || children.is_empty() {
            return;
        }
        sleep(left.min(pause));
        pause = longest.min(pause * 2);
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

    // REQ-NFR-008. The first shell joined but did not get to send its signal. Even after the
    // leader has exited, another member must be killed. Keep a handle so the test can reap it.
    #[test]
    fn a_delayed_shell_cannot_spare_the_rest_of_the_group() {
        use std::os::unix::process::CommandExt;

        let hold = |group, script| {
            Command::new("/bin/sh")
                .args(["-c", script])
                .process_group(group)
                .stdin(Stdio::piped())
                .spawn()
                .unwrap()
        };
        let mut leader = hold(0, "read line");
        let group = i32::try_from(leader.id()).unwrap();
        let mut member = hold(group, "read line");
        let delayed = hold(group, "read line; kill -s KILL 0");
        leader.kill().unwrap();
        finish_group(leader, Some(delayed));
        let end = Instant::now() + Duration::from_secs(10);
        while member.try_wait().unwrap().is_none() && Instant::now() < end {
            sleep(STEP);
        }
        drop(member.stdin.take());
        assert_eq!(member.wait().unwrap().signal(), Some(9));
    }

    // REQ-CAPTURE-008, REQ-NFR-004. A late child still needs its status taken. An open stat
    // file follows that task only, even if its PID is reused. A zombie still answers a read.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_child_killed_at_the_deadline_is_reaped() {
        use std::os::unix::fs::FileExt;

        if !std::path::Path::new("/proc/self/stat").exists() {
            return;
        }
        let mut child = Command::new("cat").stdin(Stdio::piped()).spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let stat = File::open(format!("/proc/{}/stat", child.id())).unwrap();
        let read = || stat.read_at(&mut [0], 0);
        assert_eq!(read().unwrap(), 1);
        // Keep the input open so that only the final kill can end it.
        stop(std::iter::empty(), vec![child]);
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            match read() {
                Err(error) if error.raw_os_error() == Some(3) => return, // ESRCH
                Ok(1) => sleep(STEP),
                other => panic!("unexpected stat read: {other:?}"),
            }
        }
        drop(input);
        panic!("the late child was not reaped");
    }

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
