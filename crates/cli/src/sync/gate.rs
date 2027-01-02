//! Whether anything may be sent to a remote now (REQ-SYNC-001). It is asked before the selection and again before every
//! push, because what holds can change while a command runs. What counts then is what the selection was made from: the
//! decisions of the user, where the remote is, whether commits are to be signed, and the ledger of this clone.

use register_core::event::RemoteName;
use register_core::ids::CommitId;
use register_core::sync::consent::{Changed, Consent, Resolved, Standing, standing};
use register_core::sync::receive::Last;
use register_core::sync::sign::{Key as SigningKey, Required, Signing};
use register_core::sync::transport::Remote;
use register_core::sync::{Level, States, check_one_push_url};
use register_host::transport::{Transport, TransportError};
use register_host::{Layout, Limits};

use super::receive::{Asked, By, Run};
use super::settings::{Key, OfRemote, Settings};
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
        by: By::OtherCommand,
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
    pub key: ToSignWith,
}

/// The key for the ledger commit that is published, or none when that needs no signature. The error is the sentence for a setting
/// of which that cannot be told.
pub(super) type ToSignWith = Result<Option<SigningKey>, String>;

/// Whether what was made ready when `before` was set may still go. A signed commit may also go when none is required any more,
/// and with which key it is signed is no question for this clone. When it could not be told before, there is no commit.
fn is_signed_enough(before: &ToSignWith, now: &ToSignWith) -> bool {
    match (before, now) {
        (Err(_), _) | (Ok(Some(_)), Ok(_)) | (Ok(None), Ok(None)) => true,
        (Ok(_), Err(_)) | (Ok(None), Ok(Some(_))) => false,
    }
}

/// What a push rests on. It is looked at once more just before the push.
#[derive(Clone, Copy)]
pub(super) enum Rests<'a> {
    /// What the user agreed to share.
    Consent(&'a Basis),
    /// The removal of a session that the user asked for.
    Removal(&'a Ordered),
}

/// What such a removal rests on. It needs no consent (ARCHITECTURE section 5.6), but a remote that is fit for a push and still in
/// the place where it was looked at, and the commit with the tombstones is signed as any other that is published.
pub(super) struct Ordered {
    pub place: Remote,
    pub key: ToSignWith,
}

impl Rests<'_> {
    pub(super) fn place(&self) -> &Remote {
        match self {
            Rests::Consent(basis) => &basis.place,
            Rests::Removal(ordered) => &ordered.place,
        }
    }

    pub(super) fn key(&self) -> &ToSignWith {
        match self {
            Rests::Consent(basis) => &basis.key,
            Rests::Removal(ordered) => &ordered.key,
        }
    }
}

/// Where a remote is, when it may be pushed to. Otherwise the reason, with the place as far as it can be told.
pub type Place = Result<Remote, (Option<Remote>, String)>;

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

    /// The gate for a run that shares. While it cannot be told whether its commit has to be signed, nothing is sent.
    pub(super) fn gate(&self, machine: &mut impl Machine) -> Result<Gate, Stop> {
        let gate = self.consent(machine)?;
        let problem = match &gate.answer {
            Answer::Open(basis) => basis.key.as_ref().err().cloned(),
            _ => None,
        };
        Ok(match problem {
            None => gate,
            Some(problem) => Gate {
                answer: Answer::Closed(Published::NotSigned, problem),
                ..gate
            },
        })
    }

    /// The same, whatever the settings about signing are. A deletion goes without its tombstone when that cannot be signed.
    pub(super) fn consent(&self, machine: &mut impl Machine) -> Result<Gate, Stop> {
        let settings = Settings::read(machine).map_err(|error| self.of_host(error))?;
        let set = settings.of(self.remote);
        let consent = self.files.consent(machine);
        let consent = consent.map_err(|error| self.of_host(error))?;
        let place = self.place(machine)?;
        let most = consent
            .as_ref()
            .map_or(Level::None, |consent| consent.level());
        let level = set.level.unwrap_or(Level::None).min(most);
        let share = format!("'{} share {}'", self.asked.program, self.remote.as_str());
        let answer = match &place {
            _ if set.level == Ok(Level::None) => Answer::NotShared,
            Err((_, refusal)) => Answer::Closed(
                Published::Unfit,
                format!("{refusal}. Until then nothing goes there."),
            ),
            Ok(place) => match agreed(self.remote, &set, consent.as_ref(), place) {
                Agreed::Never => Answer::NotShared,
                Agreed::Stands { level, commits } => {
                    let states = self.states(machine)?;
                    // It is looked at last, so that nothing recorded before the answer is missed.
                    let ledger = open(machine, self.layout).ledger_head();
                    Answer::Open(Box::new(Basis {
                        place: place.clone(),
                        level,
                        commits,
                        states,
                        ledger: ledger.map_err(|error| self.of_store(error))?,
                        key: key(&settings.signing, self.asked.program),
                    }))
                }
                Agreed::Again(changed, what) => {
                    let problem = format!(
                        "{what}, so nothing goes there until you agree again: {share} shows what would be shared and where, and agrees to it."
                    );
                    Answer::Closed(Published::ShareAgain(changed), problem)
                }
            },
        };
        Ok(Gate {
            level,
            place: place.map_or_else(|(place, _)| place, Some),
            answer,
        })
    }

    /// Where the remote is now, and whether it may be pushed to whatever was agreed to.
    pub(super) fn place(&self, machine: &mut impl Machine) -> Result<Place, Stop> {
        place_of(machine, self.layout, self.remote).map_err(|error| self.of_transport(error))
    }

    /// The key for the commit of a removal that needs no consent.
    pub(super) fn key(&self, machine: &mut impl Machine) -> Result<ToSignWith, Stop> {
        let settings = Settings::read(machine).map_err(|error| self.of_host(error))?;
        Ok(key(&settings.signing, self.asked.program))
    }

    /// Asks once more, just before something is sent, and with the lock where the push takes one. When the answer is not
    /// what the push rests on, the run starts again, and says what holds then.
    pub(super) fn still_open(
        &self,
        machine: &mut impl Machine,
        rests: Rests<'_>,
    ) -> Result<(), Ended> {
        let is_open = match rests {
            Rests::Consent(basis) => {
                let answer = self.consent(machine).map_err(Ended::here)?.answer;
                matches!(answer, Answer::Open(now) if now.allows(basis))
            }
            Rests::Removal(before) => {
                let now = self.place(machine).map_err(Ended::here)?;
                let key = self.key(machine).map_err(Ended::here)?;
                now.is_ok_and(|now| now == before.place) && is_signed_enough(&before.key, &key)
            }
        };
        is_open.then_some(()).ok_or(Ended::Moved)
    }
}

