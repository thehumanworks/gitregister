//! Speaking to a remote of the code repository (ARCHITECTURE section 5.5, "Transport"; DECISIONS D18 and D45): looking at
//! its refs, fetching the objects of one into the store, and pushing commits of the store.
//!
//! Git does it in the code repository, under the name of the remote, so that the user's own configuration and credentials
//! count. That repository stays as it is. The core says which arguments Git gets and what its output means; the host
//! starts no other form of these commands, and sets the variables that keep the objects in the store.

mod error;
mod fetch;

pub use error::{NoAnswer, TransportError};
pub use fetch::{Fetched, Wanted};

use std::fmt;

use register_core::event::RemoteName;
use register_core::ids::CommitId;
use register_core::sync::transport::{
    Ask, At, Change, Command, Ending, HookName, READ_SETTINGS, Remote, RemoteRef, Seen, Settings,
    What, ending, is_taken, read_push, shown_words,
};

use crate::{Host, HostError, Layout, Limits, Output, Repo, Store};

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
    /// What Git and the remote said besides, for a person, with URLs as they may be shown. It can hold anything, so it is
    /// escaped before it is shown, and never logged.
    pub words: String,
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
    /// What Git wrote for people, without what is private in the URLs.
    fn words(&self, output: &Output) -> String {
        let words = String::from_utf8_lossy(&output.stderr);
        let urls = [self.remote.fetch_urls(), self.remote.push_urls()].concat();
        shown_words(&words, &urls)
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

    /// Makes the changes at every URL that a push to the remote goes to. Each is made only while the ref has the value that
    /// is expected. The commits are in the store, and that of a ledger has the expected one as a parent, because Git does
    /// not check that when it is told what to expect.
    ///
    /// No two changes are about one ref. There may be some thousands, as many as fit into one command line.
    ///
    /// A ref that is moved from one commit to another has the old one in the store, or nothing is pushed: Git would
    /// fetch it during the push, and a push does not have the lock. One case is left. Git 2.34 does that, in a clone that
    /// leaves files out, also when the store has the old commit but not its history, trees and files, and the new one
    /// continues it. Whatever it fetches then goes to the store, without the lock.
    pub fn push(
        &mut self,
        remote: &RemoteName,
        changes: Vec<Change>,
    ) -> Result<Pushed, TransportError> {
        let place = self.prepare(remote)?;
        place.remote.check_push()?;
        if changes.is_empty() {
            return Ok(Pushed {
                ends: Vec::new(),
                at: Vec::new(),
                no_answer: None,
                words: String::new(),
            });
        }
        self.check_expected(&changes)?;
        for change in changes.iter().filter(|change| change.name().is_ledger()) {
            self.check_parent(change)?;
        }
        let output = self.run(&place, What::Push(changes.clone()))?;
        let at = read_push(&output.stdout);
        let mut words = place.words(&output);
        let urls = place.remote.push_urls().len();
        let mut no_answer = (at.len() < urls).then(|| NoAnswer::of(&words));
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
                        words.push_str(&more);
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
            let words = place.words(&output);
            let why = NoAnswer::of(&words);
            return Err(TransportError::Unreachable { why, words });
        }
        Ok(Seen::read(&output.stdout, asked))
    }

    /// Checks that the store has every commit that a ref is moved from. A ref that is new, and one that goes, need nothing
    /// of the remote.
    fn check_expected(&mut self, changes: &[Change]) -> Result<(), TransportError> {
        let replaced: Vec<(&RemoteRef, &CommitId)> = changes
            .iter()
            .filter(|change| change.new_value().is_some())
            .filter_map(|change| Some((change.name(), change.expected()?)))
            .collect();
        let ids: Vec<String> = replaced.iter().map(|(_, id)| id.as_str().into()).collect();
        let here = Store::new(self.host, self.layout, Limits::default()).measure(&ids)?;
        let mut all = replaced.into_iter().zip(here);
        match all.find(|(_, here)| here.is_none()) {
            None => Ok(()),
            Some(((name, expected), _)) => Err(TransportError::NotInStore {
                name: name.clone(),
                expected: expected.clone(),
            }),
        }
    }

    /// Checks that the commit for the ledger has the expected one as a parent.
    fn check_parent(&mut self, change: &Change) -> Result<(), TransportError> {
        let (Some(new), Some(expected)) = (change.new_value(), change.expected()) else {
            return Ok(());
        };
        let args = ["rev-list", "--max-count=1", "--parents", new.as_str()];
        let output = self.host.git(Repo::Store, &args, b"")?;
        let line = output.stdout.trim_ascii_end();
        // The first is the commit itself. To push what the remote has already changes nothing.
        let mut ids = line.split(|byte| *byte == b' ');
        if output.status == 0 && ids.any(|id| id == expected.as_str().as_bytes()) {
            return Ok(());
        }
        let expected = expected.clone();
        Err(TransportError::NotAfter { expected })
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
