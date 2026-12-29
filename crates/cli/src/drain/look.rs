//! Looking at one transcript: as far as `capture::decide`, in the order that `LookAt` gives.

mod begun;
mod facts;
mod withheld;

use std::collections::{BTreeMap, BTreeSet};

use register_adapters::{AdapterError, Format};
use register_core::capture::{
    Captured, Decision, Given, Neutral, Part, Prepared, Settings, Source, Stored, decide,
    is_to_be_mixed, prepare, to_compare,
};
use register_core::drain::round::{Directory, LookAt, Stock};
use register_core::drain::{Fault, FileStamp, Looked, Parsed, Refused, Remembered, SessionFacts};
use register_core::event::AbsolutePath;
use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::{Ledger, SessionState};
use register_host::SnapshotFiles;

pub use begun::is_only_begun;
pub use facts::MAX_FACTS;

use super::arena::Arena;
use super::files::{Seen, now, parts, read_parts, seen, there};
use super::is_paused;
use super::places::{Places, format_of};
use super::round::Around;
use super::stated::stated;
use super::view::View;
use crate::import::tree::Compared;
use crate::import::{captured, neutral, read};
use crate::machine::Machine;
use crate::place::open;
use crate::redact::limits;
use crate::worktrees;

/// The most bytes of transcripts, before and after redaction together, that a round holds. The transcripts that a round
/// has to take are not refused for it.
const MAX_HELD: usize = 64 * 1024 * 1024;

/// A file that was read, with what a capture borrows of it.
pub struct Taken {
    session: SessionKey,
    directory: Option<String>,
    is_outside: bool,
    bytes: Vec<u8>,
    /// The first file.
    file: Part,
    /// The others.
    parts: Vec<Part>,
}

/// What a round finds out about transcripts, and what it holds on to until they are written.
pub struct Looker<'l, 'r, 'p, 's: 'p, M> {
    pub machine: &'l mut M,
    pub around: &'l mut Around<'r>,
    /// The commit of the ledger, or why it is not known.
    head: Result<Option<CommitId>, Fault>,
    /// What the store knows. None before somebody asks for it, and when it cannot be read.
    pub view: Option<View>,
    pub places: Places,
    neutral: BTreeMap<&'static str, Neutral>,
    taken: &'s Arena<Taken>,
    prepared: &'p Arena<Prepared<'s>>,
    /// What this clone captured last of each session, as far as it was asked for.
    captured: BTreeMap<SessionKey, Option<Captured>>,
    /// The answers so far: a file is looked at once in a round, also when its session is asked about by itself and as one
    /// that another started. Only one for which there was no room is looked at again, when it is required.
    pub seen: BTreeMap<SessionKey, Looked>,
    /// Of the captures that are to be written.
    pub stock: BTreeMap<SessionKey, Stock<'p>>,
    /// The files `captured/` and `facts/` that a newer version wrote. They are left as they are.
    pub newer: BTreeSet<(Directory, SessionId)>,
    /// The files that were read, as they were then, and whether it was known that the session was outside.
    pub read: BTreeMap<SessionKey, (BTreeSet<Seen>, bool)>,
    /// Metadata at the time of the answer, including cache hits. No further stat after deciding.
    observed: BTreeMap<SessionKey, FileStamp>,
    /// How many bytes it holds.
    pub held: usize,
    /// Whether `register.exclude` covers what the store has of a session, as far as it was asked for.
    withheld: BTreeMap<SessionKey, bool>,
    /// The sessions that an earlier round of the drain had room for. The others come before them.
    pub had_room: BTreeSet<SessionKey>,
    /// Whether commits are in the queue, so that it is asked who started the sessions.
    pub has_commits: bool,
    /// The sessions whose entries in the ledger could not be read when it was asked about all of them.
    pub damaged: BTreeSet<SessionId>,
}

/// What an earlier round of the drain found out about a session from these files.
pub struct Known {
    pub files: BTreeSet<Seen>,
    /// Whether it was known then that the session was outside.
    pub is_outside: bool,
    pub looked: Remembered,
}

