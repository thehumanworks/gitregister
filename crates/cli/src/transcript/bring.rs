//! One session of one remote: looked for, fetched, looked for again, checked and kept under the name of the remote (ARCHITECTURE
//! section 5.5, "A transcript that is not here", steps 1 to 4 and 7; DECISIONS D93 point 5). The steps are those of the model
//! `sharing/OnDemand.tla`, whose names stand in brackets below. The fetch names the commit of the look and not the ref, so Git
//! brings that commit or fails, and what it prints decides nothing. Whether the commit still counts, a second look says.

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::ledger::Ledger;
use register_core::plan::{StorePlan, Word};
use register_core::sync::demand::{Look, Next, Refused, next};
use register_core::sync::transport::RemoteRef;
use register_host::transport::{Fetched, Transport, TransportError};
use register_host::{Applied, Layout, Limits, Locked, Store};

use super::judged::{Checked, Failure, check, of_stop, of_transport, refusal_of, unfit};
use super::told::Told;
use crate::advice;
use crate::machine::Machine;
use crate::place::{open, take_lock};
use crate::sync::left::kept_by;
use crate::sync::receive::{Asked, Looked, Steps};

/// How often one remote is tried, whatever it does. A try has at most two looks and one that asks why a fetch failed.
const TRIES: usize = 5;

/// What is asked for, and where.
pub(super) struct Bringing<'a> {
    pub layout: &'a Layout,
    pub remote: &'a RemoteName,
    pub session: &'a SessionKey,
    /// The most bytes of a transcript that this user takes.
    pub max_bytes: u64,
    pub program: &'a str,
}

/// How a try ended.
enum Held {
    /// A ref of the remote leads to it now.
    Kept {
        /// What it is worth when the clone still lacks something.
        words: &'static str,
        /// Whether the ref led to another state before, to which nothing may lead now.
        has_replaced: bool,
    },
    /// The remote has no ref of the session.
    NoRef,
    /// The session is purged, and nothing of it is kept.
    Purged,
    /// The remote or this clone has moved since the look.
    Moved,
    /// Another reader moved the ref while we judged a commit that was already here.
    Overtaken,
    /// The ledger here lacks an entry for it, which may only be on its way: the last look, and the word for it.
    NotDescribed(Look, Refused),
    Refused(Refused),
    Failed(Failure),
}

/// One remote in one hold of the lock.
struct Holding<'a> {
    steps: &'a Steps<'a>,
    /// The ref of the session on the remote.
    name: &'a RemoteRef,
    /// What the local copy of the ref held before this try's first look.
    initial: Option<CommitId>,
    lock: Locked,
}

/// What the ledger of this clone has of the session.
struct Known {
    head: Option<CommitId>,
    ledger: Ledger,
}

/// What a remote said, kept apart from its words so a policy can use it.
pub(super) enum Reply {
    Kept(&'static str),
    NoRef,
    Purged,
    Refused(Refused),
    Failed(String),
}

impl Reply {
    pub fn words(self) -> String {
        match self {
            Reply::Kept(words) => words.to_string(),
            Reply::NoRef => "no such ref.".to_string(),
            Reply::Purged => "the session was purged.".to_string(),
            Reply::Refused(why) => format!("refused ({}).", why.as_str()),
            Reply::Failed(words) => words,
        }
    }
}

impl Bringing<'_> {
    /// Asks one remote for the session. Gives what the remote answered, for the case that the clone still lacks something, in words
    /// of gitregister alone. The error is about this
    /// clone, and no other remote would change it.
    pub(super) fn bring(
        &self,
        machine: &mut impl Machine,
        told: &mut Told,
    ) -> Result<Reply, String> {
        let asked = Asked {
            accept: false,
            with_heads: false,
            with_sessions: false,
            is_dry: false,
            limits: Limits::default(),
            program: self.program,
            before: None,
        };
        let steps = match Steps::begin(machine, self.layout, self.remote, &asked) {
            Ok(steps) => steps,
            Err(stop) => return Ok(Reply::Failed(told.failed(self.remote, of_stop(stop)))),
        };
        let Some(name) = RemoteRef::session(self.session.id()) else {
            return Ok(Reply::NoRef);
        };
        let mut undescribed = None;
        for _ in 0..TRIES {
            let initial = open(machine, self.layout)
                .remote_session(self.remote, self.session.id())
                .map_err(|error| advice::of_store(&error, self.program))?;
            // The look at the ledger and that at the session are one.
            let mut left = None;
            let looked = steps.end_and_look(machine, &name, &mut left);
            told.ended(self.remote, left, self.program);
            let first = match looked {
                Ok(looked) => looked,
                Err(stop) => return Ok(Reply::Failed(told.failed(self.remote, of_stop(stop)))),
            };
            let lock = take_lock(machine, self.layout, self.program)?;
            let holding = Holding {
                steps: &steps,
                name: &name,
                initial,
                lock,
            };
            let held = self.try_once(machine, &holding, &first, undescribed.as_ref(), told);
            // The system releases it when this program ends, if this fails.
            let _ = machine.unlock(&self.layout.lock());
            undescribed = None;
            match held? {
                Held::Kept { words, .. } => return Ok(Reply::Kept(words)),
                Held::NoRef => return Ok(Reply::NoRef),
                Held::Purged => return Ok(Reply::Purged),
                Held::Moved | Held::Overtaken => {}
                Held::NotDescribed(look, why) => undescribed = Some((look, why)),
                Held::Refused(why) => return Ok(Reply::Refused(why)),
                Held::Failed(failure) => {
                    return Ok(Reply::Failed(told.failed(self.remote, failure)));
                }
            }
        }
        Ok(Reply::Failed(format!(
            "it was changed by others at each of {TRIES} tries. Run the command again."
        )))
    }

