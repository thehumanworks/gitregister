//! A shell in memory: the queue, the state files, a ledger, session trees, the files of the agents, and what Git says.
//! It answers the questions of a round as the real shell does, or with the faults that a test plants, and does what the
//! round says.

use std::collections::{BTreeMap, BTreeSet};

use register_core::capture::{
    self, Captured, Decision, Known, Limits, Neutral, Now, Prepared, Rules, Settings, Source,
    Stored, is_to_be_mixed, prepare, to_compare,
};
use register_core::drain::round::{
    Directory, Ended, Found, LookAt, LookedAt, Opening, Searched, StateFile, States, Stock,
    Unlisted, Written, begin,
};
use register_core::drain::{
    Carried, Content, Family, Fault, File, History, LogLine, Looked, Parsed, Reflog, Refused,
    Remembered, Replacements, SessionFacts, SessionState, Standing, SubSessions, Tried,
};
use register_core::event::{self, AbsolutePath, Body, EventName};
use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId, Time};
use register_core::json::{self};
use register_core::ledger::Ledger;
use register_core::plan::{BlobId, Snapshot, Transcript};
use register_core::record::{self, Link, Manifest, Record, Scope, Tombstone};
use register_core::redaction::{Options, redact_transcript};

use crate::events::{HERE, bytes, name, path, time, transcript_of};
use crate::format::{FORMAT, given, moment, read_facts, read_for_capture};

const SECOND: u64 = 1_000_000_000;
/// The most bytes of a transcript.
const MAX_BYTES: usize = 4000;

/// A commit as Git has it.
#[derive(Clone, Debug)]
pub struct Made {
    pub time: Time,
    pub changed: BTreeMap<Vec<u8>, Option<Time>>,
    pub standing: Standing,
}

/// The snapshots of a session.
type Tree = BTreeMap<SnapshotId, (Manifest, Vec<u8>)>;

/// What a drain keeps of the transcripts that it read, each with its text and whether it was known then that the session was
/// outside.
pub type Learned = BTreeMap<SessionKey, (String, bool, Remembered)>;

pub type FailedWrite = BTreeSet<(CommitId, CommitId)>;

#[derive(Clone, Default)]
pub struct World {
    pub now: u64,
    pub is_paused: bool,
    /// Somebody pauses capture when a round has begun.
    pub is_paused_meanwhile: bool,
    pub queue: BTreeMap<String, Vec<u8>>,
    /// What rewrites replaced for which the queue that a round is given has no place.
    pub replaced: Replacements,
    /// What Git prints of the reflog of `HEAD`, by worktree, and which of them were read since the test last looked.
    pub reflogs: BTreeMap<String, String>,
    pub read_reflogs: Vec<String>,
    pub states: BTreeMap<(Directory, SessionId), Vec<u8>>,
    pub tried: Vec<u8>,
    pub ledger: Ledger,
    pub trees: BTreeMap<SessionKey, Tree>,
    /// The files of the agents. Their sizes tell their states apart.
    pub transcripts: BTreeMap<String, String>,
    pub commits: BTreeMap<CommitId, Made>,
    /// What goes wrong.
    pub unreadable: BTreeSet<String>,
    /// Files that were there when their directory was listed, and are not when they are looked at.
    pub missing: BTreeSet<String>,
    pub excluded: BTreeSet<SessionKey>,
    /// The sessions whose tree in the store is of a newer format.
    pub newer_trees: BTreeSet<SessionKey>,
    /// Whether the user has named secrets, so that the rules have no name.
    pub has_secrets: bool,
    pub store_fails: bool,
    /// When requested, the origin and destination of every rewritten link in each failed store plan.
    pub failed_writes: Option<Vec<FailedWrite>>,
    /// The sessions whose file in `sessions/` cannot be written.
    pub unwritten: BTreeSet<SessionId>,
    /// What those files would say, by what the last turn knew.
    pub lost: BTreeMap<SessionId, SessionState>,
    /// The events that were in the queue when a round could not read the file in `sessions/` of their session. The test that looks at
    /// them forgets them.
    pub unread_states: BTreeSet<String>,
    /// Whether the files that only save work cannot be written, which nobody is told.
    pub cache_fails: bool,
    pub search_fails: bool,
    /// Why the state files are not all known.
    pub unlisted: Option<Unlisted>,
    /// The files that lie outside the folders of their agent.
    pub outside: BTreeSet<String>,
    /// The symbolic links, with what they lead to.
    pub symlinks: BTreeMap<String, String>,
    /// The directories that say nothing about the scope of a session.
    pub neutral: Neutral,
    /// How many transcripts a round takes, if there is a limit. It takes one in any case.
    pub room: Option<usize>,
    /// The top directories of the worktrees.
    pub worktrees: Vec<String>,
    /// The files that an agent writes to: each gets one more line after it was read.
    pub growing: BTreeSet<String>,
    /// After how many more writes the process ends, if it does before its work is done.
    pub writes: Option<usize>,
    /// What the rounds of this drain keep of the transcripts that they read.
    pub remembered: Learned,
    /// How many rounds there were.
    pub rounds: usize,
    /// Sees the world before and after each round.
    pub watch: Option<fn(&World, &World)>,
    /// What was asked for, since the test last looked.
    pub reads: Vec<SessionKey>,
    /// Sessions whose redacted facts showed work here when this commit event was last considered.
    /// Two events for the same commit can be in different worktrees (D106).
    pub direct: BTreeMap<String, BTreeSet<SessionKey>>,
    /// The sessions of which it was asked who started them.
    pub asked_above: Vec<SessionKey>,
    /// How many rounds asked what the store has of the sessions whose files cannot be used.
    pub asked_stored: usize,
    /// Whether that question gets no answer.
    pub is_store_silent: bool,
    /// The directories that came with each question about a session.
    pub directories: Vec<Vec<AbsolutePath>>,
    /// What each question said of a place outside.
    pub are_outside: Vec<bool>,
    pub git: usize,
    pub log: Vec<LogLine>,
    pub set_aside: Vec<String>,
    /// The content of the events that were set aside, for a test that puts them back.
    pub failed: BTreeMap<String, Vec<u8>>,
    /// The debug texts of the steps, when the test wants them.
    pub shown: Option<Vec<String>>,
}

