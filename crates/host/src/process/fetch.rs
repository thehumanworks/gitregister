//! The fetch writes into the store while its caller holds the lock. An upload-pack can
//! advertise its refs and then stop replying even while its SSH server still answers.
//! One deadline covers both streams and the process, including any helper with a pipe open.

use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use super::{Ended, Fetch, MAX_OUTPUT_BYTES, STEP, end_group, kill_all, number_of, read_start};
use crate::HostError;

const PROGRAM: &str = "git fetch";

fn expired() -> HostError {
    HostError::io("wait for", PROGRAM)(ErrorKind::TimedOut.into())
}

/// Only for a fetch into the store, after the usual streams and lock have been assigned.
pub(super) fn run(
    mut command: Command,
    stdin: &[u8],
    stdout: &mut Vec<u8>,
    bound: Fetch,
) -> Result<Ended, HostError> {
    let time = bound.time;
    if time.is_zero() {
        return Err(expired());
    }
    let begin = Instant::now();
    // A new group is a background job on a controlling terminal: a question on /dev/tty
    // would stop it with SIGTTIN. Keep the foreground group for just these calls.
    if !bound.foreground {
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(HostError::io("start", PROGRAM))?;
    let (status, stderr) = match converse(&mut child, stdin, stdout, || {
        time.saturating_sub(begin.elapsed())
    }) {
        Ok(result) => result,
        Err(error) => {
            // No error path of converse has taken its status. In the foreground, signal
            // only that child. Its helpers have their own input and can outlive Git.
            if bound.foreground {
                kill_all(std::iter::once(child));
            } else {
                end_group(child);
            }
            return Err(error);
        }
    };
    Ok(Ended {
        status: number_of(status, "git")?,
        stderr,
    })
}

/// Never wait for a thread after a timeout. Closing the pipes of a killed group also ends the readers.
fn transfer<T: Send + 'static>(
    job: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<Receiver<io::Result<T>>, HostError> {
    let (sender, receiver) = channel();
    std::thread::Builder::new()
        .spawn(move || {
            let _ = sender.send(job());
        })
        .map_err(HostError::io("start a thread for", PROGRAM))?;
    Ok(receiver)
}

fn result<T>(receiver: Receiver<io::Result<T>>, time: Duration) -> Result<T, HostError> {
    let failed = HostError::io("communicate with", PROGRAM);
    match receiver.recv_timeout(time) {
        Err(RecvTimeoutError::Timeout) => Err(expired()),
        Err(RecvTimeoutError::Disconnected) => Err(failed(ErrorKind::Other.into())),
        Ok(answer) => answer.map_err(failed),
    }
}

fn converse(
    child: &mut Child,
    stdin: &[u8],
    stdout: &mut Vec<u8>,
    left: impl Fn() -> Duration,
) -> Result<(ExitStatus, Vec<u8>), HostError> {
    let write = child
        .stdin
        .take()
        .map(|mut pipe| {
            let bytes = stdin.to_vec();
            transfer(move || match pipe.write_all(&bytes) {
                Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
                written => written,
            })
        })
        .transpose()?;
    let errors = child
        .stderr
        .take()
        .map(|pipe| transfer(move || read_start(pipe)))
        .transpose()?;
    if let Some(output) = child.stdout.take() {
        let read = transfer(move || {
            let mut bytes = Vec::new();
            output
                .take(MAX_OUTPUT_BYTES.saturating_add(1))
                .read_to_end(&mut bytes)?;
            Ok(bytes)
        })?;
        *stdout = result(read, left())?;
        if stdout.len() as u64 > MAX_OUTPUT_BYTES {
            return Err(HostError::OutputTooLarge {
                program: "git".to_string(),
                limit: MAX_OUTPUT_BYTES,
            });
        }
    }
    if let Some(write) = write {
        result(write, left())?;
    }
    let stderr = match errors {
        Some(read) => result(read, left())?,
        None => Vec::new(),
    };
    // A helper can keep either pipe open. Do not reap the leader before both have ended.
    loop {
        if let Some(status) = child
            .try_wait()
            .map_err(HostError::io("wait for", PROGRAM))?
        {
            return Ok((status, stderr));
        }
        let pause = STEP.min(left());
        if pause.is_zero() {
            return Err(expired());
        }
        std::thread::sleep(pause);
    }
}