    /// What follows the first look, in one hold of the lock. A merge that was cut since the look is ended, the ledger of the look is
    /// taken in, and then this clone's ledger is asked for the purge, before anything of the session is written: a purge comes before
    /// this hold, and then nothing is fetched, or after it, and then it finds the ref or what a killed run left (`EndsMerge`,
    /// `TakeLedger`, `Hold`).
    fn try_once(
        &self,
        machine: &mut impl Machine,
        holding: &Holding<'_>,
        first: &Looked,
        undescribed: Option<&(Look, Refused)>,
        told: &mut Told,
    ) -> Result<Held, String> {
        let ended = match holding.steps.end_merge(machine, holding.lock) {
            Ok(left) => {
                let has_ended = left.is_some();
                told.ended(self.remote, left, self.program);
                if has_ended && self.is_purged(&self.known(machine)?) {
                    return Ok(Held::Purged);
                }
                self.take_ledger(machine, holding, first, told)
            }
            Err(stop) => Some(Held::Failed(of_stop(stop))),
        };
        if let Some(held) = ended {
            // The fetch of its ledger failed, or brought one that is not accepted.
            told.left = self.remove(machine, holding.lock);
            return Ok(held);
        }
        let Some(look) = look_of(first, holding.name) else {
            return Ok(Held::NoRef);
        };
        if let Next::Refuse(why) = next(undescribed, &look) {
            return Ok(Held::Refused(why));
        }
        let mut known = self.known(machine)?;
        if self.is_purged(&known) {
            return Ok(Held::Purged);
        }
        // Asked for before something is written that needs it.
        let at = Time::new(machine.now() / 1_000_000_000).ok_or_else(|| {
            "the clock of this machine is wrong, and the time has to be noted. Set it right, then run the command again."
                .to_string()
        })?;
        let opened = crate::sync::scrubbing::before_fetch(
            machine,
            self.layout,
            self.session,
            &known.ledger,
            self.program,
        )?;
        let held = self.fetch_and_keep(machine, holding, look, (&mut known, at), told);
        let state = known.ledger.session(self.session);
        let is_scrubbed = state.is_some_and(|state| !state.scrubbed().is_empty());
        let is_all_kept = match held {
            Ok(Held::Kept {
                has_replaced: false,
                ..
            }) => true,
            // The clone's own ref can still keep the old state. Check after publication,
            // not before: without locks it could have moved while the reader was writing.
            // A failed fetch, a scrub or an earlier warning still needs a removal.
            Ok(Held::Kept { .. } | Held::Overtaken)
                if holding.lock == Locked::Unsupported && !is_scrubbed && told.left.is_none() =>
            {
                matches!(open(machine, self.layout).unreached(), Ok(None))
            }
            _ => false,
        };
        // No redaction of this clone has seen what no ref leads to. For a session with a scrubbed snapshot it is done in any case,
        // because Git can have brought more than the ref leads to (DECISIONS D77). What an earlier removal left is tried again.
        if !is_all_kept || is_scrubbed || told.left.is_some() {
            told.left = self.remove(machine, holding.lock);
        }
        if opened && told.left.is_none() {
            crate::sync::scrubbing::after_fetch(machine, self.layout, self.session, self.program)?;
        }
        held
    }