impl World {
    pub fn new(now: u64) -> World {
        World {
            now,
            worktrees: vec![HERE.to_string()],
            ..World::default()
        }
    }

    pub fn add(&mut self, n: u64, body: Body) {
        assert!(
            self.queue
                .insert(name(n).to_string(), bytes(body))
                .is_none()
        );
    }

    pub fn write(&mut self, session: &str, text: &str) {
        self.transcripts
            .insert(transcript_of(session), text.to_string());
    }

    /// A commit at `at` that changed the files, none of which was there before.
    pub fn made(&mut self, id: &CommitId, at: u64, files: &[&str]) {
        let changed = files.iter().map(|file| (file.as_bytes().to_vec(), None));
        let made = Made {
            time: time(at),
            changed: changed.collect(),
            standing: Standing::Here,
        };
        self.commits.insert(id.clone(), made);
    }

    /// Adds an entry to the reflog of a worktree.
    pub fn moves(&mut self, worktree: &str, commit: &CommitId, message: &str) {
        let reflog = self.reflogs.entry(worktree.to_string()).or_default();
        *reflog = format!("{} {message}\n{reflog}", commit.as_str());
    }

    /// From now on the state files of these sessions cannot be written, or they can again.
    pub fn fail_states(&mut self, sessions: &[&str], fails: bool) {
        for session in sessions {
            let id = SessionKey::new(session).unwrap().id().clone();
            match fails {
                true => self.unwritten.insert(id),
                false => self.unwritten.remove(&id),
            };
        }
    }

    pub fn purge(&mut self, session: &SessionKey) {
        let tombstone = Tombstone::new(session.clone(), None, time(1));
        let record = Record::new(record::Body::Tombstone(tombstone)).unwrap();
        self.ledger.insert(record);
    }

    /// The links that the ledger has, each as session, kind and evidence.
    pub fn links(&self) -> Vec<String> {
        let mut links = Vec::new();
        for (_, bytes) in self.ledger.files() {
            if let Ok(record::Parsed::Known(record)) = record::parse(bytes)
                && let record::Body::Link(link) = record.body()
            {
                links.push(say(link));
            }
        }
        links.sort();
        links
    }

    /// The scopes of the snapshots that the ledger has.
    pub fn scopes(&self) -> Vec<Scope> {
        let files = self.ledger.files();
        let scopes = files.filter_map(|(_, bytes)| match record::parse(bytes) {
            Ok(record::Parsed::Known(record)) => match record.body() {
                record::Body::Session(entry) => Some(entry.body().scope()),
                _ => None,
            },
            _ => None,
        });
        scopes.collect()
    }

    pub fn has_event(&self, n: u64) -> bool {
        self.queue.contains_key(&name(n).to_string())
    }

    /// Whether the file in `sessions/` is there and cannot be read.
    pub fn is_state_unread(&self, session: &SessionId) -> bool {
        let file = (Directory::Sessions, session.clone());
        self.unreadable.contains(session.as_str()) && self.states.contains_key(&file)
    }

    /// The events in the queue of sessions of which that is so.
    pub fn of_unread_states(&self) -> BTreeSet<String> {
        let events = self.queue.iter();
        let events = events.filter(|(_, bytes)| match event::parse(bytes) {
            Ok(event::Parsed::Known(event)) => match event.body() {
                Body::Session(event) => self.is_state_unread(event.session.id()),
                _ => false,
            },
            _ => false,
        });
        events.map(|(name, _)| name.clone()).collect()
    }

    pub fn state(&self, session: &SessionKey) -> Option<SessionState> {
        let bytes = self
            .states
            .get(&(Directory::Sessions, session.id().clone()))?;
        match SessionState::parse(bytes) {
            Ok(Parsed::Known(state)) => Some(state),
            _ => None,
        }
    }

    /// What `tried` says, or nothing when a later version wrote it.
    pub fn tried(&self) -> Tried {
        match Tried::parse(&self.tried) {
            Ok(Parsed::Known(tried)) => tried,
            Ok(Parsed::Newer) => Tried::new(),
            other => panic!("{other:?}"),
        }
    }

    /// How often an event failed. There is no file as long as nothing was noted.
    pub fn tries(&self, event: &EventName) -> u64 {
        match self.tried.is_empty() {
            true => 0,
            false => self.tried().count(event),
        }
    }

