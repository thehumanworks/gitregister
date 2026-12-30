//! Speaking to a remote of the code repository (ARCHITECTURE section 5.5, "Transport"; DECISIONS D18 and D45): looking at
//! its refs, fetching the objects of one into the store, and pushing commits of the store.
//!
//! Git does it in the code repository, under the name of the remote, so that the user's own configuration and credentials
//! count. That repository stays as it is. The core says which arguments Git gets and what its output means; the host
//! starts no other form of these commands, and sets the variables that keep the objects in the store.

mod check;
mod error;
mod fetch;

pub use check::{PARTIAL, is_partial_clone};
pub use error::{NoAnswer, TransportError, Words};
pub use fetch::{Fetched, Wanted};

use std::collections::BTreeSet;
use std::fmt;

use register_core::event::RemoteName;
use register_core::sync::transport::{
    Ask, At, Change, Command, Ending, HookName, READ_SETTINGS, Remote, RemoteRef, Seen, Settings,
    What, advertises_update, ending, is_taken, read_push, shown_words,
};

use crate::{Host, HostError, Layout, Locked, Output, Repo, StoreError};

/// The remotes of a repository.
pub struct Transport<'h, H: Host> {
    host: &'h mut H,
    layout: &'h Layout,
}

/// What became of one change that was pushed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Every URL has it.
    Taken,
    /// The ref has another value than the one that was expected. Start again from what the remote has now.
    Moved,
    /// It was not taken at every URL, and the ref still has the value that was expected, or already the new one from this
    /// push. A remote can refuse for a moment, while it works on the same ref or on one beside it. So the same change is
    /// pushed once more, and only when it ends like this again does the remote not want it (DECISIONS D45).
    Refused,
    /// Not every URL took it, and what the ref is now is not known, because the look after the push had no answer.
    /// [`Pushed::at`] says which URLs took it, and [`Pushed::no_answer`] why nothing more is known.
    NotKnown,
}

/// What a push did.
#[derive(Clone, PartialEq, Eq)]
pub struct Pushed {
    /// What became of each change, in the order in which they were given.
    pub ends: Vec<(RemoteRef, End)>,
    /// What Git reports about each URL, in the order of [`Remote::push_urls`]. When there are fewer than URLs, Git stopped
    /// at the first that has no report, and did not try those after it.
    pub at: Vec<At>,
    /// Why a URL has no report, or why the look after the push had no answer. None when neither is so.
    pub no_answer: Option<NoAnswer>,
    /// What Git and the remote said besides.
    pub words: Words,
}

/// Without the words, which come from outside.
impl fmt::Debug for Pushed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pushed")
            .field("ends", &self.ends)
            .field("at", &self.at)
            .field("no_answer", &self.no_answer)
            .finish_non_exhaustive()
    }
}

/// A remote as the configuration has it at one moment.
struct Place<'r> {
    name: &'r RemoteName,
    hooks: Vec<HookName>,
    remote: Remote,
}

impl Place<'_> {
    /// What Git wrote for people.
    fn words(&self, output: &Output) -> Words {
        let words = String::from_utf8_lossy(&output.stderr);
        match shown_words(&words, &self.remote.all_urls()) {
            Some(words) => Words::Passed(words),
            None => Words::HeldBack {
                status: output.status,
            },
        }
    }
}