/// Where a remote is now, by the configuration. No remote is asked.
pub fn place_of(
    machine: &mut impl Machine,
    layout: &Layout,
    remote: &RemoteName,
) -> Result<Place, TransportError> {
    match Transport::new(machine, layout).remote(remote) {
        Ok(place) => Ok(match refusal(remote, &place) {
            None => Ok(place),
            Some(refusal) => Err((Some(place), refusal)),
        }),
        Err(TransportError::Refused(refusal)) => Ok(Err((None, refusal.to_string()))),
        Err(error) => Err(error),
    }
}

/// Whether what the user agreed to for a remote still stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Agreed {
    /// Nothing is to be shared with it.
    Never,
    /// The level that may go there, and the remote that says which commits are published.
    Stands {
        level: Level,
        commits: Option<RemoteName>,
    },
    /// What is not as it was agreed to, also in words.
    Again(Changed, String),
}

/// Compares what the configuration says now with what was agreed to.
pub fn agreed(
    remote: &RemoteName,
    set: &OfRemote,
    consent: Option<&Consent>,
    place: &Remote,
) -> Agreed {
    let (level, commits) = match (&set.level, &set.commits) {
        (Err(_), _) => {
            let changed = Changed {
                level: true,
                ..Changed::default()
            };
            let key = Key::Share.of(remote);
            let what = format!("{key} is none of the levels none, ledger and all");
            return Agreed::Again(changed, what);
        }
        (Ok(level), Err(_)) if *level != Level::None => {
            let changed = Changed {
                commits: true,
                ..Changed::default()
            };
            let key = Key::Commits.of(remote);
            return Agreed::Again(changed, format!("{key} is not the name of a remote"));
        }
        (Ok(level), commits) => (*level, commits.as_ref().ok().cloned().flatten()),
    };
    let now = Resolved {
        fetch: place.fetch_urls(),
        push: place.push_urls(),
        commits: commits.as_ref(),
    };
    match standing(consent, level, now) {
        Standing::Never => Agreed::Never,
        Standing::Good(level) => Agreed::Stands { level, commits },
        Standing::Changed(changed) => {
            Agreed::Again(changed, what_changed(changed, consent.is_some()))
        }
    }
}

impl Basis {
    /// Whether what rests on `before` may still go.
    fn allows(&self, before: &Basis) -> bool {
        let now = Basis {
            key: before.key.clone(),
            ..self.clone()
        };
        is_signed_enough(&before.key, &self.key) && now == *before
    }
}

/// What the settings say. One of which it cannot be told is never taken for "no".
fn key(signing: &Signing, program: &str) -> ToSignWith {
    match signing.required {
        Required::No => Ok(None),
        Required::Yes => Ok(Some(signing.key.clone())),
        Required::Unknown(key) => {
            let problem = format!(
                "{key} is neither true nor false, so it cannot be told whether its ledger commit has to be signed, and it was not sent"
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