    /// Rounds until there is no more to do.
    pub fn drain(&mut self) -> Vec<Ended> {
        let mut rounds: Vec<Ended> = Vec::new();
        loop {
            let carried = rounds.last().map(|round| round.carried.clone());
            let ended = self.round(carried.unwrap_or_default());
            let is_last = !ended.more || self.writes == Some(0);
            rounds.push(ended);
            if is_last {
                return rounds;
            }
            assert!(rounds.len() < 100, "the drain does not end");
        }
    }

    /// The same for a drain that gives its lock back after every round. The result is the last one.
    pub fn drain_in_turns(&mut self) -> Ended {
        let mut carried = Carried::default();
        for _ in 0..100 {
            let ended = self.round(carried);
            if !ended.more {
                return ended;
            }
            let is_there = |event: &EventName| self.queue.contains_key(&event.to_string());
            // The rules are the same, so what it knows of the transcripts goes on.
            self.lost.clear();
            carried = ended.carried.for_next_turn(is_there);
        }
        panic!("the drain does not end");
    }

    fn rules(&self) -> Rules {
        let secrets: &[String] = match self.has_secrets {
            true => &["a secret of the user".to_string()],
            false => &[],
        };
        Rules::new(secrets, &[], "1.0").unwrap()
    }

    /// Whether the process still lives to write something. A write is one change of the store, or one file.
    fn can_write(&mut self) -> bool {
        match &mut self.writes {
            Some(0) => false,
            Some(left) => {
                *left -= 1;
                true
            }
            None => true,
        }
    }

    /// One round, from its first question to its last answer.
    pub fn round(&mut self, carried: Carried) -> Ended {
        let before = self.watch.map(|watch| (watch, self.clone()));
        let ended = self.a_round(carried);
        self.rounds += 1;
        if let Some((watch, before)) = before {
            watch(&before, self);
        }
        ended
    }

