//! The sessions in which a writing call of a commit is looked for, and their transcripts. `why` and `export` look at the same ones
//! (ARCHITECTURE section 5.7).

use std::borrow::Cow;
use std::collections::BTreeSet;

use register_adapters::{AdapterError, Entries, Moment, Status, Tool};
use register_core::ids::{CommitId, SessionKey, SnapshotId, Time};
use register_core::ledger::{Ledger, SessionState};
use register_core::query::{SessionFacts, session_facts};
use register_core::session_tree::SessionTreeProblem;
use register_core::written::{Call, with_started};
use register_host::{Host, Layout, StoreError};

use crate::content::{self, Content, contents, has_moved};
use crate::named::whole_ledger;
use crate::place::open;
use crate::view::Shown;

/// How often the store is read again when somebody wrote meanwhile.
pub const MAX_RESTARTS: usize = 3;

/// A session that is looked at.
pub struct Looked {
    pub facts: SessionFacts,
    pub content: Content,
    /// Whether it has a link to a commit that was asked about. The others were started by one that has.
    pub is_linked: bool,
}

impl Looked {
    pub fn shown(&self) -> Shown<'_> {
        Shown {
            facts: &self.facts,
            content: &self.content,
            is_touched: false,
            // Not said here: it is about the session and not about the line.
            started: None,
        }
    }

    /// What they are ordered by: when it began, or else when it ended, and then its name. Of several that wrote the same the
    /// last one counts.
    pub fn order(&self) -> (Option<Time>, &SessionKey) {
        let body = self.shown().body();
        let start = body.map(|body| body.started().unwrap_or(body.ended()));
        (start, &self.facts.key)
    }
}

/// What the ledger said when it was read.
pub struct Register {
    head: Option<CommitId>,
    pub ledger: Ledger,
    /// Whether that is all of it. A part has only the sessions that were asked for, and not who started which.
    pub is_whole: bool,
    /// Each session that another one started, with that one.
    started: Vec<(SessionKey, SessionKey)>,
}

impl Register {
    /// Reads the ledger, or what it has of these sessions when it is too large. That it is costs as much to find out as to
    /// read it, so who knows it says so.
    pub fn read(
        machine: &mut impl Host,
        layout: &Layout,
        linked: &BTreeSet<SessionKey>,
        is_too_large: bool,
    ) -> Result<Register, StoreError> {
        let mut store = open(machine, layout);
        let head = store.ledger_head()?;
        let whole = match &head {
            Some(_) if is_too_large => None,
            Some(head) => whole_ledger(&mut store, head)?,
            None => Some(Ledger::new()),
        };
        let is_whole = whole.is_some();
        let ledger = match (whole, &head) {
            (None, Some(head)) => {
                let ids: Vec<_> = linked.iter().map(|key| key.id().clone()).collect();
                store.read_ledger_part(head, &[], &ids)?.ledger
            }
            (whole, _) => whole.unwrap_or_default(),
        };
        let states = match is_whole {
            true => ledger.sessions(),
            false => Vec::new(),
        };
        let parent =
            |state: &SessionState| Some((state.session().clone(), state.parent()?.clone()));
        Ok(Register {
            started: states.iter().filter_map(parent).collect(),
            head,
            ledger,
            is_whole,
        })
    }

    /// Whether nobody wrote since it was read.
    pub fn is_current(&self, machine: &mut impl Host, layout: &Layout) -> Result<bool, StoreError> {
        Ok(open(machine, layout).ledger_head()? == self.head)
    }

