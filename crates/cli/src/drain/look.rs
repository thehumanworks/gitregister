//! Looking at one transcript: as far as `capture::decide`, in the order that `LookAt` gives.

use std::collections::{BTreeMap, BTreeSet};

use register_adapters::Format;
use register_core::capture::{
    Captured, Decision, Neutral, Prepared, Settings, Source, Stored, decide, prepare, settled,
    to_compare,
};
use register_core::drain::round::Stock;
use register_core::drain::{Fault, Looked, Parsed, Refused, SessionFacts};
use register_core::ids::{SessionId, SessionKey, Time};
use register_core::ledger::SessionState;
use register_host::{EntryKind, Host, HostError, Metadata};

use super::arena::Arena;
use super::places::Places;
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

/// How often a file is read that changes meanwhile.
const TRIES: usize = 3;

/// A file that was read, with what a capture borrows of it.
pub struct Taken {
    path: String,
    session: SessionKey,
    bytes: Vec<u8>,
}

/// What a round finds out about transcripts, and what it holds on to until they are written.
pub struct Looker<'l, 'r, 'p, 's: 'p, M> {
    pub machine: &'l mut M,
    pub around: &'l mut Around<'r>,
    /// What the store knows, or none when it cannot be read.
    pub view: Option<View>,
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
    /// The sessions whose tree in the store is of a newer version. They are not captured.
    pub newer_trees: BTreeSet<SessionId>,
    /// The sessions of which a newer version wrote `facts/`. That is left as it is.
    pub newer_facts: BTreeSet<SessionId>,
    /// How many bytes it holds.
    pub held: usize,
}

/// The format of the transcripts of a provider. Any other program writes the format that anybody can write.
pub fn format_of(session: &SessionKey) -> Format {
    match session.provider() {
        "claude-code" => Format::ClaudeCodeJsonl,
        "codex" => Format::CodexJsonl,
        _ => Format::GenericJsonl,
    }
}

/// A file of an agent before it is read.
struct There {
    metadata: Metadata,
    is_link: bool,
}