    fn a_round(&mut self, carried: Carried) -> Ended {
        if carried == Carried::default() {
            self.remembered.clear();
            self.lost.clear();
        }
        let files = self.queue.iter().map(|(name, bytes)| File {
            name: name.clone(),
            content: match self.unreadable.contains(name) {
                true => Content::Unreadable,
                false => Content::Bytes(bytes.clone()),
            },
        });
        let tried = match self.tried.is_empty() {
            true => Ok(Parsed::Known(Tried::new())),
            false => Tried::parse(&self.tried),
        };
        let mut markers = BTreeSet::new();
        let mut events = BTreeSet::new();
        let mut has_commits = false;
        for bytes in self.queue.values() {
            let Ok(event::Parsed::Known(event)) = event::parse(bytes) else {
                continue;
            };
            match event.body() {
                Body::Commit(commit) => {
                    has_commits = true;
                    markers.extend(commit.markers.sessions());
                }
                Body::Session(event) => {
                    events.insert(event.session.clone());
                }
                _ => {}
            }
        }
        if has_commits {
            markers.extend(events.into_iter().filter(|session| {
                !self
                    .states
                    .contains_key(&(Directory::Sessions, session.id().clone()))
            }));
        }
        let mut news: BTreeSet<SessionKey> = BTreeSet::new();
        for session in markers.into_iter().filter(|session| self.has_news(session)) {
            news.extend(self.above(&session));
            news.insert(session);
        }
        let begun = begin(Opening {
            files: files.collect(),
            others: BTreeSet::new(),
            replaced: self.replaced.clone(),
            news,
            carried,
            tried,
            now: time(self.now),
            is_paused: self.is_paused,
            worktrees: self.worktrees.iter().map(|one| path(one)).collect(),
        });

        let asked = begun.states();
        let unread = self.of_unread_states();
        self.unread_states.extend(unread);
        let mut states = BTreeMap::new();
        for ((directory, id), bytes) in &self.states {
            let is_asked = match &asked {
                States::Of(ids) => ids.contains(id),
                States::All => true,
            };
            if *directory == Directory::Sessions && is_asked {
                let found = match self.unreadable.contains(id.as_str()) {
                    true => Found::Unreadable,
                    false => Found::Bytes(SessionState::parse(bytes)),
                };
                states.insert(id.clone(), found);
            }
        }
        let begun = match (&asked, self.unlisted) {
            (States::All, Some(why)) => begun.unlisted(why),
            _ => begun,
        };
        let folded = begun.answer(states);

        let mut held = Held {
            had_room: folded.had_room().clone(),
            ..Held::default()
        };
        let families = self.look_at_all(folded.sessions(), &mut held);
        let captured = folded.answer(families);
        let above = captured.silent().into_iter();
        let above = above.map(|ask| (ask.session.clone(), self.above(ask.session)));
        let above: BTreeMap<_, _> = above.collect();
        self.asked_above.extend(above.keys().cloned());
        let captured = captured.with_above(above);
        self.show(&captured);

        let ledger = self.ledger.clone();
        let sorted = captured.answer(&ledger);
        let mut standing = BTreeMap::new();
        let mut considered = Vec::new();
        for (name, commit) in sorted.commits() {
            self.git += 1;
            if self.worktrees.len() > 1 {
                considered.push((name, commit.worktree.clone()));
            }
            if let Some(made) = self.commits.get(&commit.commit) {
                standing.insert(name, made.standing);
            }
        }
        let mut here = BTreeSet::new();
        for (name, rewrite) in sorted.rewrites() {
            self.git += 1;
            let mut one = Standing::Here;
            for (_, new) in rewrite.pairs.as_slice() {
                match self.commits.get(new).map(|made| made.standing) {
                    Some(Standing::Here) => {
                        here.insert(new.clone());
                    }
                    Some(Standing::Unreached | Standing::Gone) | None => {}
                    Some(other) => one = other,
                }
            }
            standing.insert(name, one);
        }
        for commit in sorted.on_the_way() {
            if self.commits.get(&commit).map(|made| made.standing) == Some(Standing::Here) {
                here.insert(commit);
            }
        }
        let mut reflogs = BTreeMap::new();
        for worktree in sorted.worktrees(&standing, &here) {
            let name = worktree.as_str().to_string();
            if let Some(printed) = self.reflogs.get(&name) {
                reflogs.insert(worktree, Reflog::parse(printed.as_bytes()));
            }
            self.read_reflogs.push(name);
        }
        let matched = sorted.answer(&standing, here, &reflogs);

        let mut asks = matched.sessions();
        let mut searched = BTreeMap::new();
        let mut places = BTreeMap::new();
        let searches = matched.searches();
        for search in &searches {
            let place = transcript_of(search.session.as_str());
            if self.search_fails {
                searched.insert(search.session.clone(), Searched::Failed(Fault::Unreadable));
            } else if self.transcripts.contains_key(&place) {
                places.insert(search.session.clone(), path(&place));
            } else {
                let found = match self.facts_in_store(search.session) {
                    Some(facts) => {
                        let main = Looked::AsCaptured(facts);
                        held.note_work(&self.worktrees, search.session, &main);
                        Searched::Stored {
                            transcript: self.captured_from(search.session),
                            family: Box::new(Family::alone(main)),
                        }
                    }
                    None => Searched::NotFound,
                };
                searched.insert(search.session.clone(), found);
            }
        }
        for search in &searches {
            if let Some(transcript) = places.get(search.session) {
                asks.push(LookAt {
                    session: search.session,
                    transcript,
                    directories: Vec::new(),
                    workspaces_missing: false,
                    is_outside: false,
                    last: search.at,
                    is_required: search.is_required,
                });
            }
        }
        self.asked_stored += usize::from(matched.asks_store());
        let mut families = self.look_at_all(asks, &mut held);
        for (event, tree) in considered {
            let work = held.work.get(tree.as_str()).cloned().unwrap_or_default();
            self.direct.insert(event.to_string(), work);
        }
        for (session, family) in &mut families {
            family.stored = self.stored(session, family);
        }
        for (session, transcript) in places.clone() {
            let family = Box::new(families.remove(&session).unwrap());
            searched.insert(session, Searched::Found { transcript, family });
        }
        let known = matched.known().into_iter();
        let known =
            known.map(|(ask, family)| (ask.session.clone(), self.stored(ask.session, family)));
        let stored = known.collect();
        let weighed = matched.answer(match self.is_store_silent {
            true => Err(Fault::Git),
            false => Ok(LookedAt {
                families,
                searched,
                stored,
            }),
        });

        let mut histories = BTreeMap::new();
        for ask in weighed.commits() {
            self.git += 1;
            let made = &self.commits[ask.commit];
            let mut changed = made.changed.clone();
            changed.retain(|path, _| ask.paths.iter().any(|asked| asked.as_bytes() == path));
            let time = made.time;
            histories.insert(ask.event, Ok(History { time, changed }));
        }
        self.show(&weighed);
        let drafted = weighed.answer(&histories);
        self.show(&drafted);

        let mut stock = BTreeMap::new();
        for (session, writing) in drafted.captures() {
            let kept = writing.kept.iter().map(|id| Snapshot {
                manifest: self.trees[session][id].0.clone(),
                transcript: Transcript::Kept(BlobId::new(&"a".repeat(40)).unwrap()),
            });
            let one = Stock {
                prepared: held.prepared[session],
                old: None,
                kept: kept.collect(),
            };
            stock.insert(session.clone(), one);
        }
        let writings = drafted.captures().into_iter();
        let writings: Vec<_> = writings
            .map(|(session, writing)| (session.clone(), writing.clone()))
            .collect();
        let (planned, plan) = drafted.plan(None, &stock);
        // When there is nothing to write, nothing fails.
        let written = match self.store_fails && !plan.is_empty() {
            true => Written::Failed(Fault::Git),
            false => Written::Whole,
        };
        if let Some(attempts) = &mut self.failed_writes
            && matches!(written, Written::Failed(_))
        {
            let pairs = plan.files().filter_map(|(_, bytes)| {
                let Ok(record::Parsed::Known(record)) = record::parse(bytes) else {
                    return None;
                };
                let record::Body::Link(link) = record.body() else {
                    return None;
                };
                Some((link.origin()?.clone(), link.commit().clone()))
            });
            attempts.push(pairs.collect());
        }
        if !self.store_fails && !plan.is_empty() && self.can_write() {
            for (_, bytes) in plan.files() {
                match record::parse(bytes) {
                    Ok(record::Parsed::Known(record)) => assert!(self.ledger.insert(record)),
                    other => panic!("{other:?}"),
                }
            }
            let refs: BTreeSet<&SessionId> = plan.session_refs().map(|(id, _)| id).collect();
            for (session, writing) in writings {
                assert!(refs.contains(session.id()));
                let tree = self.trees.entry(session.clone()).or_default();
                tree.retain(|id, _| writing.kept.contains(id));
                let transcript = held.prepared[&session].transcript().as_bytes().to_vec();
                let id = writing.manifest.snapshot_id().clone();
                tree.insert(id, (writing.manifest, transcript));
            }
        }
        if written == Written::Whole {
            for (session, (text, is_outside, looked)) in std::mem::take(&mut held.read) {
                let is_stored = stock.contains_key(&session);
                if let Some(kept) = Remembered::of(looked, is_stored) {
                    self.remembered.insert(session, (text, is_outside, kept));
                }
            }
        }
        self.show(&planned);
        let applied = planned.answer(written);
        self.show(&applied);

        let mut unwritten = BTreeSet::new();
        let files = applied.files().into_iter();
        let (states, cache): (Vec<_>, Vec<_>) =
            files.partition(|file| file.directory == Directory::Sessions);
        for file in states {
            if self.unwritten.contains(&file.session) {
                let Ok(Parsed::Known(state)) = SessionState::parse(&file.bytes) else {
                    panic!("{file:?}");
                };
                self.lost.insert(file.session.clone(), state);
                unwritten.insert(file.session);
            } else {
                self.lost.remove(&file.session);
                self.write_states(vec![file]);
            }
        }
        let ended = applied.answer(&unwritten);
        if let Some(tried) = &ended.tried
            && self.can_write()
        {
            self.tried = tried.encode().unwrap();
        }
        if !self.cache_fails {
            self.write_states(cache);
        }
        self.finish(&ended);
        ended
    }

