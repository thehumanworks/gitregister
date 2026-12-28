//! Whether anything may be sent to a remote now (REQ-SYNC-001). It is asked before the selection and again before every
//! push, because what holds can change while a command runs. What counts then is what the selection was made from: the
//! decisions of the user, where the remote is, whether commits are to be signed, and the ledger of this clone.

use register_core::event::RemoteName;
use register_core::ids::CommitId;
use register_core::sync::consent::{Changed, Resolved, Standing, standing};
use register_core::sync::receive::Last;
use register_core::sync::sign::{Key as SigningKey, Required, Signing};
use register_core::sync::transport::Remote;
use register_core::sync::{Level, States, check_one_push_url};
use register_host::transport::{Transport, TransportError};
use register_host::{Layout, Limits};

use super::receive::{Asked, Run};
use super::settings::{Key, Settings};
use super::state::Files;
use super::stop::Stop;
use super::synced::{Ended, Published};
use crate::advice;
use crate::config::ConfigError;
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
    /// The key for the commit that is published, when that has to be signed.
    pub key: Option<SigningKey>,
}

/// Whether something may be sent.
pub(super) enum Answer {
    /// What these decisions allow.
    Open(Box<Basis>),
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
        if self.last_known(machine)? == Last::Unreadable {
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
        let place = match Transport::new(machine, self.layout).remote(self.remote) {
            Ok(place) => match refusal(self.remote, &place) {
                None => Ok(place),
                Some(refusal) => Err((Some(place), refusal)),
            },
            Err(TransportError::Refused(refusal)) => Err((None, refusal.to_string())),
            Err(error) => return Err(self.of_transport(error)),
        };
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
                    Standing::Good(level) => match key(&settings.signing, self.asked.program) {
                        Err(problem) => Answer::Closed(Published::NotSigned, problem),
                        Ok(key) => {
                            let states = self.states(machine)?;
                            // It is looked at last, so that nothing recorded before the answer is missed.
                            let ledger = open(machine, self.layout).ledger_head();
                            Answer::Open(Box::new(Basis {
                                place: place.clone(),
                                level,
                                commits: commits.clone(),
                                states,
                                ledger: ledger.map_err(|error| self.of_store(error))?,
                                key,
                            }))
                        }
                    },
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

    /// Asks once more, just before something is sent, and with the lock where the push takes one. When the answer is not
    /// what the selection rests on, the run starts again, and says what holds then.
    pub(super) fn still_open(
        &self,
        machine: &mut impl Machine,
        basis: &Basis,
    ) -> Result<(), Ended> {
        match self.gate(machine).map_err(Ended::here)?.answer {
            Answer::Open(now) if now.allows(basis) => Ok(()),
            _ => Err(Ended::Moved),
        }
    }
}

impl Basis {
    /// Whether what rests on `before` may still go. A signed commit may also go when none is required any more, and with which
    /// key it is signed is no question for this clone.
    fn allows(&self, before: &Basis) -> bool {
        let is_signed_enough = before.key.is_some() || self.key.is_none();
        let now = Basis {
            key: before.key.clone(),
            ..self.clone()
        };
        is_signed_enough && now == *before
    }
}

/// The key for the published commit, or none when it needs no signature. The error is for a setting of which that cannot be
/// told, which is never taken for "no".
fn key(signing: &Signing, program: &str) -> Result<Option<SigningKey>, String> {
    match signing.required {
        Required::No => Ok(None),
        Required::Yes => Ok(Some(signing.key.clone())),
        Required::Unknown(key) => {
            let problem = format!(
                "{key} is neither true nor false, so it cannot be told whether its ledger commit has to be signed, and nothing was sent"
            );
            let error = ConfigError::unusable(key, problem);
            Err(advice::of_config(&error, program))
        }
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