    /// Steps 2 to 4 of `fetch` for what a look saw, in this hold. Gives how the try ends when they do not come to their end.
    fn take_ledger(
        &self,
        machine: &mut impl Machine,
        holding: &Holding<'_>,
        looked: &Looked,
        told: &mut Told,
    ) -> Option<Held> {
        match holding.steps.take(machine, looked, holding.lock) {
            Ok(Some(done)) => {
                if let Some(merge) = done.merge {
                    told.merged(self.remote, &merge);
                }
                None
            }
            Ok(None) => Some(Held::Moved),
            Err(stop) => Some(Held::Failed(of_stop(stop))),
        }
    }

    fn known(&self, machine: &mut impl Machine) -> Result<Known, String> {
        let of_store = |error| advice::of_store(&error, self.program);
        let mut store = open(machine, self.layout);
        let head = store.ledger_head().map_err(of_store)?;
        let ledger = match &head {
            Some(head) => {
                let ids = [self.session.id().clone()];
                let part = store.read_ledger_part(head, &[], &ids);
                part.map_err(of_store)?.ledger
            }
            None => Ledger::new(),
        };
        Ok(Known { head, ledger })
    }

    fn is_purged(&self, known: &Known) -> bool {
        let state = known.ledger.session(self.session);
        state.is_some_and(|state| state.purged())
    }

    /// The rest of a try. What the store has whole by itself is not fetched, and then the first look is enough. `known` is what the
    /// commit was judged by in the end.
    fn fetch_and_keep(
        &self,
        machine: &mut impl Machine,
        holding: &Holding<'_>,
        look: Look,
        (known, at): (&mut Known, Time),
        told: &mut Told,
    ) -> Result<Held, String> {
        let limits = Limits {
            transcript_bytes: self.max_bytes,
            ..Limits::default()
        };
        let (name, commit) = (holding.name, &look.session);
        // The last look, and whether it found the ledger where the one before did.
        let mut last = look.clone();
        let mut is_same = false;
        let was_here = match self.fetch(machine, holding, commit, limits) {
            Ok(Came::WasHere) => true,
            Ok(Came::Fetched(unfit)) => {
                let second = match holding.steps.look(machine, name) {
                    Ok(second) => second,
                    Err(stop) => return Ok(Held::Failed(of_stop(stop))),
                };
                // Another commit, or none: the fetch does not say that, and a purge deletes the ref.
                last = match look_of(&second, name) {
                    Some(last) if last.session == *commit => last,
                    _ => return Ok(Held::Moved),
                };
                is_same = last == look;
                if !is_same {
                    if let Some(held) = self.take_ledger(machine, holding, &second, told) {
                        return Ok(held);
                    }
                    *known = self.known(machine)?;
                    if self.is_purged(known) {
                        return Ok(Held::Purged);
                    }
                }
                if let Some(why) = unfit {
                    return Ok(Held::Refused(why));
                }
                if !is_same {
                    // The removal for the tombstone of another session takes along what no ref leads to yet.
                    match Transport::new(machine, self.layout).has(name, commit) {
                        Ok(true) => {}
                        Ok(false) => return Ok(Held::Moved),
                        Err(error) => return Ok(self.not_got(error)),
                    }
                }
                false
            }
            Ok(Came::Not) => return Ok(Held::Moved),
            Err(error) => return Ok(self.not_got(error)),
        };
        // Without locks a merge can have been cut since the first look. End it and judge by
        // the ledger that is here now, including a purge that overtook this fetch (EndsMerge, Judge).
        if holding.lock == Locked::Unsupported {
            match holding.steps.end_merge(machine, holding.lock) {
                Ok(left) => told.ended(self.remote, left, self.program),
                Err(stop) => return Ok(Held::Failed(of_stop(stop))),
            }
            *known = self.known(machine)?;
            if self.is_purged(known) {
                return Ok(Held::Purged);
            }
        }
        let mut store = Store::new(machine, self.layout, limits);
        let words = match check(&mut store, (self.session, commit), &known.ledger) {
            Ok(Checked::Whole(words)) => words,
            Ok(Checked::Purged) => return Ok(Held::Purged),
            Ok(Checked::Refused(why)) => return Ok(Held::Refused(why)),
            // The entry comes to a remote after the tree, so one look decides nothing.
            Ok(Checked::NotDescribed(why)) if is_same => return Ok(Held::Refused(why)),
            Ok(Checked::NotDescribed(why)) => return Ok(Held::NotDescribed(last, why)),
            Err(error) => match refusal_of(&error) {
                Some(why) => return Ok(Held::Refused(why)),
                None => return Err(advice::of_store(&error, self.program)),
            },
        };
        let of_store = |error| advice::of_store(&error, self.program);
        let old = store
            .remote_session(self.remote, self.session.id())
            .map_err(of_store)?;
        if old.as_ref() != Some(commit) {
            // Another reader can finish while we are looking. Do not put the older
            // ref back even when our own ref still keeps its entire tree (MayKeep).
            // The transaction compares this value and the ledger again at publication.
            if old != holding.initial {
                return Ok(if was_here {
                    Held::Overtaken
                } else {
                    Held::Moved
                });
            }
            let new = Some(commit.clone());
            let mut plan = StorePlan::records(known.head.clone(), at, Word::Records, []);
            plan.keep_remote_session(self.remote, self.session.id(), old.clone(), new)
                .map_err(|error| error.to_string())?;
            if store.apply(&plan, holding.lock).map_err(of_store)? == Applied::Moved {
                return Ok(Held::Moved);
            }
        }
        // A transaction verifies the ledger along with the new ref. When the ref was there already
        // (also when a second writer put it there) no transaction ran, so check again (Publish).
        if holding.lock == Locked::Unsupported
            && store.ledger_head().map_err(of_store)? != known.head
        {
            return Ok(Held::Moved);
        }
        Ok(Held::Kept {
            words,
            has_replaced: old.as_ref().is_some_and(|old| old != commit),
        })
    }