    fn write_states(&mut self, files: Vec<StateFile>) {
        for file in files {
            if self.can_write() {
                self.states
                    .insert((file.directory, file.session), file.bytes);
            }
        }
    }

    /// Whether there is something new of a session that no event tells of.
    fn has_news(&self, session: &SessionKey) -> bool {
        let captured = (Directory::Captured, session.id().clone());
        let captured = self.states.get(&captured);
        let captured = captured.map(|bytes| Captured::parse(bytes));
        let Some(state) = self.state(session) else {
            return captured.is_some();
        };
        let at = state.transcript().as_str();
        let Some(text) = self.transcripts.get(at) else {
            return false;
        };
        let now = Now {
            path: at,
            bytes: text.len() as u64,
            modified: Some(changed_at(text)),
        };
        let has_changed = match captured {
            Some(Some(Parsed::Known(captured))) => captured.has_changed(&[now]),
            _ => true,
        };
        state.is_silent() && has_changed
    }

    /// The file that this clone captured a session from.
    fn captured_from(&self, session: &SessionKey) -> Option<AbsolutePath> {
        let captured = (Directory::Captured, session.id().clone());
        match Captured::parse(self.states.get(&captured)?)? {
            Parsed::Known(captured) => Some(path(&captured.path)),
            Parsed::Newer => None,
        }
    }

    /// The facts of the last capture of a session, if the store has it as a current one: those of `facts/`, or what its transcript
    /// in the store says.
    pub fn facts_in_store(&self, session: &SessionKey) -> Option<SessionFacts> {
        let file = |directory| self.states.get(&(directory, session.id().clone()));
        let captured = match file(Directory::Captured).and_then(|bytes| Captured::parse(bytes)) {
            Some(Parsed::Known(captured)) => Some(captured.snapshot),
            _ => None,
        };
        let state = self.ledger.session(session)?;
        let current = state.current();
        let captured = captured.filter(|snapshot| current.contains(snapshot));
        let snapshot = captured.or_else(|| current.first().cloned())?;
        if let Some(Ok(Parsed::Known(facts))) =
            file(Directory::Facts).map(|one| SessionFacts::parse(one))
            && *facts.snapshot() == snapshot
        {
            return Some(facts);
        }
        let (_, transcript) = self.trees.get(session)?.get(&snapshot)?;
        self.facts_of(session, snapshot, transcript)
    }

    /// What can be known of a session: what its file says and, when that cannot be used, what the store has.
    pub fn facts(&self, session: &SessionKey) -> Option<SessionFacts> {
        let place = transcript_of(session.as_str());
        let is_broken = self.unreadable.contains(&place) || self.missing.contains(&place);
        match self.transcripts.get(&place).filter(|_| !is_broken) {
            Some(text) if text.len() <= MAX_BYTES => {
                let snapshot = SnapshotId::new(&"a".repeat(64)).unwrap();
                self.facts_of(session, snapshot, text.as_bytes())
            }
            _ => self.facts_in_store(session),
        }
    }

    fn facts_of(
        &self,
        session: &SessionKey,
        snapshot: SnapshotId,
        transcript: &[u8],
    ) -> Option<SessionFacts> {
        let rules = self.rules();
        let options = Options {
            custom: rules.custom(),
            max_bytes: usize::MAX,
            line: json::Limits::TRANSCRIPT_LINE,
        };
        let redacted = redact_transcript(transcript, &options).unwrap().transcript;
        SessionFacts::read(snapshot, FORMAT, given(session), &redacted, read_facts)
    }

    /// The session that started one, as its file says or, when that is gone, the ledger.
    fn parent(&self, session: &SessionKey) -> Option<SessionKey> {
        match self.transcripts.get(&transcript_of(session.as_str())) {
            Some(text) => says(text, "parent").and_then(|parent| SessionKey::new(&parent)),
            None => self.ledger.session(session)?.parent().cloned(),
        }
    }