impl<'h, H: Host> Transport<'h, H> {
    /// The remotes of the repository in `layout`, which is the one that `host` found.
    pub fn new(host: &'h mut H, layout: &'h Layout) -> Transport<'h, H> {
        Transport { host, layout }
    }

    /// Where a remote is, and whether it may be pushed to. It reads the configuration and reaches no network.
    pub fn remote(&mut self, remote: &RemoteName) -> Result<Remote, TransportError> {
        Ok(self.prepare(remote)?.remote)
    }

    /// What the remote has now, of what is asked for.
    pub fn look(&mut self, remote: &RemoteName, asked: &[Ask]) -> Result<Seen, TransportError> {
        // Without a pattern Git lists everything.
        if asked.is_empty() {
            return Ok(Seen::default());
        }
        let place = self.prepare(remote)?;
        self.look_with(&place, asked)
    }

    /// Whether the code remote advertises one of this push's exact proposals (D110).
    pub fn witnessed(
        &mut self,
        remote: &RemoteName,
        updates: &BTreeSet<String>,
    ) -> Result<bool, TransportError> {
        let place = self.prepare(remote)?;
        let Some(endpoint) = place.remote.fetch_urls().first() else {
            return Ok(false);
        };
        if !place.remote.push_urls().contains(endpoint) {
            return Ok(false);
        }
        let output = self.run(&place, What::Look(vec![Ask::Heads]))?;
        // Git goes by name. A concurrent change of configuration makes the endpoint uncertain.
        Ok(output.status == 0
            && self.remote(remote)? == place.remote
            && advertises_update(remote, endpoint, &output.stdout, updates))
    }

    /// Makes the changes at every URL that a push to the remote goes to. Each is made only while the ref has the value that
    /// is expected, and nothing is written to another name.
    ///
    /// No two changes are about one ref. There may be about a thousand: each takes nearly one KiB of a command line, and
    /// macOS takes 1 MiB.
    ///
    /// Nothing is pushed unless the store has what this rests on. A ref that is moved from one commit to another has the
    /// old one in the store, because Git could have a reason to fetch it. Each new value is a commit, and the store has all
    /// of it by itself, but for what the expected one leads to: Git also finds what only the code repository has, and that
    /// is not ours to publish. The commit for a ledger has the expected one as a parent, because Git does not check that
    /// when it is told what to expect.
    ///
    /// `lock` is what [`Host::try_lock`] answered for the lock of the store, or none when the caller has not asked for it.
    /// A caller who has the lock keeps it. For one who has not, a push from a partial clone takes the lock itself until
    /// Git has ended, because Git 2.34 can fetch there during a push, into the store (DECISIONS D51); from any other clone
    /// it needs no lock. It never waits: the answer is [`StoreError::Busy`] when somebody has the lock, also when that is
    /// the caller, who did not say so.
    pub fn push(
        &mut self,
        remote: &RemoteName,
        changes: Vec<Change>,
        lock: Option<Locked>,
    ) -> Result<Pushed, TransportError> {
        if lock == Some(Locked::Busy) {
            return Err(StoreError::Busy.into());
        }
        let place = self.prepare(remote)?;
        place.remote.check_push()?;
        if changes.is_empty() {
            return Ok(Pushed {
                ends: Vec::new(),
                at: Vec::new(),
                no_answer: None,
                words: Words::Passed(String::new()),
            });
        }
        let output = self.check_and_push(&place, &changes, lock)?;
        let at = read_push(&output.stdout, &changes, &place.remote.all_urls());
        let mut words = place.words(&output);
        let urls = place.remote.push_urls().len();
        let mut no_answer = (at.len() < urls).then(|| NoAnswer::of(&output));
        let is_done = |change: &Change| is_taken(change, &at, urls);
        let asked = changes.iter().filter(|change| !is_done(change));
        let asked: Vec<Ask> = asked
            .map(|change| Ask::Ref(change.name().clone()))
            .collect();
        let seen = match asked.is_empty() {
            true => Ok(Seen::default()),
            false => self.look_with(&place, &asked),
        };
        let seen = match seen {
            Ok(seen) => Some(seen),
            Err(error) if at.is_empty() => return Err(error),
            // Some URL has a report, which must not get lost.
            Err(error) => {
                let why = match error {
                    TransportError::Unreachable { why, words: more } => {
                        words.append(more);
                        why
                    }
                    _ => NoAnswer::Other,
                };
                no_answer = no_answer.or(Some(why));
                None
            }
        };
        let end = |change: &Change| match &seen {
            _ if is_done(change) => End::Taken,
            None => End::NotKnown,
            Some(seen) => match ending(change, &at, seen.at(change.name())) {
                Ending::Moved => End::Moved,
                Ending::Refused => End::Refused,
            },
        };
        let ends = changes.iter().map(|one| (one.name().clone(), end(one)));
        Ok(Pushed {
            ends: ends.collect(),
            no_answer,
            at,
            words,
        })
    }

    /// Runs `git push` when the store has what it needs, with the lock where that is necessary.
    fn check_and_push(
        &mut self,
        place: &Place<'_>,
        changes: &[Change],
        lock: Option<Locked>,
    ) -> Result<Output, TransportError> {
        let is_taken_here = lock.is_none() && is_partial_clone(self.host)?;
        if is_taken_here && self.host.try_lock(&self.layout.lock())? == Locked::Busy {
            return Err(StoreError::Busy.into());
        }
        let checked = self.check(changes);
        let output = checked.and_then(|()| Ok(self.run(place, What::Push(changes.to_vec()))?));
        if is_taken_here {
            // What the push did must not get lost for this. The lock ends with the process in any case.
            let _ = self.host.unlock(&self.layout.lock());
        }
        output
    }

    /// Reads the configuration once: the hooks to turn off, and the remote. It is read for each call, because what was
    /// right for the last one can have been changed since.
    fn prepare<'r>(&mut self, name: &'r RemoteName) -> Result<Place<'r>, TransportError> {
        let output = self.host.git(Repo::Code, &READ_SETTINGS, b"")?;
        // 1 is the answer that no key is like that.
        if ![0, 1].contains(&output.status) {
            return Err(failed("config", output.status).into());
        }
        let settings = Settings::read(&output.stdout);
        let remote = settings.remote(name)?;
        let hooks = settings.hooks()?;
        Ok(Place {
            name,
            hooks,
            remote,
        })
    }

    fn look_with(&mut self, place: &Place<'_>, asked: &[Ask]) -> Result<Seen, TransportError> {
        let output = self.run(place, What::Look(asked.to_vec()))?;
        if output.status != 0 {
            let (why, words) = (NoAnswer::of(&output), place.words(&output));
            return Err(TransportError::Unreachable { why, words });
        }
        Ok(Seen::read(&output.stdout, asked))
    }

    fn run(&mut self, place: &Place<'_>, what: What) -> Result<Output, HostError> {
        let command = Command {
            hooks: place.hooks.clone(),
            remote: place.name.clone(),
            what,
        };
        let args = command.args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.host.git(Repo::Code, &args, b"")
    }
}

fn failed(operation: &'static str, status: i32) -> HostError {
    HostError::GitFailed { operation, status }
}