impl<'l, 'r, 'p, 's: 'p, M: Machine> Looker<'l, 'r, 'p, 's, M> {
    pub fn new(
        machine: &'l mut M,
        around: &'l mut Around<'r>,
        head: Result<Option<CommitId>, Fault>,
        taken: &'s Arena<Taken>,
        prepared: &'p Arena<Prepared<'s>>,
    ) -> Self {
        Looker {
            machine,
            around,
            head,
            view: None,
            places: Places::default(),
            neutral: BTreeMap::new(),
            taken,
            prepared,
            captured: BTreeMap::new(),
            seen: BTreeMap::new(),
            stock: BTreeMap::new(),
            newer: BTreeSet::new(),
            read: BTreeMap::new(),
            observed: BTreeMap::new(),
            held: 0,
            withheld: BTreeMap::new(),
            had_room: BTreeSet::new(),
            has_commits: false,
            damaged: BTreeSet::new(),
        }
    }

    /// What the store knows, or none when it cannot be read.
    fn view(&mut self) -> Option<&View> {
        if self.view.is_none()
            && let Ok(head) = &self.head
        {
            self.view = View::new(self.machine, self.around.layout, head.clone()).ok();
        }
        self.view.as_ref()
    }

    /// Whether the ledger says that the session was purged, as far as it was asked about it.
    pub fn is_purged(&self, session: &SessionKey) -> bool {
        let state = self.view.as_ref().and_then(|view| view.state(session));
        state.is_some_and(SessionState::purged)
    }

    /// What the ledger has of these commits.
    pub fn links(&mut self, commits: &[CommitId]) -> Result<Ledger, Fault> {
        self.view().ok_or(Fault::Git)?;
        let view = self.view.as_ref().ok_or(Fault::Git)?;
        view.links(self.machine, self.around.layout, commits)
    }

    /// Asks all that Git has to say about these sessions at once, before they are looked at one by one: what the ledger
    /// has of them, and whether what their files gave the last time is still here.
    pub fn prepare<'k>(&mut self, sessions: impl IntoIterator<Item = &'k SessionKey>) {
        let sessions = sessions.into_iter();
        let sessions: BTreeSet<&SessionKey> = sessions
            .filter(|session| !self.seen.contains_key(*session))
            .collect();
        self.view();
        let layout = self.around.layout;
        let Some(view) = &mut self.view else {
            return;
        };
        // One that cannot be asked about now is asked about alone when it is looked at.
        let _ = view.learn(self.machine, layout, sessions.iter().copied());
        for session in &sessions {
            self.learn_captured(session);
        }
        let Some(view) = &mut self.view else {
            return;
        };
        let captured = self.captured.iter();
        let captured = captured
            .filter_map(|(session, captured)| Some((session, &captured.as_ref()?.snapshot)));
        let known = self.around.known.iter();
        let known = known.filter_map(|(session, known)| Some((session, known.looked.snapshot()?)));
        // Mostly the two are the same.
        let snapshots: BTreeSet<_> = captured.chain(known).collect();
        let snapshots = snapshots.into_iter();
        let snapshots = snapshots.filter(|(session, _)| sessions.contains(session));
        view.look_for(self.machine, layout, snapshots);
    }

    /// Asks the ledger about these sessions and about every other one that the store has, so that those below them are known whose
    /// files are gone.
    pub fn learn_store<'k>(
        &mut self,
        sessions: impl IntoIterator<Item = &'k SessionKey>,
    ) -> Result<(), Fault> {
        self.view();
        let view = self.view.as_mut().ok_or(Fault::Git)?;
        self.damaged = view.learn_all(self.machine, self.around.layout, sessions)?;
        Ok(())
    }

    /// Reads what this clone captured last of a session, once in a round.
    pub fn learn_captured(&mut self, session: &SessionKey) {
        if self.captured.contains_key(session) {
            return;
        }
        let id = session.id();
        let register = self.around.layout.register();
        let path = format!("{register}/state/captured/{}", id.as_str());
        let captured = match captured(self.machine, &path) {
            Some(Parsed::Known(captured)) => Some(captured),
            Some(Parsed::Newer) => {
                self.newer.insert((Directory::Captured, id.clone()));
                None
            }
            None => None,
        };
        self.captured.insert(session.clone(), captured);
    }

    /// Looks at the transcript of a session, which these files are together: the one that `ask` is about, or one that it
    /// started.
    pub fn look(&mut self, ask: &LookAt<'_>, session: &SessionKey, files: &[String]) -> Looked {
        let looked = self.try_look(ask, session, files);
        looked.unwrap_or_else(Looked::Failed)
    }

    /// A purge, exclusion, pause or failure cannot authorize a watch.
    pub fn observations(&mut self) -> BTreeMap<SessionKey, FileStamp> {
        let mut observed = std::mem::take(&mut self.observed);
        observed.retain(|session, _| match self.seen.get(session) {
            Some(
                Looked::AsCaptured(_) | Looked::Remembered(_) | Looked::Refused(Refused::Begun),
            ) => true,
            Some(Looked::Read { decision, .. }) => !matches!(decision, Decision::Purged),
            _ => false,
        });
        observed
    }

    fn try_look(
        &mut self,
        ask: &LookAt<'_>,
        session: &SessionKey,
        files: &[String],
    ) -> Result<Looked, Fault> {
        let layout = self.around.layout;
        let view = self.view.as_mut().ok_or(Fault::Git)?;
        view.learn(self.machine, layout, [session])?;
        let state = view.state(session).cloned();
        if state.as_ref().is_some_and(SessionState::purged) {
            return Ok(Looked::Purged);
        }
        let mut found = Vec::new();
        for path in files {
            found.push((path.clone(), there(self.machine, path)?));
        }
        let watch = self.has_commits
            && matches!(session.provider(), "codex" | "claude-code")
            && found.iter().all(|(_, file)| !file.is_link);
        if watch {
            self.observed
                .insert(session.clone(), FileStamp::of(&seen(&found)));
        } else {
            self.observed.remove(session);
        }
        let captured = self.captured.get(session).cloned().flatten();
        let rules = &self.around.config.rules;
        let is_same = captured.as_ref();
        let is_same = is_same.filter(|captured| captured.is_of(&now(&found), rules));
        let view = self.view.as_ref();
        let stored = is_same.zip(view);
        let stored = stored.map(|(one, view)| view.files(&one.snapshot));
        if stored == Some(SnapshotFiles::Newer) {
            return Ok(Looked::Refused(Refused::Newer));
        }
        let is_as_captured = stored == Some(SnapshotFiles::Here);
        let facts = self.facts(session).filter(|_| is_as_captured);
        let is_of_it = |facts: &SessionFacts| {
            let captured = captured.as_ref().map(|captured| &captured.snapshot);
            captured == Some(facts.snapshot())
        };
        // What the last capture says of the scope is not true any more. Then the files are read, although they are the same.
        let is_to_be_mixed = is_to_be_mixed(ask.is_outside, state.as_ref());
        if let Some(facts) = facts.filter(is_of_it).filter(|_| !is_to_be_mixed) {
            return Ok(Looked::AsCaptured(facts));
        }
        let known = self.around.known.get(session);
        // An event since then can have said that the session was outside.
        let is_known =
            |known: &&Known| known.files == seen(&found) && (known.is_outside || !is_to_be_mixed);
        let known = known.filter(is_known).map(|known| &known.looked);
        // Another command can have had the lock since, and the store another snapshot of the session, or none.
        let view = self.view.as_ref();
        let still = |known: &Remembered| {
            let files = known.snapshot().zip(view);
            let files = files.map(|(snapshot, view)| view.files(snapshot));
            let is_here = files == Some(SnapshotFiles::Here);
            known.instead_of_reading(state.as_ref(), is_here).cloned()
        };
        if let Some(looked) = known.and_then(still) {
            return Ok(looked);
        }
        // Somebody can have paused the capture since the last one.
        if is_paused(self.machine, layout).map_err(|_| Fault::Unreadable)? {
            return Ok(Looked::Paused);
        }

        let limit = self.around.config.max_bytes;
        let sizes = found.iter().map(|(_, there)| there.metadata.size);
        let size = sizes.fold(0, u64::saturating_add);
        let size = usize::try_from(size).unwrap_or(usize::MAX);
        if size > limit {
            return Ok(Looked::Refused(Refused::TooLarge));
        }
        // After redaction it has about as many bytes again.
        let needed = size.saturating_mul(2).saturating_add(self.held);
        if !ask.is_required && self.held > 0 && needed > MAX_HELD {
            let known = known.map(Remembered::without_room);
            return Ok(known.unwrap_or(Looked::NoRoom));
        }
        // The clock comes first, so that every change after the reading is later than that.
        let read_at = self.machine.now();
        let unpacks = self.places.unpacks;
        let Some((bytes, found)) = read_parts(self.machine, session, found, limit, unpacks)? else {
            return Ok(Looked::Refused(Refused::TooLarge));
        };
        let files = seen(&found);
        if watch && found.iter().all(|(_, file)| !file.is_link) {
            self.observed.insert(session.clone(), FileStamp::of(&files));
        } else {
            self.observed.remove(session);
        }
        self.read.insert(session.clone(), (files, ask.is_outside));
        let format = format_of(session);
        let given = Given {
            session,
            path: found.first().map(|(path, _)| path.as_str()),
            directory: ask.directory().map(AbsolutePath::as_str),
        };
        let known = read::known(given);
        match read::session(&bytes, format, known) {
            Ok(stated) if stated == *session => {}
            // It counts as one with too many lines. Which files it changed cannot be told either.
            Err(AdapterError::TooManyEntries { .. }) => {
                return Ok(Looked::Refused(Refused::Limit));
            }
            Err(error) if is_only_begun(&bytes, session, &error) => {
                return Ok(Looked::Refused(Refused::Begun));
            }
            _ => return Ok(Looked::Refused(Refused::OtherSession)),
        }
        let directories = ask.directories.iter();
        let directories: Vec<&str> = directories.map(|one| one.as_str()).collect();
        let is_excluded = read::is_excluded_known(
            self.machine,
            (&bytes, format, known),
            &directories,
            &self.around.config.exclude,
            &self.around.worktrees,
            &mut self.around.paths,
        );
        if is_excluded {
            return Ok(Looked::Excluded);
        }

        self.held = self.held.saturating_add(bytes.len());
        let mut parts = parts(&found, read_at).into_iter();
        let taken = self.taken.add(Taken {
            session: session.clone(),
            directory: given.directory.map(str::to_string),
            is_outside: ask.is_outside,
            bytes,
            file: parts.next().ok_or(Fault::Missing)?,
            parts: parts.collect(),
        });
        let taken = taken.ok_or(Fault::Unreadable)?;
        let source = Source {
            path: &taken.file.path,
            bytes: &taken.bytes,
            size: taken.file.bytes,
            parts: &taken.parts,
            modified: ask.last,
            settled: taken.file.modified,
            format: format.as_str(),
            session: &taken.session,
            directory: taken.directory.as_deref(),
            is_outside: taken.is_outside,
        };
        let settings = Settings {
            rules: &self.around.config.rules,
            limits: limits(&self.around.config),
            worktrees: &self.around.worktrees,
        };
        let mut prepared = match prepare(source, &settings, read::facts) {
            Ok(prepared) => prepared,
            Err(refusal) => return Ok(Looked::Refused(Refused::from(&refusal))),
        };
        self.decide_scope(&mut prepared, format);

        let view = self.view.as_ref().ok_or(Fault::Git)?;
        let tree = view.tree(self.machine, layout, session)?;
        let Some(mut tree) = tree else {
            return Ok(Looked::Refused(Refused::Newer));
        };
        let wanted = to_compare(&prepared, &tree.known(state.as_ref(), captured.as_ref()));
        let compared = tree.compare(&mut open(self.machine, layout), &prepared, wanted);
        let longer = match compared.map_err(|_| Fault::Git)? {
            Compared::Longer(snapshot, transcript) => Some((snapshot, transcript)),
            Compared::None => None,
            Compared::Gone => return Err(Fault::Git),
        };
        let longer = longer.as_ref().map(|(snapshot, transcript)| Stored {
            snapshot,
            transcript,
        });
        let known = tree.known(state.as_ref(), captured.as_ref());
        let Ok(decision) = decide(&prepared, &known, longer.as_slice()) else {
            return Ok(Looked::Refused(Refused::Limit));
        };
        let snapshot = match &decision {
            Decision::Purged => return Ok(Looked::Purged),
            Decision::Unchanged { snapshot, .. } | Decision::Known { snapshot } => snapshot,
            Decision::Write(writing) => writing.manifest.snapshot_id(),
        };
        // Facts are those of the snapshot that they name. A file that got shorter has fewer than the stored transcript.
        let facts = match &longer {
            Some(Stored { transcript, .. }) => match self.facts(session) {
                Some(facts) if facts.snapshot() == snapshot => Some(facts),
                _ => self.facts_of(given, snapshot.clone(), transcript),
            },
            None => {
                let transcript = prepared.transcript();
                SessionFacts::read(snapshot.clone(), format.as_str(), given, transcript, stated)
            }
        };
        let Some(facts) = facts else {
            return Ok(Looked::Refused(Refused::Limit));
        };
        if let Decision::Write(writing) = &decision {
            let kept = tree.kept(writing).ok_or(Fault::Git)?;
            self.held = self
                .held
                .saturating_add(prepared.transcript().as_bytes().len());
            let prepared = self.prepared.add(prepared).ok_or(Fault::Unreadable)?;
            let stock = Stock {
                prepared,
                old: tree.old,
                kept,
            };
            self.stock.insert(session.clone(), stock);
        }
        let before = captured.map(|captured| captured.snapshot);
        Ok(Looked::Read {
            decision,
            facts,
            before,
        })
    }

    /// The scope of the session, by the names of its places as they are and as they lead, as `import` decides it.
    fn decide_scope(&mut self, prepared: &mut Prepared<'_>, format: Format) {
        let Around {
            worktrees, paths, ..
        } = &mut *self.around;
        let directories = worktrees::resolve(self.machine, prepared.directories(), paths);
        let files = worktrees::resolve(self.machine, prepared.files(), paths);
        if !self.neutral.contains_key(format.as_str()) {
            let neutral = neutral::neutral(self.machine, format, worktrees, paths);
            self.neutral.insert(format.as_str(), neutral);
        }
        if let Some(neutral) = self.neutral.get(format.as_str()) {
            prepared.decide_scope(&directories, &files, worktrees, neutral);
        }
    }
}