    /// A session with those below it, by the first lines of the files, each with its transcript.
    pub fn family(&self, main: &SessionKey) -> Vec<(SessionKey, &String)> {
        let texts = self.transcripts.values();
        let named =
            texts.filter_map(|text| Some((SessionKey::new(&says(text, "session")?)?, text)));
        named
            .filter(|(session, _)| session == main || self.above(session).contains(main))
            .collect()
    }

    /// The sessions above one.
    pub fn above(&self, session: &SessionKey) -> Vec<SessionKey> {
        let mut above: Vec<SessionKey> = Vec::new();
        while let Some(parent) = self.parent(above.last().unwrap_or(session))
            && parent != *session
            && !above.contains(&parent)
        {
            above.push(parent);
        }
        above
    }

    /// The sessions below one by the ledger, on every level.
    pub fn below(&self, main: &SessionKey) -> BTreeSet<SessionKey> {
        let states = self.ledger.sessions();
        let mut below = BTreeSet::from([main.clone()]);
        loop {
            let count = below.len();
            for state in &states {
                if state.parent().is_some_and(|parent| below.contains(parent)) {
                    below.insert(state.session().clone());
                }
            }
            if below.len() == count {
                below.remove(main);
                return below;
            }
        }
    }

    fn show(&mut self, step: &impl std::fmt::Debug) {
        if let Some(shown) = &mut self.shown {
            shown.push(format!("{step:?}"));
        }
    }

