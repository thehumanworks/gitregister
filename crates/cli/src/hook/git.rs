//! The hooks of Git that write an event.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read};

use register_core::event::{
    AbsolutePath, Body, Commit, Pairs, Phase, Pushed, RemoteName, Rewrite, Session,
};
use register_core::ids::CommitId;
use register_core::marker;
use register_core::record;
use register_core::sync::transport::{MAX_PUSH_BYTES, proposed_updates};
use register_host::log::Kind;

use super::{Hook, Problem, event_of, within, wrong_call};
use crate::machine::Machine;
use crate::sync::settings::Settings;

/// How many pairs are held at once: those of one event.
const MAX_PAIRS: usize = 256;

/// How much of a line of `post-rewrite` is looked at. Two IDs take 129 bytes.
const MAX_LINE: u64 = 1024;

/// A commit was made.
pub fn post_commit(machine: &mut impl Machine) {
    within(machine, "hook-post-commit", None, true, |hook| {
        let commit = hook.place.head.clone();
        let (markers, file) = marker::read_with_transcript(|name| hook.machine.env(name));
        let commit = Commit {
            at: hook.at()?,
            commit: commit.ok_or(Problem::Is(Kind::Repository))?,
            worktree: worktree(hook)?,
            markers,
        };
        let mut events = Vec::new();
        if let Some((session, transcript)) = file {
            // The drain checks the path and ID just as it does for an agent hook.
            events.push(event_of(Body::Session(Session {
                at: commit.at,
                session,
                phase: Phase::Start,
                transcript,
                cwd: commit.worktree.clone(),
                also: Vec::new(),
                is_outside: false,
            }))?);
        }
        events.push(event_of(Body::Commit(commit))?);
        hook.queue(events)?;
        hook.start_drain()
    });
}

/// Git replaced commits by others, and names them on standard input.
pub fn post_rewrite(machine: &mut impl Machine, arguments: &[OsString]) {
    const OPERATION: &str = "hook-post-rewrite";
    let how = match arguments.first().and_then(|how| how.to_str()) {
        Some("amend") => record::Rewrite::Amend,
        Some("rebase") => record::Rewrite::Rebase,
        _ => return wrong_call(machine, OPERATION),
    };
    within(machine, OPERATION, None, false, |hook| {
        let (at, worktree) = (hook.at()?, worktree(hook)?);
        let mut input = Input {
            lines: BufReader::new(hook.machine.input()),
            is_damaged: false,
        };
        let mut has_events = false;
        // What was recorded is worked on, whatever came after it.
        let read = loop {
            let (pairs, end) = input.block();
            if let Some(pairs) = Pairs::new(pairs) {
                let worktree = worktree.clone();
                let recorded = hook.record(Body::Rewrite(Rewrite {
                    at,
                    worktree,
                    how,
                    pairs,
                }));
                if recorded.is_err() {
                    break recorded;
                }
                has_events = true;
            }
            match end {
                None => {}
                Some(Ok(())) if input.is_damaged => break Err(Problem::Is(Kind::Input)),
                Some(end) => break end.map_err(Problem::from),
            }
        };
        if has_events {
            hook.start_drain()?;
        }
        read
    });
}

/// A push begins. The hook knows only what was proposed, never whether it was accepted.
pub fn pre_push(machine: &mut impl Machine, arguments: &[OsString]) {
    const OPERATION: &str = "hook-pre-push";
    let [name, address, ..] = arguments else {
        return wrong_call(machine, OPERATION);
    };
    // For a push to an address Git gives the address in the place of the name too. It can hold a password, so it goes
    // nowhere from here.
    if name == address {
        return;
    }
    let Some(remote) = name.to_str().and_then(RemoteName::new) else {
        return;
    };
    within(machine, OPERATION, None, false, |hook| {
        let at = hook.at()?;
        let settings = Settings::for_push(hook.machine)?;
        let followers = settings.followers(&remote);
        if followers.is_empty() {
            return Ok(());
        }
        let pusher = register_host::pushing::pusher();
        // Keep a bounded prefix, including one byte that proves overflow. Drain a longer
        // input without retaining it, so a configured hook never breaks the pusher's pipe.
        let mut input = hook.machine.input();
        let mut bytes = Vec::new();
        let read = input
            .by_ref()
            .take(MAX_PUSH_BYTES as u64 + 1)
            .read_to_end(&mut bytes);
        let updates = if read.is_err() || bytes.len() > MAX_PUSH_BYTES {
            let _ = io::copy(&mut input, &mut io::sink());
            None
        } else {
            proposed_updates(&remote, address.as_encoded_bytes(), &bytes)
        };
        let auto = followers.iter().any(|name| settings.of(name).auto);
        let events = followers.into_iter().map(|remote| {
            super::event_of(Body::Pushed(Pushed {
                at,
                remote,
                pusher,
                updates: updates.clone(),
            }))
        });
        hook.queue(events.collect::<Result<_, _>>()?)?;
        if auto {
            let mut args = vec!["sync", "--after-push", remote.as_str()];
            let id = pusher.map(|pid| pid.to_string());
            if let Some(id) = id.as_deref() {
                args.extend(["--pid", id]);
            }
            // An older marker in the queue cannot stand for this invocation.
            let digests = updates.map(|ids| ids.as_slice().join(","));
            if let Some(digests) = digests.as_deref() {
                args.extend(["--updates", digests]);
            }
            hook.machine.spawn_detached(&args)?;
        }
        Ok(())
    });
}

/// The top directory of the worktree that the hook runs in.
fn worktree(hook: &Hook<'_, impl Machine>) -> Result<AbsolutePath, Problem> {
    let worktree = hook.place.layout.worktree.as_deref();
    let worktree = worktree.and_then(AbsolutePath::new);
    worktree.ok_or(Problem::Is(Kind::Repository))
}

/// The standard input of `post-rewrite`.
struct Input<R> {
    lines: BufReader<R>,
    /// Whether there was a line that is no pair. The pairs beside it are taken all the same.
    is_damaged: bool,
}

impl<R: Read> Input<R> {
    /// The next pairs, as many as one event has, and how the input ended if it did.
    fn block(&mut self) -> (Vec<(CommitId, CommitId)>, Option<io::Result<()>>) {
        let mut pairs = Vec::new();
        let mut line = Vec::new();
        while pairs.len() < MAX_PAIRS {
            line.clear();
            let mut start = self.lines.by_ref().take(MAX_LINE);
            match start.read_until(b'\n', &mut line) {
                Ok(0) => return (pairs, Some(Ok(()))),
                Ok(_) => {}
                Err(error) => return (pairs, Some(Err(error))),
            }
            // The rest of a long line. After a last line without a line break there is nothing to pass over.
            if !line.ends_with(b"\n")
                && let Err(error) = self.lines.skip_until(b'\n')
            {
                return (pairs, Some(Err(error)));
            }
            match pair(&line) {
                Some(pair) => pairs.push(pair),
                None => self.is_damaged = true,
            }
        }
        (pairs, None)
    }
}

/// The pair in a line `<old> <new>`, or `<old> <new> <more>`.
fn pair(line: &[u8]) -> Option<(CommitId, CommitId)> {
    let mut words = line.trim_ascii_end().split(|byte| *byte == b' ');
    let mut id = || CommitId::new(str::from_utf8(words.next()?).ok()?);
    let (old, new) = (id()?, id()?);
    // The length of an ID tells its format, and an event has no pair of two formats.
    (old.as_str().len() == new.as_str().len()).then_some((old, new))
}
