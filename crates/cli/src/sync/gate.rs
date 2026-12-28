//! Whether anything may be sent to a remote now (REQ-SYNC-001). It is asked before the selection and again before every
//! push, because what holds can change while a command runs. What counts then is what the selection was made from: the
//! decisions of the user, where the remote is, and the ledger of this clone.

use register_core::event::RemoteName;
use register_core::ids::CommitId;
use register_core::sync::consent::{Changed, Resolved, Standing, standing};
use register_core::sync::receive::Last;
use register_core::sync::transport::Remote;
use register_core::sync::{Level, States, check_one_push_url};
use register_host::transport::{Transport, TransportError};
use register_host::{Layout, Limits};

use super::receive::{Asked, Run};
use super::settings::{Key, Settings};
use super::state::Files;
use super::stop::Stop;
use super::synced::{Ended, Published};
use super::unfinished::Known;
use crate::machine::Machine;
use crate::place::open;

/// Whether `sync` would send anything to a remote that has to go there, as far as that shows without asking one. What cannot be
/// read here lets `sync` send nothing, so it is a no and not an error.
pub fn would_send(machine: &mut impl Machine, layout: &Layout, remote: &RemoteName) -> bool {
    let Ok(files) = Files::find(machine, layout, remote) else {
        return false;
    };
    let asked = Asked {
        accept: false,
        with_heads: false,
        with_sessions: false,
        is_dry: true,
        limits: Limits::default(),
        program: "",
        before: None,
    };
    let run = Run {
        layout,
        remote,
        files,
        asked: &asked,
    };
    run.is_open_here(machine).unwrap_or(false)
}

/// What was found out about a remote.
pub(super) struct Gate {
    /// The level that holds: the lower one of the configuration's and the consent's.
    pub level: Level,
    /// Where the remote is, when that can be told.
    pub place: Option<Remote>,
    pub answer: Answer,
}

/// What a selection rests on. When any of it is something else just before a push, the selection may have what should stay
/// here now, or be for another place. It has no `Debug`, because a URL can hold a password.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Basis {
    /// Where the remote is. The user agreed to these URLs.
    pub place: Remote,
    pub level: Level,
    /// The remote whose branches and tags say what is published.
    pub commits: Option<RemoteName>,
    /// What is set for each session.
    pub states: States,
    /// The commit of the ledger of this clone. Another command can have recorded that a session was purged, or that it worked
    /// elsewhere too.
    pub ledger: Option<CommitId>,
}

/// What a push rests on. It is looked at once more just before the push.
#[derive(Clone, Copy)]
pub(super) enum Rests<'a> {
    /// What the user agreed to share.
    Consent(&'a Basis),
    /// The same, and what was accepted last from the remote: another program of this clone can accept something newer, and then
    /// what `--restore` is about to put back is old.
    Restore(&'a Basis, &'a Known),
    /// The removal of a session that the user asked for. That needs no consent (ARCHITECTURE section 5.6), but a remote that is
    /// fit for a push and still in the place where it was looked at.
    Removal(&'a Remote),
}

impl Rests<'_> {
    pub(super) fn place(&self) -> &Remote {
        match self {
            Rests::Consent(basis) | Rests::Restore(basis, _) => &basis.place,
            Rests::Removal(place) => place,
        }
    }

    /// Whether the question has to be asked with the lock of the store: a merge that is at work has moved one of the two notes
    /// about what was accepted and not the other.
    pub(super) fn is_asked_with_lock(&self) -> bool {
        matches!(self, Rests::Restore(..))
    }
}

/// Where a remote is, when it may be pushed to. Otherwise the reason, with the place as far as it can be told.
pub(super) type Place = Result<Remote, (Option<Remote>, String)>;

/// Whether something may be sent.
pub(super) enum Answer {
    /// What these decisions allow.
    Open(Basis),
    /// Nothing is to be sent, and that is as it should be.
    NotShared,
    /// Nothing may be sent until somebody acts.
    Closed(Published, String),
}