    fn finish(&mut self, ended: &Ended) {
        // Every event is in one place.
        let names = |events: &[EventName]| events.iter().map(ToString::to_string).collect();
        let (settled, kept): (Vec<String>, Vec<String>) =
            (names(&ended.settled), names(&ended.kept));
        let mut all: Vec<&String> = [&settled, &kept, &ended.left, &ended.set_aside]
            .into_iter()
            .flatten()
            .collect();
        let count = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), count, "an event is in two places: {ended:?}");
        for name in &settled {
            assert!(!self.can_write() || self.queue.remove(name).is_some());
        }
        for name in &ended.set_aside {
            if !self.can_write() {
                continue;
            }
            let bytes = self.queue.remove(name).unwrap();
            self.failed.insert(name.clone(), bytes);
            self.set_aside.push(name.clone());
        }
        self.log.extend(ended.log.iter().cloned());
    }

    /// Looks at families: first at what is required, then at the transcripts for which no round of this drain had room, and then at
    /// the others.
    fn look_at_all(
        &mut self,
        asks: Vec<LookAt<'_>>,
        held: &mut Held,
    ) -> BTreeMap<SessionKey, Family> {
        let relatives: Vec<Relatives> = asks.iter().map(|ask| self.relatives(ask)).collect();
        let had_room = held.had_room.clone();
        for pass in 0..3 {
            for (ask, relatives) in asks.iter().zip(&relatives) {
                for (session, at) in &relatives.members {
                    let is_now = match pass {
                        0 => ask.is_required,
                        1 => !had_room.contains(session),
                        _ => true,
                    };
                    if is_now {
                        self.look_for(ask, session, at, held);
                    }
                }
            }
        }
        let mut families = BTreeMap::new();
        for (ask, relatives) in asks.iter().zip(relatives) {
            let directories = ask.directories.iter();
            self.directories
                .push(directories.copied().cloned().collect());
            self.are_outside.push(ask.is_outside);
            let main = self.look_for(ask, ask.session, ask.transcript.as_str(), held);
            held.note_work(&self.worktrees, ask.session, &main);
            let mut family = Family::alone(main);
            for (level, (session, at)) in relatives.levels.iter().zip(&relatives.members).skip(1) {
                let looked = self.look_for(ask, session, at, held);
                family.subs.add(*level, session.clone(), looked);
            }
            (0..relatives.left_out).for_each(|_| family.subs.leave_out());
            family.above = self.above(ask.session);
            let subs = family.subs.iter().map(|(session, _)| session);
            let parents = subs.filter_map(|session| {
                let state = self.ledger.session(session)?;
                Some((session.clone(), state.parent()?.clone()))
            });
            family.parents = parents.collect();
            assert!(families.insert(ask.session.clone(), family).is_none());
        }
        families
    }

    /// What the store has of those of a family whose files cannot be used, or are gone.
    fn stored(&self, main: &SessionKey, family: &Family) -> BTreeMap<SessionKey, SessionFacts> {
        let members = [(main, &family.main)].into_iter();
        let members: Vec<_> = members.chain(family.subs.iter()).collect();
        let below = members.iter().flat_map(|(session, _)| self.below(session));
        let mut wanted: BTreeSet<SessionKey> = below.collect();
        for (session, looked) in members {
            match matches!(looked, Looked::Failed(_) | Looked::Refused(_)) {
                true => wanted.insert(session.clone()),
                false => wanted.remove(session),
            };
        }
        let facts = |session: SessionKey| Some((session.clone(), self.facts_in_store(&session)?));
        wanted.into_iter().filter_map(facts).collect()
    }

    fn look_for(
        &mut self,
        ask: &LookAt<'_>,
        session: &SessionKey,
        at: &str,
        held: &mut Held,
    ) -> Looked {
        let room = self.room;
        if ask.is_required {
            self.room = None;
        }
        let looked = self.look(session, at, (ask.last, ask.is_outside), held);
        self.room = room;
        looked
    }

    /// The main session and those that it started, by the first lines of the files.
    fn relatives(&self, ask: &LookAt<'_>) -> Relatives {
        let mut found = Relatives {
            members: vec![(ask.session.clone(), ask.transcript.as_str().to_string())],
            levels: vec![0],
            left_out: 0,
        };
        let mut room = SubSessions::new();
        let mut parents = vec![ask.session.as_str().to_string()];
        for level in 1.. {
            let mut children = Vec::new();
            for (path, text) in &self.transcripts {
                let (Some(session), Some(parent)) = (says(text, "session"), says(text, "parent"))
                else {
                    continue;
                };
                if !parents.contains(&parent) {
                    continue;
                }
                if room.has_room(level) {
                    let session = SessionKey::new(&session).unwrap();
                    room.add(level, session.clone(), Looked::Purged);
                    found.members.push((session, path.clone()));
                    found.levels.push(level);
                } else {
                    found.left_out += 1;
                }
                children.push(session);
            }
            if children.is_empty() {
                break;
            }
            parents = children;
        }
        found
    }

    /// The paths without any symbolic link.
    fn resolve(&self, paths: &[String]) -> Vec<String> {
        let resolve = |path: &String| {
            let mut links = self.symlinks.iter();
            let found = links.find_map(|(link, real)| {
                let below = path.strip_prefix(link.as_str())?;
                (below.is_empty() || below.starts_with('/')).then(|| format!("{real}{below}"))
            });
            found.unwrap_or_else(|| path.clone())
        };
        paths.iter().map(resolve).collect()
    }

    /// `last` is the time of the last event, and whether one said that the session was outside.
    fn look(
        &mut self,
        session: &SessionKey,
        at: &str,
        last: (Time, bool),
        held: &mut Held,
    ) -> Looked {
        // A file is looked at once in a round, also when its agent writes on. One that had no room can be required later.
        let had_no_room =
            |looked: &&Looked| matches!(looked, Looked::NoRoom | Looked::Remembered(_));
        let seen = held.seen.get(session);
        if let Some(looked) = seen.filter(|one| self.room.is_some() || !had_no_room(one)) {
            return looked.clone();
        }
        let (text, reads) = (self.transcripts.get(at).cloned(), self.reads.len());
        let looked = self.look_at(session, at, last, held);
        held.seen.insert(session.clone(), looked.clone());
        if let Some(text) = text.filter(|_| self.reads.len() > reads) {
            let read = (text, last.1, looked.clone());
            held.read.insert(session.clone(), read);
        }
        looked
    }

    fn look_at(
        &mut self,
        session: &SessionKey,
        at: &str,
        (last, is_outside): (Time, bool),
        held: &mut Held,
    ) -> Looked {
        let state = self.ledger.session(session);
        if state.as_ref().is_some_and(|state| state.purged()) {
            return Looked::Purged;
        }
        if self.excluded.contains(session) {
            return Looked::Excluded;
        }
        if self.outside.contains(at) {
            return Looked::Refused(Refused::Outside);
        }
        if self.unreadable.contains(at) {
            return Looked::Failed(Fault::Unreadable);
        }
        let text = self.transcripts.get(at).cloned();
        let Some(text) = text.filter(|_| !self.missing.contains(at)) else {
            return Looked::Failed(Fault::Missing);
        };
        let rules = self.rules();
        let file = |directory| self.states.get(&(directory, session.id().clone()));
        let captured = match file(Directory::Captured).and_then(|bytes| Captured::parse(bytes)) {
            Some(Parsed::Known(captured)) => Some(captured),
            _ => None,
        };
        let facts = file(Directory::Facts).map(|bytes| SessionFacts::parse(bytes));
        let modified = changed_at(&text);
        let now = Now {
            path: at,
            bytes: text.len() as u64,
            modified: Some(modified),
        };
        let current = state.as_ref().map_or(&[][..], |state| state.current());
        let tree = self.trees.get(session).cloned().unwrap_or_default();
        let is_to_be_mixed = is_to_be_mixed(is_outside, state.as_ref());
        if let (Some(captured), Some(Ok(Parsed::Known(facts)))) = (&captured, facts)
            && captured.is_of(&[now], &rules)
            && captured.snapshot == *facts.snapshot()
            && current.contains(&captured.snapshot)
            && tree.contains_key(&captured.snapshot)
            && !is_to_be_mixed
        {
            return Looked::AsCaptured(facts);
        }
        let remembered = self.remembered.get(session);
        let remembered = remembered.filter(|(before, was_outside, _)| {
            *before == text && (*was_outside || !is_to_be_mixed)
        });
        let remembered = remembered.map(|(_, _, remembered)| remembered);
        let is_here = |remembered: &Remembered| {
            let snapshot = remembered.snapshot();
            snapshot.is_some_and(|snapshot| tree.contains_key(snapshot))
        };
        let known = |one: &&Remembered| {
            let looked = one.instead_of_reading(state.as_ref(), is_here(one));
            looked.cloned()
        };
        if let Some(looked) = remembered.as_ref().and_then(known) {
            return looked;
        }
        if self.is_paused || self.is_paused_meanwhile {
            return Looked::Paused;
        }
        if (self.room).is_some_and(|room| held.prepared.len() >= room.max(1)) {
            let remembered = remembered.map(Remembered::without_room);
            return remembered.unwrap_or(Looked::NoRoom);
        }
        self.reads.push(session.clone());
        if self.growing.contains(at) {
            let more = moment(self.now + self.reads.len() as u64);
            *self.transcripts.get_mut(at).unwrap() += &more;
        }
        let is_its = text.starts_with(&format!("{{\"session\":\"{}\"", session.as_str()));
        if !text.contains('\n') {
            return Looked::Refused(Refused::Begun);
        }
        if !is_its {
            return Looked::Refused(Refused::OtherSession);
        }
        let source = Source {
            path: leak(at.to_string()),
            bytes: leak(text).as_bytes(),
            size: now.bytes,
            parts: &[],
            modified: last,
            settled: Some(modified),
            format: FORMAT,
            session: Box::leak(Box::new(session.clone())),
            directory: None,
            is_outside,
        };
        let limits = Limits {
            bytes: MAX_BYTES,
            lines: 1000,
            line: json::Limits::TRANSCRIPT_LINE,
        };
        let settings = Settings {
            rules: &rules,
            limits,
            worktrees: &self.worktrees,
        };
        let mut prepared = match prepare(source, &settings, read_for_capture) {
            Ok(prepared) => prepared,
            Err(refusal) => return Looked::Refused(Refused::from(&refusal)),
        };
        // As `import` does, before the decision: the manifest is made there.
        let directories = self.resolve(prepared.directories());
        let files = self.resolve(prepared.files());
        let worktrees = self.resolve(settings.worktrees);
        prepared.decide_scope(&directories, &files, &worktrees, &self.neutral);
        if self.newer_trees.contains(session) {
            return Looked::Refused(Refused::Newer);
        }
        let local = tree.iter().filter(|(id, _)| current.contains(id));
        let local: Vec<Manifest> = local.map(|(_, (manifest, _))| manifest.clone()).collect();
        let known = Known {
            state: state.as_ref(),
            local: &local,
            captured: captured.as_ref(),
        };
        let wanted = to_compare(&prepared, &known);
        let longer: Vec<Stored<'_>> = wanted
            .iter()
            .map(|snapshot| Stored {
                snapshot,
                transcript: &tree[snapshot].1,
            })
            .collect();
        let decision = capture::decide(&prepared, &known, &longer).unwrap();
        let snapshot = match &decision {
            Decision::Write(writing) => writing.manifest.snapshot_id().clone(),
            Decision::Unchanged { snapshot, .. } | Decision::Known { snapshot } => snapshot.clone(),
            Decision::Purged => panic!("it was looked at before"),
        };
        let facts = SessionFacts::read(
            snapshot,
            FORMAT,
            given(session),
            prepared.transcript(),
            read_facts,
        );
        held.prepared
            .insert(session.clone(), Box::leak(Box::new(prepared)));
        Looked::Read {
            decision,
            facts: facts.unwrap(),
            before: captured.map(|captured| captured.snapshot),
        }
    }
}