    /// Gets the commit of the look into the store, unless it is there whole (`List`, `Pack`, `Fill`, `LookAtRef`).
    fn fetch(
        &self,
        machine: &mut impl Machine,
        holding: &Holding<'_>,
        commit: &CommitId,
        limits: Limits,
    ) -> Result<Came, TransportError> {
        let mut transport = Transport::new(machine, self.layout);
        if transport.has(holding.name, commit)? {
            return Ok(Came::WasHere);
        }
        let wanted = (holding.name, commit);
        match transport.fetch_commit(self.remote, wanted, holding.lock, limits) {
            Ok(Fetched::Whole) => Ok(Came::Fetched(None)),
            Ok(Fetched::Moved | Fetched::Missing) => Ok(Came::Not),
            Err(error) => match unfit(&error) {
                Some(why) => Ok(Came::Fetched(Some(why))),
                None => Err(error),
            },
        }
    }

    /// Why nothing came of it.
    fn not_got(&self, error: TransportError) -> Held {
        match unfit(&error) {
            Some(why) => Held::Refused(why),
            None => Held::Failed(of_transport(error, self.remote, self.program)),
        }
    }

    /// Takes everything out of the store that no ref leads to, and says why something may still be there. That is the routine
    /// of a purge, and what it says is passed on.
    fn remove(&self, machine: &mut impl Machine, lock: Locked) -> Option<String> {
        if lock == Locked::Unsupported {
            return Some(format!(
                "What was fetched and is not kept may still be in the store. When no other gitregister or Git command is at work here, run '{} repair --nothing-running'.",
                self.program
            ));
        }
        let mut store = open(machine, self.layout);
        let removed = store.remove_unreferenced(lock);
        Some(match removed.and_then(|()| store.unreached()) {
            Ok(None) => return None,
            // It was done, and what it left is not gitregister's to remove.
            Ok(Some(unreached)) => format!(
                "What was fetched and is not kept was deleted, but some of it may still be in the store: {}",
                kept_by(self.layout, &unreached)
            ),
            Err(error) => format!(
                "This clone's store could not be cleaned, so what was fetched and is not kept may still be in the store: {}",
                advice::of_store(&error, self.program)
            ),
        })
    }
}

/// Where the commit of the look came from.
enum Came {
    /// The store had all of it.
    WasHere,
    /// From the remote, or from the code repository. With a word when it is nothing that can be kept, whatever the ledger says.
    Fetched(Option<Refused>),
    /// The fetch failed, and the ref has another commit or is gone.
    Not,
}

/// What a look saw, or none when the remote has no ref of the session.
fn look_of(looked: &Looked, name: &RemoteRef) -> Option<Look> {
    Some(Look {
        ledger: looked.seen.at(&RemoteRef::ledger()).cloned(),
        session: looked.seen.at(name)?.clone(),
    })
}