    /// What the ledger has of these sessions, among other things.
    pub fn about(
        &self,
        machine: &mut impl Host,
        layout: &Layout,
        sessions: &BTreeSet<SessionKey>,
    ) -> Result<Cow<'_, Ledger>, StoreError> {
        match &self.head {
            Some(head) if !self.is_whole => {
                let ids: Vec<_> = sessions.iter().map(|key| key.id().clone()).collect();
                let part = open(machine, layout).read_ledger_part(head, &[], &ids)?;
                Ok(Cow::Owned(part.ledger))
            }
            _ => Ok(Cow::Borrowed(&self.ledger)),
        }
    }

    /// These sessions and those that they started, whatever a person said of the commits that they are linked to.
    pub fn reached(&self, linked: &BTreeSet<SessionKey>) -> BTreeSet<SessionKey> {
        with_started(linked, self.started.iter().cloned())
    }

    /// The sessions to look at for each of these commits, given with the ones that are linked to it: these, and those that they
    /// started. None of `without` is looked at, nor what only one of these leads to.
    pub fn looked_at(
        &self,
        commits: &[(&CommitId, BTreeSet<SessionKey>)],
        without: &BTreeSet<SessionKey>,
    ) -> Vec<BTreeSet<SessionKey>> {
        let started = self.started.iter();
        let started = started.filter(|(key, _)| !without.contains(key));
        // A register can have many sessions that have nothing to do with these commits.
        let linked = commits
            .iter()
            .flat_map(|(_, linked)| linked.iter().cloned());
        let near = with_started(&linked.collect(), started.clone().cloned());
        let near = started.filter(|(key, _)| near.contains(key));
        let near: Vec<&(SessionKey, SessionKey)> = near.collect();
        let sessions = commits.iter().map(|(commit, linked)| {
            let linked = linked.difference(without).cloned().collect();
            let mut keys = with_started(&linked, near.iter().copied().cloned());
            if self.is_whole {
                // A person said of these that they did not work on the commit.
                let pairs = self.ledger.pairs_of_commit(commit);
                for pair in pairs.iter().filter(|pair| pair.withdrawn()) {
                    keys.remove(pair.session());
                }
            }
            keys
        });
        sessions.collect()
    }

    /// What the ledger and the store have of these sessions, in the order of their start.
    pub fn look(
        &self,
        machine: &mut impl Host,
        layout: &Layout,
        keys: &BTreeSet<SessionKey>,
        is_linked: impl Fn(&SessionKey) -> bool,
    ) -> Result<Vec<Looked>, StoreError> {
        let facts = keys.iter().map(|key| session_facts(&self.ledger, key));
        let facts: Vec<SessionFacts> = facts.collect();
        let found = contents(machine, layout, &Vec::from_iter(&facts))?;
        let looked = facts.into_iter().zip(found);
        let mut looked: Vec<Looked> = looked
            .map(|(facts, content)| Looked {
                is_linked: is_linked(&facts.key),
                facts,
                content,
            })
            .collect();
        looked.sort_by(|one, other| one.order().cmp(&other.order()));
        Ok(looked)
    }

    /// Whether something of these is not here because somebody wrote since the ledger was read.
    pub fn has_moved(
        &self,
        machine: &mut impl Host,
        layout: &Layout,
        looked: &[Looked],
    ) -> Result<bool, StoreError> {
        let Some(head) = &self.head else {
            return Ok(false);
        };
        let contents: Vec<Content> = looked.iter().map(|one| one.content.clone()).collect();
        has_moved(machine, layout, head, &contents)
    }
}

/// Gives the entries of a session's transcript to `take`, or says what there is instead of them. One transcript is held at a
/// time, and nothing of it after this. Nothing is fetched.
pub fn entries<T>(
    machine: &mut impl Host,
    layout: &Layout,
    session: &Looked,
    take: impl FnOnce(Entries<'_>) -> T,
) -> Result<Result<T, Content>, StoreError> {
    let (Some(current), Content::Here(manifest)) = (session.shown().current(), &session.content)
    else {
        return Ok(Err(session.content.clone()));
    };
    let transcript = match transcript(machine, layout, &session.facts.key, &current.shown) {
        Ok(Some(transcript)) => transcript,
        Ok(None) => return Ok(Err(Content::NotHere)),
        Err(StoreError::Session { error, .. }) if error.problem == SessionTreeProblem::Newer => {
            return Ok(Err(Content::Newer));
        }
        Err(error) if error.is_about_content() => return Ok(Err(Content::Damaged)),
        Err(error) => return Err(error),
    };
    Ok(match content::read(manifest, &transcript) {
        Ok(entries) => Ok(take(entries)),
        Err(AdapterError::UnsupportedFormat | AdapterError::Newer) => Err(Content::Newer),
        Err(_) => Err(Content::Damaged),
    })
}

/// The bytes of a transcript, or none when no place in the store has it.
fn transcript(
    machine: &mut impl Host,
    layout: &Layout,
    key: &SessionKey,
    snapshot: &SnapshotId,
) -> Result<Option<Vec<u8>>, StoreError> {
    let mut store = open(machine, layout);
    let own = match store.read_session(key) {
        Ok(Some(manifests)) => store.read_transcript(&manifests, snapshot),
        Ok(None) => Ok(None),
        Err(error) => Err(error),
    };
    // Nearly always this clone captured it itself, and then no other transcript is read. Else a remote can have served it.
    let is_enough = match &own {
        Ok(transcript) => transcript.is_some(),
        Err(error) => !error.is_about_content(),
    };
    if is_enough {
        return own;
    }
    let content = store.read_shown_content(key, snapshot)?;
    Ok(content.and_then(|content| Some(content.transcript()?.to_vec())))
}

/// A call of an entry with these files and this time, as the search for the one that wrote a line sees it.
pub fn call_of<'e>(files: &'e [String], tool: &'e Tool, at: Option<Moment>) -> Call<'e> {
    Call {
        files,
        args: tool.args.as_ref(),
        at: at.map(Moment::seconds),
        has_failed: matches!(tool.status, Status::Failure | Status::Cancelled),
    }
}