/// A main session with those that it started, each with its file and its level.
struct Relatives {
    members: Vec<(SessionKey, String)>,
    levels: Vec<usize>,
    left_out: usize,
}

/// What the first line of a transcript says.
fn says(text: &str, key: &str) -> Option<String> {
    let line = text.lines().next().unwrap_or_default();
    let line = json::parse(line.as_bytes(), json::Limits::TRANSCRIPT_LINE).ok()?;
    line.get(key)?.as_str().map(str::to_string)
}

/// What the shell prepared in a round. It lives as long as the tests.
#[derive(Default)]
struct Held {
    work: BTreeMap<String, BTreeSet<SessionKey>>,
    /// The sessions that an earlier round of the drain had room for.
    had_room: BTreeSet<SessionKey>,
    prepared: BTreeMap<SessionKey, &'static Prepared<'static>>,
    /// The answers so far.
    seen: BTreeMap<SessionKey, Looked>,
    /// The transcripts that were read, each with its text, what an event said of a place outside, and the answer.
    read: BTreeMap<SessionKey, (String, bool, Looked)>,
}

impl Held {
    /// Only facts handed to the round for a main session count. A file that the shell
    /// could have read, a child or a hook directory is not direct evidence for it.
    fn note_work(&mut self, roots: &[String], session: &SessionKey, main: &Looked) {
        use std::path::{Component, Path};
        if roots.len() < 2 {
            return;
        }
        let facts = match main {
            Looked::Read {
                decision: Decision::Purged,
                ..
            } => return,
            Looked::Read { facts, .. } | Looked::AsCaptured(facts) | Looked::Remembered(facts) => {
                facts
            }
            _ => return,
        };
        let calls = facts.session().calls;
        let paths = facts
            .edited()
            .chain(calls.iter().filter_map(|call| call.cwd));
        for path in paths.map(Path::new) {
            if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
                continue;
            }
            let ancestors = roots.iter().filter(|root| path.starts_with(root));
            if let Some(root) = ancestors.max_by_key(|root| Path::new(root).components().count()) {
                self.work
                    .entry(root.clone())
                    .or_default()
                    .insert(session.clone());
            }
        }
    }
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// A link in words.
pub fn say(link: &Link) -> String {
    let tags: Vec<String> = link.evidence().iter().map(record::Evidence::tag).collect();
    let (session, kind) = (link.session().as_str(), link.kind().as_str());
    format!("{session} {kind} {}", tags.join(" "))
}

/// When a file with this text was changed last.
fn changed_at(text: &str) -> u64 {
    // A file that was deleted and written again can be as long as before, and it has another time all the same.
    let mark = text
        .bytes()
        .fold(0, |mark: u64, byte| (mark * 31 + u64::from(byte)) % SECOND);
    text.len() as u64 * 100 * SECOND + mark
}