impl Run<'_> {
    /// The gate, and what stops the later steps of `sync` before they reach a remote: the state files, the note of what was
    /// accepted, and the remote that says which commits are published. `sync` meets each of them where it needs it.
    fn is_open_here(&self, machine: &mut impl Machine) -> Result<bool, Stop> {
        let Answer::Open(basis) = self.gate(machine)?.answer else {
            return Ok(false);
        };
        self.may_use_files(machine)?;
        if self.known(machine)?.last() == Last::Unreadable {
            return Ok(false);
        }
        let Some(commits) = &basis.commits else {
            return Ok(true);
        };
        let place = Transport::new(machine, self.layout).remote(commits);
        Ok(place.is_ok())
    }

    pub(super) fn gate(&self, machine: &mut impl Machine) -> Result<Gate, Stop> {
        let settings = Settings::read(machine).map_err(|error| self.of_host(error))?;
        let set = settings.of(self.remote);
        let consent = self.files.consent(machine);
        let consent = consent.map_err(|error| self.of_host(error))?;
        let place = self.place(machine)?;
        let agreed = consent
            .as_ref()
            .map_or(Level::None, |consent| consent.level());
        let level = set.level.unwrap_or(Level::None).min(agreed);
        let share = format!("'{} share {}'", self.asked.program, self.remote.as_str());
        let again = |changed: Changed, what: &str| {
            let problem = format!(
                "{what}, so nothing goes there until you agree again: {share} shows what would be shared and where, and agrees to it."
            );
            Answer::Closed(Published::ShareAgain(changed), problem)
        };
        let answer = match (&place, &set.level, &set.commits) {
            (_, Ok(Level::None), _) => Answer::NotShared,
            (Err((_, refusal)), ..) => Answer::Closed(
                Published::Unfit,
                format!("{refusal}. Until then nothing goes there."),
            ),
            (_, Err(_), _) => {
                let changed = Changed {
                    level: true,
                    ..Changed::default()
                };
                let key = Key::Share.of(self.remote);
                again(
                    changed,
                    &format!("{key} is none of the levels none, ledger and all"),
                )
            }
            (.., Err(_)) => {
                let changed = Changed {
                    commits: true,
                    ..Changed::default()
                };
                let key = Key::Commits.of(self.remote);
                again(changed, &format!("{key} is not the name of a remote"))
            }
            (Ok(place), Ok(level), Ok(commits)) => {
                let now = Resolved {
                    fetch: place.fetch_urls(),
                    push: place.push_urls(),
                    commits: commits.as_ref(),
                };
                match standing(consent.as_ref(), *level, now) {
                    Standing::Never => Answer::NotShared,
                    Standing::Good(level) => {
                        let states = self.states(machine)?;
                        // It is looked at last, so that nothing recorded before the answer is missed.
                        let ledger = open(machine, self.layout).ledger_head();
                        Answer::Open(Basis {
                            place: place.clone(),
                            level,
                            commits: commits.clone(),
                            states,
                            ledger: ledger.map_err(|error| self.of_store(error))?,
                        })
                    }
                    Standing::Changed(changed) => {
                        again(changed, &what_changed(changed, consent.is_some()))
                    }
                }
            }
        };
        Ok(Gate {
            level,
            place: place.map_or_else(|(place, _)| place, Some),
            answer,
        })
    }

    /// Where the remote is now, and whether it may be pushed to whatever was agreed to.
    pub(super) fn place(&self, machine: &mut impl Machine) -> Result<Place, Stop> {
        match Transport::new(machine, self.layout).remote(self.remote) {
            Ok(place) => Ok(match refusal(self.remote, &place) {
                None => Ok(place),
                Some(refusal) => Err((Some(place), refusal)),
            }),
            Err(TransportError::Refused(refusal)) => Ok(Err((None, refusal.to_string()))),
            Err(error) => Err(self.of_transport(error)),
        }
    }

    /// Asks once more, just before something is sent, and with the lock where the push takes one. When the answer is not
    /// what the push rests on, the run starts again, and says what holds then.
    pub(super) fn still_open(
        &self,
        machine: &mut impl Machine,
        rests: Rests<'_>,
    ) -> Result<(), Ended> {
        let is_open = match rests {
            Rests::Consent(basis) | Rests::Restore(basis, _) => {
                let answer = self.gate(machine).map_err(Ended::here)?.answer;
                let is_open = matches!(answer, Answer::Open(now) if now == *basis);
                match rests {
                    Rests::Restore(_, known) if is_open => {
                        self.known(machine).map_err(Ended::here)? == *known
                    }
                    _ => is_open,
                }
            }
            Rests::Removal(before) => {
                let now = self.place(machine).map_err(Ended::here)?;
                now.is_ok_and(|now| now == *before)
            }
        };
        is_open.then_some(()).ok_or(Ended::Moved)
    }
}

/// Why nothing may be pushed to a remote, whatever was agreed to.
fn refusal(remote: &RemoteName, place: &Remote) -> Option<String> {
    let refused = place.check_push().map_err(|refusal| refusal.to_string());
    let several = check_one_push_url(remote, place).map_err(|several| several.to_string());
    refused.and(several).err()
}

/// What is not as the user agreed to it, in words.
fn what_changed(changed: Changed, had_consent: bool) -> String {
    let level = match had_consent {
        true => "the configuration has a higher level than the one that was agreed to",
        false => "nobody agreed on this machine to share with it",
    };
    let all = [
        (changed.urls, "its URLs are not those that were agreed to"),
        (changed.level, level),
        (
            changed.commits,
            "another remote is to say which commits are published than was agreed to",
        ),
    ];
    let changed = all.into_iter().filter(|(has_changed, _)| *has_changed);
    let changed: Vec<&str> = changed.map(|(_, what)| what).collect();
    changed.join(", and ")
}
