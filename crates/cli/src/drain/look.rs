//! Looking at one transcript: as far as `capture::decide`, in the order that `LookAt` gives.

use std::collections::{BTreeMap, BTreeSet};

use register_adapters::Format;
use register_core::capture::{
    Captured, Decision, Neutral, Part, Prepared, Settings, Source, Stored, decide, prepare,
    to_compare,
};
use register_core::drain::round::{Directory, Stock};
use register_core::drain::{Fault, Looked, Parsed, Refused, SessionFacts};
use register_core::event::AbsolutePath;
use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId, Time};
use register_core::ledger::{Ledger, SessionState};
use register_core::redaction::{Options, redact_transcript};
use register_host::SnapshotFiles;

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

/// The most bytes of `state/facts/<session id>` (FORMATS section 6).
const MAX_FACTS: u64 = 32 * 1024 * 1024;

/// A file that was read, with what a capture borrows of it.
pub struct Taken {
    session: SessionKey,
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
    view: Option<View>,
    pub places: Places,
    neutral: BTreeMap<&'static str, Neutral>,
    taken: &'s Arena<Taken>,
    prepared: &'p Arena<Prepared<'s>>,
    /// What this clone captured last of each session, as far as it was asked for.
    captured: BTreeMap<SessionKey, Captured>,
    /// The answers so far: a file is looked at once in a round, also when its session is asked about by itself and as one
    /// that another started.
    pub seen: BTreeMap<SessionKey, Looked>,
    /// Of the captures that are to be written.
    pub stock: BTreeMap<SessionKey, Stock<'p>>,
    /// The files `captured/` and `facts/` that a newer version wrote. They are left as they are.
    pub newer: BTreeSet<(Directory, SessionId)>,
    /// The files that were read, as they were then.
    pub read: BTreeMap<SessionKey, BTreeSet<Seen>>,
    /// How many bytes it holds.
    pub held: usize,
}

/// What an earlier round of the drain found out about a session from these files. Whatever the store or the state files say
/// of it by now, it is not read once more while they are as they were: a drain that has little room would read the same
/// files in each round and never come to those after them.
pub struct Known {
    pub files: BTreeSet<Seen>,
    pub looked: Looked,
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
            held: 0,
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
            let id = session.id().as_str();
            let path = format!("{}/state/captured/{id}", layout.register());
            match captured(self.machine, &path) {
                Some(Parsed::Known(captured)) => {
                    self.captured.insert(SessionKey::clone(session), captured);
                }
                Some(Parsed::Newer) => {
                    let id = session.id().clone();
                    self.newer.insert((Directory::Captured, id));
                }
                None => {}
            }
        }
        let snapshots = self.captured.iter();
        let snapshots = snapshots
            .filter(|(session, _)| sessions.contains(session))
            .map(|(session, captured)| (session, &captured.snapshot));
        view.look_for(self.machine, layout, snapshots);
    }

    /// The file that this clone captured the session from.
    pub fn captured_from(&self, session: &SessionKey) -> Option<AbsolutePath> {
        AbsolutePath::new(&self.captured.get(session)?.path)
    }

    /// The facts of a current snapshot of a session whose file cannot be used. The link decision is made from what is stored
    /// (ARCHITECTURE section 5.2), so it does not need the file.
    pub fn stored_facts(&mut self, session: &SessionKey) -> Option<SessionFacts> {
        let captured = self.captured.get(session).map(|one| one.snapshot.clone());
        let current = self.view()?.state(session)?.current();
        let captured = captured.filter(|snapshot| current.contains(snapshot));
        let snapshot = captured.or_else(|| current.first().cloned())?;
        if let Some(facts) = self.facts(session)
            && *facts.snapshot() == snapshot
        {
            return Some(facts);
        }
        let mut store = open(self.machine, self.around.layout);
        let content = store
            .read_session_content(session, Some(&snapshot))
            .ok()??;
        self.facts_of(session, snapshot, content.transcript()?)
    }

    /// The facts of a transcript that the store has. It is redacted, and only what the kernel redacted is read for facts,
    /// so it is redacted once more, which finds nothing new, or what the rules of today find.
    fn facts_of(
        &self,
        session: &SessionKey,
        snapshot: SnapshotId,
        transcript: &[u8],
    ) -> Option<SessionFacts> {
        let options = Options {
            custom: self.around.config.rules.custom(),
            // It was within the limit when it was stored.
            max_bytes: usize::MAX,
            line: limits(&self.around.config).line,
        };
        let redacted = redact_transcript(transcript, &options).ok()?;
        let format = format_of(session).as_str();
        SessionFacts::read(snapshot, format, &redacted.transcript, stated)
    }

    /// Looks at the transcript of a session, which these files are together. `last` is the time of its last event.
    pub fn look(
        &mut self,
        session: &SessionKey,
        files: &[String],
        last: Time,
        is_required: bool,
    ) -> Looked {
        let looked = self.try_look(session, files, last, is_required);
        looked.unwrap_or_else(Looked::Failed)
    }

    fn try_look(
        &mut self,
        session: &SessionKey,
        files: &[String],
        last: Time,
        is_required: bool,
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
        let captured = self.captured.get(session).cloned();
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
        if let Some(facts) = facts.filter(is_of_it) {
            return Ok(Looked::AsCaptured(facts));
        }
        let known = self.around.known.get(session);
        if let Some(known) = known.filter(|known| known.files == seen(&found)) {
            return Ok(known.looked.clone());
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
        if !is_required && self.held > 0 && needed > MAX_HELD {
            return Ok(Looked::NoRoom);
        }
        // The clock comes first, so that every change after the reading is later than that.
        let read_at = self.machine.now();
        let Some((bytes, found)) = read_parts(self.machine, session, found, limit)? else {
            return Ok(Looked::Refused(Refused::TooLarge));
        };
        self.read.insert(session.clone(), seen(&found));
        let format = format_of(session);
        match read::header(&bytes, Some(format.as_str())) {
            Ok((_, stated)) if stated == *session => {}
            _ => return Ok(Looked::Refused(Refused::OtherSession)),
        }
        let is_excluded = read::is_excluded(
            self.machine,
            &bytes,
            format,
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
            modified: last,
            settled: taken.file.modified,
            format: format.as_str(),
            session: &taken.session,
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
                _ => self.facts_of(session, snapshot.clone(), transcript),
            },
            None => {
                let transcript = prepared.transcript();
                SessionFacts::read(snapshot.clone(), format.as_str(), transcript, stated)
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

    /// What `facts/` has of the session. A file that is damaged or cannot be read counts as none.
    fn facts(&mut self, session: &SessionKey) -> Option<SessionFacts> {
        let id = session.id();
        let register = self.around.layout.register();
        let path = format!("{register}/state/facts/{}", id.as_str());
        let bytes = self.machine.read_file(&path, MAX_FACTS).ok()?;
        match SessionFacts::parse(&bytes).ok()? {
            Parsed::Known(facts) => Some(facts),
            Parsed::Newer => {
                self.newer.insert((Directory::Facts, id.clone()));
                None
            }
        }
    }
}