impl<'l, 'r, 'p, 's: 'p, M: Machine> Looker<'l, 'r, 'p, 's, M> {
    pub fn new(
        machine: &'l mut M,
        around: &'l mut Around<'r>,
        view: Option<View>,
        taken: &'s Arena<Taken>,
        prepared: &'p Arena<Prepared<'s>>,
    ) -> Self {
        Looker {
            machine,
            around,
            view,
            places: Places::default(),
            neutral: BTreeMap::new(),
            taken,
            prepared,
            captured: BTreeMap::new(),
            seen: BTreeMap::new(),
            stock: BTreeMap::new(),
            newer_trees: BTreeSet::new(),
            newer_facts: BTreeSet::new(),
            held: 0,
        }
    }

    /// Asks all that Git has to say about these sessions at once, before they are looked at one by one: what the ledger
    /// has of them, and whether what their files gave the last time is still here.
    pub fn prepare<'k>(&mut self, sessions: impl IntoIterator<Item = &'k SessionKey>) {
        let sessions: BTreeSet<&SessionKey> = sessions.into_iter().collect();
        let layout = self.around.layout;
        let Some(view) = &mut self.view else {
            return;
        };
        // One that cannot be asked about now is asked about alone when it is looked at.
        let _ = view.learn(self.machine, layout, sessions.iter().copied());
        for session in sessions {
            let id = session.id().as_str();
            let path = format!("{}/state/captured/{id}", layout.register());
            if let Some(captured) = captured(self.machine, &path) {
                self.captured.insert(session.clone(), captured);
            }
        }
        let snapshots = self.captured.iter();
        let snapshots = snapshots.map(|(session, captured)| (session, &captured.snapshot));
        view.look_for(self.machine, layout, snapshots);
    }

    /// Looks at the transcript of a session at `path`. `last` is the time of its last event.
    pub fn look(
        &mut self,
        session: &SessionKey,
        path: &str,
        last: Time,
        is_required: bool,
    ) -> Looked {
        let looked = self.try_look(session, path, last, is_required);
        looked.unwrap_or_else(Looked::Failed)
    }

    fn try_look(
        &mut self,
        session: &SessionKey,
        path: &str,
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
        let there = there(self.machine, path)?;
        let captured = self.captured.get(session).cloned();
        let is_as_captured = captured.as_ref().is_some_and(|captured| {
            let (size, modified) = (there.metadata.size, there.metadata.modified);
            !there.is_link
                && captured.is_of(path, size, modified, &self.around.config.rules)
                && self
                    .view
                    .as_ref()
                    .is_some_and(|view| view.is_here(&captured.snapshot))
        });
        let facts = self.facts(session).filter(|_| is_as_captured);
        let is_of_it = |facts: &SessionFacts| {
            let captured = captured.as_ref().map(|captured| &captured.snapshot);
            captured == Some(facts.snapshot())
        };
        if let Some(facts) = facts.filter(is_of_it) {
            return Ok(Looked::AsCaptured(facts));
        }

        let limit = self.around.config.max_bytes;
        let size = usize::try_from(there.metadata.size).unwrap_or(usize::MAX);
        if size > limit {
            return Ok(Looked::Refused(Refused::TooLarge));
        }
        // After redaction it has about as many bytes again.
        let needed = size.saturating_mul(2).saturating_add(self.held);
        if !is_required && needed > MAX_HELD {
            return Ok(Looked::NoRoom);
        }
        // The clock comes first, so that every change after the reading is later than that.
        let read_at = self.machine.now();
        let Some((bytes, there)) = read_whole(self.machine, path, there, limit)? else {
            return Ok(Looked::Refused(Refused::TooLarge));
        };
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
            return Ok(Looked::Skipped);
        }

        self.held = self.held.saturating_add(bytes.len());
        let taken = self.taken.add(Taken {
            path: path.to_string(),
            session: session.clone(),
            bytes,
        });
        let taken = taken.ok_or(Fault::Unreadable)?;
        let source = Source {
            path: &taken.path,
            bytes: &taken.bytes,
            modified: last,
            settled: match there.is_link {
                true => None,
                false => settled(there.metadata.modified, read_at),
            },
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
            // To try again cannot help until this program is updated.
            self.newer_trees.insert(session.id().clone());
            return Ok(Looked::Skipped);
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
        let transcript = prepared.transcript();
        let facts = SessionFacts::read(snapshot.clone(), format.as_str(), transcript, stated);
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
        Ok(Looked::Read { decision, facts })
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
                self.newer_facts.insert(id.clone());
                None
            }
        }
    }
}

/// What the filesystem says about a file, and about what a symbolic link leads to.
fn there(host: &mut impl Host, path: &str) -> Result<There, Fault> {
    let own = host.metadata(path).map_err(|error| fault(&error))?;
    let is_link = own.kind == EntryKind::Link;
    let metadata = match is_link {
        true => host.target_metadata(path).map_err(|error| fault(&error))?,
        false => own,
    };
    match metadata.kind {
        EntryKind::File => Ok(There { metadata, is_link }),
        _ => Err(Fault::Unreadable),
    }
}

fn fault(error: &HostError) -> Fault {
    match error.is_not_found() {
        true => Fault::Missing,
        false => Fault::Unreadable,
    }
}

/// The content of a file with what the filesystem says about that very content. None when it is over the limit.
fn read_whole(
    host: &mut impl Host,
    path: &str,
    mut before: There,
    limit: usize,
) -> Result<Option<(Vec<u8>, There)>, Fault> {
    for _ in 0..TRIES {
        let bytes = match host.read_file(path, u64::try_from(limit).unwrap_or(u64::MAX)) {
            Ok(bytes) => bytes,
            Err(HostError::FileTooLarge { .. }) => return Ok(None),
            Err(error) => return Err(fault(&error)),
        };
        let after = there(host, path)?;
        let is_whole = u64::try_from(bytes.len()) == Ok(after.metadata.size);
        if is_whole && before.metadata == after.metadata {
            return Ok(Some((bytes, after)));
        }
        before = after;
    }
    // An agent is writing to it. When it stops there is another event.
    Err(Fault::Unreadable)
}
