//! The files of `events/`. There can be more of them than a drain holds, so the directory is gone through in pieces, and what
//! is kept is what the next round can take (ARCHITECTURE section 5.1).

use std::collections::{BTreeMap, BTreeSet};

use super::news::News;
use register_core::drain::round::Ended;
use register_core::drain::{
    Around, Before, Carried, Content, FAILED, File, MAX_EVENTS, MAX_PAIRS, Queued, Replacements,
    Tried, batch, candidates, is_due, resting,
};
use register_core::event::{self, AbsolutePath, Body, Commit, EventName, Parsed, Rewrite};
use register_core::ids::{CommitId, SessionId, SessionKey, Time};
use register_core::record::Rewrite as How;
use register_host::{Host, HostError, Layout, MAX_DIR_ENTRIES};
use register_kernel::limits::MAX_CANONICAL_BYTES;

/// How many names are held at a time while the directory is gone through.
const PIECE: usize = MAX_DIR_ENTRIES;

/// Of how many files it is remembered what they are, so that they are not opened at each look.
const MAX_REMEMBERED: usize = MAX_DIR_ENTRIES;

/// How long a rebase can take to end after it called its hook, in seconds.
const REBASE_ENDS_WITHIN: u64 = 10;

/// What a file is to a drain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Session,
    Commit,
    /// It is no event, or could not be read.
    Bad,
    Rewrite {
        pairs: usize,
        how: How,
        /// The last look saw it, but the round had no room for it.
        beyond: bool,
    },
    /// This version does nothing with it.
    Left,
}

pub struct Queue {
    directory: String,
    /// How many names are held at a time.
    piece: usize,
    /// What the next round is given. An event never changes, so its content is read once while it is here; one that could
    /// not be read is read again.
    files: BTreeMap<String, Content>,
    /// The events that are not among them, as far as `tried` says something of them.
    others: BTreeSet<EventName>,
    /// What rewrites replaced that were not among them at some time in this drain.
    replaced: Replacements,
    /// What the files are that were opened.
    classes: BTreeMap<String, Class>,
    /// After the class cache fills, count the remaining rewrites beyond the pair limit by worktree.
    /// While the lock is held, hooks only add files, so the second listing can tell if one arrived.
    unremembered: BTreeMap<AbsolutePath, usize>,
    /// The files that a round was given and that are still there.
    given: BTreeSet<String>,
    /// The files that stay whatever a round says, because they could not be removed.
    staying: BTreeSet<String>,
    /// Whether there are files whose names are not text and that nobody has tried to move.
    has_unnamed: bool,
    /// Whether they could not be moved.
    keeps_unnamed: bool,
    /// What was there at the first look, for a drain that does only that.
    first: Option<First>,
}

/// The files that were there at the first look.
#[derive(Default)]
struct First {
    names: BTreeSet<String>,
    /// The last of them, when there were too many to remember. Names begin with their time.
    last: Option<String>,
    is_seen: bool,
}

impl First {
    fn has(&self, name: &str) -> bool {
        self.names.contains(name) || self.last.as_deref().is_some_and(|last| name <= last)
    }

    fn see(&mut self, name: &str) {
        if self.names.len() < MAX_REMEMBERED {
            self.names.insert(name.to_string());
        } else {
            self.last = self.last.take().max(Some(name.to_string()));
        }
    }
}

/// What a look at the queue found for the next round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Found {
    /// Whether there is a file that no round was given.
    pub is_new: bool,
    /// Whether one had no place in a round, or a round was given it and has not done with it.
    pub is_left: bool,
    /// Whether there is one that came after the first look of a drain that does only that. It is none of the two others.
    pub is_later: bool,
}

impl Found {
    /// Whether another round has something to do. `has_more` is whether the last round left something that the next one can
    /// take: without that, what a round was given and has not done with stays.
    pub fn has_more(self, has_more: bool) -> bool {
        self.is_new || (has_more && self.is_left)
    }
}

/// What a look at the queue has kept so far.
#[derive(Default)]
struct Kept {
    sessions: usize,
    commits: usize,
    /// The pairs of the rewrites.
    pairs: usize,
    /// Whether there is one rewrite more than a round takes.
    has_more_rewrites: bool,
    bad: usize,
    found: Found,
}

impl Queue {
    pub fn new(layout: &Layout) -> Queue {
        Queue::at(format!("{}/events", layout.register()), PIECE)
    }

    fn at(directory: String, piece: usize) -> Queue {
        Queue {
            directory,
            piece,
            files: BTreeMap::new(),
            others: BTreeSet::new(),
            replaced: Replacements::default(),
            classes: BTreeMap::new(),
            unremembered: BTreeMap::new(),
            given: BTreeSet::new(),
            staying: BTreeSet::new(),
            has_unnamed: false,
            keeps_unnamed: false,
            first: None,
        }
    }

    /// The same for a drain that does what is there at its first look, and leaves alone what comes later.
    pub fn of_first_look(layout: &Layout) -> Queue {
        Queue {
            first: Some(First::default()),
            ..Queue::new(layout)
        }
    }

    /// Looks at the whole directory, and keeps what the next round can take: the oldest events of sessions and the oldest
    /// commits and rewrites, one more of each than a round takes, the ones that wait beside them, and files that are no
    /// events.
    pub fn list(
        &mut self,
        host: &mut impl Host,
        tried: &Tried,
        carried: &Carried,
    ) -> Result<Found, HostError> {
        let mut before = std::mem::take(&mut self.files);
        self.others.clear();
        self.unremembered.clear();
        let given = std::mem::take(&mut self.given);
        let mut kept = Kept::default();
        let mut after = None;
        loop {
            let names = self.names_after(host, after.as_deref())?;
            let is_last = names.len() < self.piece;
            after = names.last().cloned();
            for name in names {
                if name == FAILED || self.staying.contains(&name) {
                    continue;
                }
                if let Some(first) = self.first.as_mut().filter(|first| !first.is_seen) {
                    first.see(&name);
                }
                if given.contains(&name) {
                    self.given.insert(name.clone());
                }
                let content = before.remove(&name);
                self.keep(host, name, content, tried, carried, &mut kept);
            }
            if is_last {
                if let Some(first) = &mut self.first {
                    first.is_seen = true;
                }
                return Ok(kept.found);
            }
        }
    }

    /// The first names after another one, in order, no more than a piece.
    fn names_after(
        &mut self,
        host: &mut impl Host,
        after: Option<&str>,
    ) -> Result<Vec<String>, HostError> {
        let (mut names, mut has_unnamed) = (BTreeSet::new(), false);
        let visited = host.visit_dir(&self.directory, &mut |name, _| {
            match name {
                None => has_unnamed = true,
                Some(name) if after.is_some_and(|after| name <= after) => {}
                Some(name) => {
                    let is_among = names.len() < self.piece
                        || names
                            .last()
                            .is_some_and(|last: &String| name < last.as_str());
                    if is_among {
                        names.insert(name.to_string());
                    }
                    if names.len() > self.piece {
                        names.pop_last();
                    }
                }
            }
            true
        });
        match visited {
            Err(error) if error.is_not_found() => {}
            visited => visited?,
        }
        self.has_unnamed = has_unnamed && !self.keeps_unnamed;
        Ok(names.into_iter().collect())
    }

    /// Keeps a file if the next round can take it.
    fn keep(
        &mut self,
        host: &mut impl Host,
        name: String,
        content: Option<Content>,
        tried: &Tried,
        carried: &Carried,
        kept: &mut Kept,
    ) {
        let content = match (content, self.classes.get(&name)) {
            (Some(Content::Bytes(bytes)), _) => Some(Content::Bytes(bytes)),
            // It is not opened before there is a place for it.
            (_, Some(class)) if *class != Class::Bad => None,
            _ => match self.read(host, &name) {
                Some(content) => Some(content),
                None => return,
            },
        };
        let mut class = match &content {
            Some(content) => class_of(content),
            None => self.classes.get(&name).copied().unwrap_or(Class::Bad),
        };
        let first = self.first.as_ref();
        let is_later = class != Class::Left && first.is_some_and(|first| !first.has(&name));
        kept.found.is_later |= is_later;
        let event = EventName::parse(&name);
        let is_waiting = event.is_some_and(|event| carried.is_waiting(&event));
        let is_done = event.is_some_and(|event| carried.is_done(&event));
        let has_place = match class {
            Class::Left => false,
            _ if is_later => false,
            _ if is_waiting => true,
            // The round leaves it as it is.
            _ if is_done => false,
            Class::Session => has_place(&mut kept.sessions),
            Class::Commit => has_place(&mut kept.commits),
            Class::Rewrite { pairs, .. } => kept.has_place_for(pairs),
            Class::Bad => has_place(&mut kept.bad),
        };
        let overflow = !has_place && !is_done && !is_later;
        if let Class::Rewrite { beyond, .. } = &mut class {
            *beyond = overflow;
        }
        let remembered = self.classes.len() < MAX_REMEMBERED || self.classes.contains_key(&name);
        if remembered {
            self.classes.insert(name.clone(), class);
        }
        if !has_place {
            kept.found.is_left |= !is_later && !is_done && class != Class::Left;
            let is_told = |event: &EventName| is_done || tried.names(event);
            self.others.extend(event.filter(is_told));
            // It is not opened again before there is a place for it.
            if let (Class::Rewrite { .. }, Some(content)) = (class, content) {
                let batch = batch([File { name, content }], &Carried::default());
                if overflow && !remembered {
                    for queued in batch.rewrites {
                        *self.unremembered.entry(queued.event.worktree).or_default() += 1;
                    }
                }
                self.replaced.extend(batch.replaced);
            }
            return;
        }
        let content = match content {
            Some(content) => content,
            None => {
                let Some(content) = self.read(host, &name) else {
                    return;
                };
                // When an earlier look kept only a class, retire the event
                // according to the bytes given to this round. A failed read
                // must not erase a known prerequisite.
                if matches!(content, Content::Bytes(_))
                    && let Some(cached) = self.classes.get_mut(&name)
                {
                    *cached = class_of(&content);
                }
                content
            }
        };
        let is_new = !self.given.contains(&name);
        kept.found.is_new |= is_new;
        kept.found.is_left |= !is_new && !is_waiting;
        self.files.insert(name, content);
    }

    /// What there is of a file, or none when it is gone, or is a link that leads nowhere, which is listed again and again.
    fn read(&self, host: &mut impl Host, name: &str) -> Option<Content> {
        let path = format!("{}/{name}", self.directory);
        match host.read_file(&path, MAX_CANONICAL_BYTES as u64) {
            Ok(bytes) => Some(Content::Bytes(bytes)),
            Err(error) if error.is_not_found() => None,
            Err(_) => Some(Content::Unreadable),
        }
    }

    /// Git leaves its rebase event before it removes the busy directory. Check the queue again after
    /// that question, including files a reader cannot take and those that a busy answer already held
    /// in this turn. Rewrites beyond the pair limit are already known through `replaced`.
    pub fn changed(
        &mut self,
        host: &mut impl Host,
        free: &BTreeSet<&AbsolutePath>,
    ) -> Result<BTreeSet<AbsolutePath>, HostError> {
        let mut changed = BTreeSet::new();
        if free.is_empty() {
            return Ok(changed);
        }
        let mut extra = BTreeMap::new();
        let mut after = None;
        loop {
            let names = self.names_after(host, after.as_deref())?;
            for name in &names {
                if name == FAILED
                    || self.files.contains_key(name)
                    || EventName::parse(name).is_none()
                {
                    continue;
                }
                let cached = self.classes.get(name);
                if !matches!(cached, None | Some(Class::Rewrite { beyond: false, .. })) {
                    continue;
                }
                let Some(Content::Bytes(bytes)) = self.read(host, name) else {
                    continue;
                };
                let Ok(Parsed::Known(event)) = event::parse(&bytes) else {
                    continue;
                };
                let Body::Rewrite(pair) = event.body() else {
                    continue;
                };
                if !free.contains(&pair.worktree) {
                    continue;
                }
                if cached.is_none() {
                    let count = extra.entry(pair.worktree.clone()).or_insert(0);
                    *count += 1;
                    if *count <= self.unremembered.get(&pair.worktree).copied().unwrap_or(0) {
                        continue;
                    }
                }
                changed.insert(pair.worktree.clone());
            }
            if names.len() < self.piece || changed.len() == free.len() {
                return Ok(changed);
            }
            after = names.last().cloned();
        }
    }

    /// Recover the dependencies of a failed removal or a rebase that might have to wait for it.
    fn retiring(&self, host: &mut impl Host, name: &str) -> Option<event::Event> {
        EventName::parse(name)?;
        let read;
        let content = match self.files.get(name) {
            Some(content) => content,
            None => {
                read = self.read(host, name)?;
                &read
            }
        };
        let Content::Bytes(bytes) = content else {
            return None;
        };
        let Parsed::Known(event) = event::parse(bytes).ok()? else {
            return None;
        };
        Some(event)
    }

    /// Whether an event is there, as far as the last look was told of it.
    pub fn has(&self, event: &EventName) -> bool {
        self.others.contains(event) || self.files.contains_key(&event.to_string())
    }

    /// Whether nothing at all was found that a round can take.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && !self.has_unnamed
    }

    /// Moves the files whose names are not text to those that are set aside, and says how many. No round can name them.
    pub fn set_unnamed_aside(&mut self, host: &mut impl Host) -> usize {
        if !self.has_unnamed {
            return 0;
        }
        let aside = format!("{}/{FAILED}", self.directory);
        let moved = host.move_unnamed(&self.directory, &aside).unwrap_or(0);
        self.keeps_unnamed = moved == 0;
        self.has_unnamed = false;
        moved
    }

    /// The sessions named by commit markers without a working watch, and those of the session events beside the commits.
    pub fn named_sessions(
        &self,
        watched: &BTreeSet<(EventName, SessionId)>,
    ) -> (BTreeSet<SessionKey>, BTreeSet<SessionKey>) {
        let batch = batch(self.files(), &Carried::default());
        if batch.commits.is_empty() {
            return Default::default();
        }
        let named = batch.commits.iter().flat_map(|queued| {
            queued
                .event
                .markers
                .sessions()
                .into_iter()
                .filter(move |session| !watched.contains(&(queued.name, session.id().clone())))
        });
        let told = batch
            .sessions
            .into_iter()
            .filter(|queued| queued.event.phase != event::Phase::ChildEnd)
            .map(|queued| queued.event.session);
        (named.collect(), told.collect())
    }

    /// The worktrees in which a rebase has told of its commits in the last seconds before `now`.
    pub fn just_rebased(&self, now: u64) -> BTreeSet<String> {
        let batch = batch(self.files(), &Carried::default());
        let rewrites = batch.rewrites.into_iter().map(|queued| queued.event);
        let is_new = |rewrite: &Rewrite| {
            rewrite.how == How::Rebase && now.abs_diff(rewrite.at.seconds()) <= REBASE_ENDS_WITHIN
        };
        let new = rewrites.filter(is_new);
        new.map(|rewrite| rewrite.worktree.as_str().to_string())
            .collect()
    }

    /// Whether the files hold something for a drain at `now`. If not, it does not take the lock. `is_busy` says of a worktree that
    /// Git is at work there, so that its commits and rewrites wait.
    pub fn has_work(
        &self,
        tried: &Tried,
        is_paused: bool,
        now: Option<Time>,
        news: &News,
        mut is_busy: impl FnMut(&str) -> bool,
    ) -> bool {
        let batch = batch(self.files(), &Carried::default());
        // While capture is paused the events of the sessions stay, and are of use only to a commit.
        let has_sessions = !batch.sessions.is_empty() && (!is_paused || !batch.commits.is_empty());
        if self.has_unnamed || has_sessions || !batch.damaged.is_empty() || batch.more {
            return true;
        }
        // This cheap look does not ask which sessions are open. Assume each decided commit still waits for one.
        // News or the end of its day takes the lock. The round then has the session states to ask (D88).
        let is_due = |queued: &&Queued<Commit>| {
            // Those that it names, and of the others with news those that can have made it. The other worktrees are not known here,
            // and a round that comes for nothing does no harm.
            let known = candidates(&queued.event, &news.states, &[]);
            let mut known = known.sessions.iter().chain(&known.search);
            let before = Before {
                is_decided: tried.is_decided(&queued.name),
                has_news: news.changed.contains(&queued.name)
                    || known.any(|session| news.sessions.contains(session)),
                is_awaited: true,
            };
            let is_due =
                |now| !tried.awaits_pair(&queued.name, now) && is_due(queued.event.at, now, before);
            now.is_none_or(is_due)
        };
        let due = batch.commits.iter().filter(is_due);
        let due = due.map(|queued| &queued.event.worktree);
        let is_handled = |queued: &&Queued<Rewrite>| tried.is_decided(&queued.name);
        let rewrites = batch.rewrites.iter();
        let (handled, new): (Vec<_>, Vec<_>) = rewrites.partition(is_handled);
        let mut busy = BTreeMap::new();
        let mut is_free = |worktree: &AbsolutePath| {
            let is_busy = busy
                .entry(worktree.as_str().to_string())
                .or_insert_with_key(|worktree| is_busy(worktree));
            !*is_busy
        };
        let worktrees = new.iter().map(|queued| &queued.event.worktree);
        if due.chain(worktrees).any(&mut is_free) {
            return true;
        }
        let commits = batch.commits.iter();
        let around = Around {
            handled: handled.iter().map(|queued| queued.name).collect(),
            busy: new.iter().map(|queued| queued.name).collect(),
            kept: commits.map(|queued| &queued.event.commit).collect(),
            due: BTreeSet::new(),
            noted: BTreeSet::new(),
        };
        let Some(now) = now.filter(|_| !handled.is_empty()) else {
            return !handled.is_empty();
        };
        let noted = batch.commits.iter();
        let noted = noted.filter(|queued| tried.awaits_pair(&queued.name, now));
        let around = Around {
            noted: noted.map(|queued| &queued.event.commit).collect(),
            ..around
        };
        let resting = resting(&batch.rewrites, &around, now);
        let needed = handled.into_iter();
        let mut needed = needed.filter(|queued| !resting.contains(&queued.name));
        needed.any(|queued| is_free(&queued.event.worktree))
    }

    /// The files for a round.
    pub fn files(&self) -> Vec<File> {
        let file = |(name, content): (&String, &Content)| File {
            name: name.clone(),
            content: content.clone(),
        };
        self.files.iter().map(file).collect()
    }

    /// The same, for a round that is about to run, with the events that `tried` names and what rewrites replaced that are not
    /// among them.
    pub fn give(&mut self) -> (Vec<File>, BTreeSet<EventName>, Replacements) {
        self.given.extend(self.files.keys().cloned());
        (self.files(), self.others.clone(), self.replaced.clone())
    }

    /// Deletes and moves the files that a round is done with.
    pub fn finish(&mut self, host: &mut impl Host, ended: &Ended) {
        // When the clock goes back, the rebase pair can sort before its amends. If we die between removals,
        // the next drain must not see an amend and its temporary commit without the real origins.
        // Moving a failed chain aside has the same requirement. Do the amends
        // first even when one file is to be removed and another moved.
        let classify = |(name, aside): (String, bool)| {
            let class = self
                .classes
                .get(&name)
                .copied()
                .or_else(|| self.files.get(&name).map(class_of))
                .or_else(|| {
                    // A rewrite from a past round beyond the class cache. The
                    // same byte limit applies. Never open a malformed name.
                    EventName::parse(&name)?;
                    match self.read(host, &name)? {
                        Content::Unreadable => None,
                        content => Some(class_of(&content)),
                    }
                });
            (name, aside, class)
        };
        let remove = ended.settled.iter().map(|name| (name.to_string(), false));
        let move_aside = ended.set_aside.iter().map(|name| (name.clone(), true));
        let files = remove.chain(move_aside).map(classify);
        let (rebases, ordinary): (Vec<_>, Vec<_>) = files.partition(|(_, _, class)| {
            matches!(
                class,
                Some(Class::Rewrite {
                    how: How::Rebase,
                    ..
                })
            )
        });
        let mut failed = FailedRemovals::default();
        for (is_rebase, files) in [(false, ordinary), (true, rebases)] {
            for (name, aside, class) in files {
                // An earlier event we can no longer classify could itself be
                // a rebase. Leave it, and any evidence it might depend on.
                let Some(class) = class else {
                    failed.unknown = true;
                    self.staying.insert(name);
                    continue;
                };
                if is_rebase && failed.needs(|| self.retiring(host, &name)) {
                    self.staying.insert(name);
                    continue;
                }
                let path = format!("{}/{name}", self.directory);
                let result = if aside {
                    host.rename(&path, &format!("{}/{FAILED}/{name}", self.directory))
                } else {
                    host.remove_file(&path)
                };
                if result.is_err() {
                    if !failed.unknown
                        && matches!(
                            class,
                            Class::Commit
                                | Class::Rewrite {
                                    how: How::Amend,
                                    ..
                                }
                        )
                    {
                        failed.record(self.retiring(host, &name));
                    }
                    self.staying.insert(name);
                }
            }
        }
    }
}

/// D105 keeps the rebases of a failed prerequisite's worktree. D109 also
/// keeps any rebase that proves an amended source real, across worktrees.
#[derive(Default)]
struct FailedRemovals {
    worktrees: BTreeSet<AbsolutePath>,
    amended: BTreeSet<CommitId>,
    unknown: bool,
}

impl FailedRemovals {
    fn record(&mut self, event: Option<event::Event>) {
        match event.as_ref().map(event::Event::body) {
            Some(Body::Commit(commit)) => {
                self.worktrees.insert(commit.worktree.clone());
            }
            Some(Body::Rewrite(amend)) if amend.how == How::Amend => {
                self.worktrees.insert(amend.worktree.clone());
                for (old, new) in amend.pairs.as_slice() {
                    if old == new || self.amended.contains(old) {
                        continue;
                    }
                    // Earlier rounds can join this one. Beyond one batch of
                    // distinct sources, conservatively leave the rebases.
                    if self.amended.len() == MAX_PAIRS {
                        self.unknown = true;
                        return;
                    }
                    self.amended.insert(old.clone());
                }
            }
            _ => self.unknown = true,
        }
    }

    fn needs(&self, read: impl FnOnce() -> Option<event::Event>) -> bool {
        if self.unknown || self.worktrees.is_empty() {
            return self.unknown;
        }
        let event = read();
        let Some(Body::Rewrite(rebase)) = event.as_ref().map(event::Event::body) else {
            return true;
        };
        rebase.how != How::Rebase
            || self.worktrees.contains(&rebase.worktree)
            || rebase
                .pairs
                .as_slice()
                .iter()
                .any(|(old, _)| self.amended.contains(old))
    }
}

fn class_of(content: &Content) -> Class {
    let Content::Bytes(bytes) = content else {
        return Class::Bad;
    };
    match event::parse(bytes) {
        Ok(Parsed::Known(event)) => match event.body() {
            Body::Session(_) => Class::Session,
            Body::Commit(_) => Class::Commit,
            Body::Rewrite(rewrite) => Class::Rewrite {
                pairs: rewrite.pairs.as_slice().len(),
                how: rewrite.how,
                beyond: false,
            },
            Body::Pushed(_) => Class::Left,
        },
        Ok(Parsed::Newer) => Class::Left,
        Err(_) => Class::Bad,
    }
}

impl Kept {
    /// The same for a rewrite. A round takes them until it has enough pairs.
    fn has_place_for(&mut self, pairs: usize) -> bool {
        if self.pairs < MAX_PAIRS {
            self.pairs = self.pairs.saturating_add(pairs);
            return true;
        }
        !std::mem::replace(&mut self.has_more_rewrites, true)
    }
}

/// Counts one more, and whether there is a place for it. The one more than a round takes says that there are others.
fn has_place(taken: &mut usize) -> bool {
    *taken = taken.saturating_add(1);
    *taken <= MAX_EVENTS + 1
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use register_core::drain::Standing;
    use register_core::drain::round::{LookedAt, Opening, Searched, Written, begin};
    use register_core::event::{Event, Pairs, Phase, Pushed, RemoteName, Session};
    use register_core::marker::Markers;
    use register_host::fake::FakeHost;

    use super::*;

    fn name(number: usize) -> String {
        format!("{number:020}-{:010}-{:06}", 1, 0)
    }

    fn event(number: usize) -> EventName {
        EventName::parse(&name(number)).unwrap()
    }

    fn commit(worktree: &str) -> Vec<u8> {
        let commit = Commit {
            at: Time::new(1).unwrap(),
            commit: CommitId::new(&"a".repeat(40)).unwrap(),
            worktree: AbsolutePath::new(worktree).unwrap(),
            markers: Markers::new(BTreeMap::new()).unwrap(),
        };
        Event::new(Body::Commit(commit)).unwrap().encode().to_vec()
    }

    fn session() -> Vec<u8> {
        let session = Session {
            at: Time::new(1).unwrap(),
            session: SessionKey::new("claude-code:s").unwrap(),
            phase: Phase::Stop,
            transcript: AbsolutePath::new("/s.jsonl").unwrap(),
            cwd: AbsolutePath::new("/w").unwrap(),
            also: Vec::new(),
            is_outside: false,
        };
        Event::new(Body::Session(session))
            .unwrap()
            .encode()
            .to_vec()
    }

    fn pushed() -> Vec<u8> {
        let pushed = Pushed {
            updates: None,
            pusher: None,
            at: Time::new(1).unwrap(),
            remote: RemoteName::new("origin").unwrap(),
        };
        Event::new(Body::Pushed(pushed)).unwrap().encode().to_vec()
    }

    fn host(files: impl IntoIterator<Item = (usize, Vec<u8>)>) -> FakeHost {
        let mut host = FakeHost::new();
        for (number, bytes) in files {
            let path = format!("/e/{}", name(number));
            host.write_file_atomic(&path, &bytes).unwrap();
        }
        host
    }

    fn look(queue: &mut Queue, host: &mut FakeHost) -> bool {
        let looked = queue.list(host, &Tried::new(), &Carried::default());
        looked.unwrap().is_new
    }

    fn names(queue: &Queue) -> Vec<String> {
        queue.files.keys().cloned().collect()
    }

    fn rewrite(worktree: &str, how: How, at: u64, pairs: usize) -> Vec<u8> {
        let id = |digit: &str, number| CommitId::new(&format!("{digit}{number:039x}")).unwrap();
        let pairs = (0..pairs).map(|number| (id("a", number), id("b", number)));
        rewrite_pairs(worktree, how, at, pairs.collect())
    }

    fn rewrite_pairs(
        worktree: &str,
        how: How,
        at: u64,
        pairs: Vec<(CommitId, CommitId)>,
    ) -> Vec<u8> {
        let rewrite = Rewrite {
            at: Time::new(at).unwrap(),
            worktree: AbsolutePath::new(worktree).unwrap(),
            how,
            pairs: Pairs::new(pairs).unwrap(),
        };
        Event::new(Body::Rewrite(rewrite))
            .unwrap()
            .encode()
            .to_vec()
    }

    fn moving_a_chain_aside() -> Ended {
        Ended {
            settled: vec![event(3)],
            kept: Vec::new(),
            left: Vec::new(),
            set_aside: vec![name(1), name(2)],
            tried: None,
            log: Vec::new(),
            more: false,
            is_stalled: false,
            is_unread: false,
            carried: Carried::default(),
        }
    }

    // REQ-LINEAGE-001, REQ-CAPTURE-009 (D105). A failed move of a known
    // amend whose worktree cannot be recovered can affect either rebase.
    // An unrelated damaged file asking for the same move holds neither.
    // model: RealSource.AmendHasWitness
    #[test]
    fn a_lost_worktree_protects_both_rebases_only_for_a_known_amend() {
        for damaged in [true, false] {
            let id = CommitId::new(&"c".repeat(40)).unwrap();
            let other = rewrite_pairs("/other", How::Rebase, 3, vec![(id.clone(), id)]);
            let rebase = rewrite("/w", How::Rebase, 1, 1);
            let second = if damaged {
                vec![0]
            } else {
                rewrite("/w", How::Amend, 2, 1)
            };
            let mut host = host([(1, rebase), (2, second), (3, other)]);
            let mut queue = Queue::at("/e".to_string(), PIECE);
            assert!(look(&mut queue, &mut host));
            // It came from an earlier round. Its bytes are no longer to hand,
            // and the attempt to rename it fails.
            queue.files.remove(&name(2));
            host.remove_file(&format!("/e/{}", name(2))).unwrap();
            queue.finish(&mut host, &moving_a_chain_aside());
            for n in [1, 3] {
                assert_eq!(host.file(&format!("/e/{}", name(n))).is_none(), damaged);
            }
        }
    }

    // REQ-LINEAGE-001, REQ-CAPTURE-009 (D105, D109). Keep a rebase in the
    // same worktree or one that names the amended source in another tree.
    // model: RealSource.AmendHasWitness, RealSource.EveryAmendDecided
    #[test]
    fn a_failed_amend_move_keeps_its_rebase_in_the_queue() {
        let id = |digit: &str| CommitId::new(&digit.repeat(40)).unwrap();
        let amend = rewrite_pairs("/w", How::Amend, 2, vec![(id("a"), id("b"))]);
        let other = rewrite_pairs("/other", How::Rebase, 3, vec![(id("c"), id("c"))]);
        for (tree, pairs) in [
            ("/w", vec![(id("d"), id("e"))]),
            ("/other", vec![(id("a"), id("a"))]),
            ("/other", vec![(id("d"), id("e")), (id("a"), id("f"))]),
        ] {
            let rebase = rewrite_pairs(tree, How::Rebase, 1, pairs);
            for earlier in [false, true] {
                check_failed_move(&rebase, &amend, &other, earlier);
            }
        }
    }

    fn check_failed_move(rebase: &[u8], amend: &[u8], other: &[u8], earlier: bool) {
        let mut host = host([
            (1, rebase.to_vec()),
            (2, amend.to_vec()),
            (3, other.to_vec()),
        ]);
        let mut queue = Queue::at("/e".to_string(), PIECE);
        // A cached class cannot override the actual event given to core.
        queue.classes.insert(name(1), Class::Commit);
        assert!(look(&mut queue, &mut host));
        if earlier {
            // Previous round, one file beyond the class cache.
            queue.files.clear();
            queue.classes.remove(&name(1));
        }
        let aside = |n| format!("/e/{FAILED}/{}", name(n));
        let live = |n| format!("/e/{}", name(n));
        assert!(host.create_directory(&aside(2)).unwrap());
        let mut ended = moving_a_chain_aside();
        queue.finish(&mut host, &ended);
        assert!(host.file(&live(3)).is_none());
        assert_eq!(host.file(&live(2)), Some(amend));
        assert_eq!(host.file(&live(1)), Some(rebase));
        assert!(host.file(&aside(1)).is_none());

        host.remove_dir(&aside(2)).unwrap();
        let mut queue = Queue::at("/e".to_string(), PIECE);
        assert!(look(&mut queue, &mut host));
        ended.settled.clear();
        queue.finish(&mut host, &ended);
        assert!(host.file(&live(1)).is_none() && host.file(&live(2)).is_none());
        assert_eq!(host.file(&aside(1)), Some(rebase));
        assert_eq!(host.file(&aside(2)), Some(amend));
    }

    // REQ-LINEAGE-001, REQ-CAPTURE-009: as many rewrites as a round takes, counted by their pairs, and one more.
    #[test]
    fn a_look_keeps_the_rewrites_that_a_round_can_take() {
        for (count, expected) in [(40, 40), (41, 41), (50, 41)] {
            let rewrites = (0..count).map(|number| (number, rewrite("/w", How::Amend, 1, 250)));
            let mut host = host(rewrites);
            let mut queue = Queue::at("/e".to_string(), PIECE);
            assert!(look(&mut queue, &mut host));
            let kept: Vec<String> = (0..expected).map(name).collect();
            assert_eq!(names(&queue), kept);
            let batch = batch(queue.files(), &Carried::default());
            assert_eq!((batch.rewrites.len(), batch.more), (40, count > 40));
            // The commits of one that has no place are known all the same, from the one look at it.
            let last = CommitId::new(&format!("a{:039x}", 249)).unwrap();
            let replaced = queue.give().2;
            assert_eq!(replaced.has(&last), count > 41, "{count}");
            // The second look opens nothing, and finds the same.
            assert!(!look(&mut queue, &mut host));
            assert_eq!(names(&queue), kept);
            assert_eq!(queue.give().2, replaced);
        }
    }

    // REQ-LINEAGE-001, REQ-CAPTURE-009: only rewrites of a free worktree of this round count.
    // The second listing neither admits later events to a reader nor keeps another worktree busy.
    // model: Squash.OnlyRealOrigins
    #[test]
    fn a_second_listing_does_not_move_the_first_look_of_a_reader() {
        let w = AbsolutePath::new("/w").unwrap();
        let v = AbsolutePath::new("/v").unwrap();
        let free = BTreeSet::from([&w, &v]);
        for reader in [false, true] {
            let mut queue = Queue::at("/e".to_string(), 2);
            if reader {
                queue.first = Some(First::default());
            }
            let files = [
                (3, rewrite("/w", How::Amend, 1, 1)),
                (4, rewrite("/v", How::Amend, 1, 1)),
            ];
            let mut host = host(files);
            assert!(look(&mut queue, &mut host));
            queue.give();
            let before = host.calls;
            assert!(
                queue
                    .changed(&mut host, &BTreeSet::new())
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(host.calls, before);
            for (n, bytes) in [(1, commit("/w")), (2, rewrite("/u", How::Amend, 1, 1))] {
                host.write_file_atomic(&format!("/e/{}", name(n)), &bytes)
                    .unwrap();
            }
            assert!(queue.changed(&mut host, &free).unwrap().is_empty());
            let pair = rewrite("/w", How::Rebase, 1, 2);
            host.write_file_atomic(&format!("/e/{}", name(0)), &pair)
                .unwrap();
            assert_eq!(
                queue.changed(&mut host, &free).unwrap(),
                BTreeSet::from([w.clone()])
            );
            assert_eq!(names(&queue), [name(3), name(4)]);
            assert_eq!(look(&mut queue, &mut host), !reader);
            assert_eq!(
                queue.changed(&mut host, &free).unwrap().contains(&w),
                reader
            );
        }
    }

    // REQ-LINEAGE-001, REQ-NFR-004: a large queue must make progress. Even after the cache fills,
    // a rewrite that was already beyond the pair limit is not one that arrived during this round.
    // model: Squash.EveryOriginArrives
    #[test]
    fn the_second_listing_allows_the_next_batch() {
        let w = AbsolutePath::new("/w").unwrap();
        let free = BTreeSet::from([&w]);
        for filled in [false, true] {
            let mut queue = Queue::at("/e".to_string(), PIECE);
            if filled {
                queue
                    .classes
                    .extend((100..MAX_REMEMBERED + 100).map(|n| (name(n), Class::Left)));
            }
            let files = (0..43).map(|n| (n, rewrite("/w", How::Amend, 1, 250)));
            let mut host = host(files);
            assert!(look(&mut queue, &mut host));
            assert!(queue.changed(&mut host, &free).unwrap().is_empty());
            let pair = rewrite("/w", How::Rebase, 1, 2);
            host.write_file_atomic(&format!("/e/{}", name(43)), &pair)
                .unwrap();
            assert_eq!(
                queue.changed(&mut host, &free).unwrap(),
                BTreeSet::from([w.clone()])
            );
        }
    }

    // REQ-LINEAGE-001, REQ-CAPTURE-009: a rewrite is work when its worktree is not busy, and the end of a rebase is waited for
    // when it told of its commits a moment ago, by a clock that can have been set in between.
    #[test]
    fn a_rebase_that_just_ended_is_known() {
        let mut queue = Queue::at("/e".to_string(), PIECE);
        for (number, (worktree, how, at)) in [
            ("/old", How::Rebase, 89),
            ("/first", How::Rebase, 90),
            ("/amended", How::Amend, 100),
            ("/later", How::Rebase, 110),
            ("/tomorrow", How::Rebase, 111),
        ]
        .into_iter()
        .enumerate()
        {
            let content = Content::Bytes(rewrite(worktree, how, at, 1));
            queue.files.insert(name(number), content);
        }
        let found: Vec<String> = queue.just_rebased(100).into_iter().collect();
        assert_eq!(found, ["/first", "/later"]);
        let has_work = |free: &str| {
            let (none, now) = (News::default(), Time::new(100));
            queue.has_work(&Tried::new(), false, now, &none, |worktree| {
                worktree != free
            })
        };
        assert!(has_work("/amended") && !has_work("/another"));
    }

    // REQ-LINEAGE-001, REQ-CAPTURE-009 (ARCHITECTURE section 5.1): a rewrite that was handled is work when nothing in the queue
    // holds it up any more and its worktree is free. A clock that cannot be read holds nothing up.
    #[test]
    fn a_handled_rewrite_is_work_when_nothing_holds_it_up() {
        let id = |letter: &str| CommitId::new(&letter.repeat(40)).unwrap();
        let put = |queue: &mut Queue, number, worktree: &str, old: &str, new: &str| {
            let rewrite = Rewrite {
                at: Time::new(1).unwrap(),
                worktree: AbsolutePath::new(worktree).unwrap(),
                how: How::Amend,
                pairs: Pairs::new(vec![(id(old), id(new))]).unwrap(),
            };
            let event = Event::new(Body::Rewrite(rewrite)).unwrap();
            let content = Content::Bytes(event.encode().to_vec());
            queue.files.insert(name(number), content);
        };
        let text = format!(
            "{{\"decided\":[\"{}\"],\"events\":{{}},\"t\":\"tried\",\"v\":1}}",
            name(1)
        );
        let Ok(register_core::drain::Parsed::Known(tried)) = Tried::parse(text.as_bytes()) else {
            panic!("{text}");
        };
        // With the time, whether the worktree of the handled rewrite is free, and whether that is work.
        let cases = [
            (1000, true, true),
            (1000, false, false),
            (10, true, false),
            (0, true, true),
        ];
        let has_work = |queue: &Queue, now: u64, is_free: bool| {
            let (none, now) = (News::default(), Time::new(now).filter(|_| now > 0));
            queue.has_work(&tried, false, now, &none, |worktree| {
                worktree == "/busy" || !is_free
            })
        };
        let mut queue = Queue::at("/e".to_string(), PIECE);
        put(&mut queue, 1, "/w", "a", "b");
        for (now, is_free, expected) in cases {
            assert_eq!(has_work(&queue, now, is_free), expected, "{now} {is_free}");
        }
        // One that nobody could handle, because Git is at work there, leads on from it.
        put(&mut queue, 2, "/busy", "b", "c");
        assert!(!has_work(&queue, 1000, true));
        queue.files.remove(&name(2));
        assert!(has_work(&queue, 1000, true));
        // The event of the old commit is one of those.
        let content = Content::Bytes(commit("/busy"));
        queue.files.insert(name(3), content);
        assert!(!has_work(&queue, 1000, true));
        // Nothing was handled, and nothing can be.
        queue.files.remove(&name(1));
        put(&mut queue, 2, "/busy", "b", "c");
        assert!(!has_work(&queue, 0, true));
    }

    // REQ-LINEAGE-001, REQ-NFR-004 (ARCHITECTURE section 5.1): a commit that nothing reached is work when its minute is over and its
    // worktree is free, or when a pair came. A time to come counts as now, and a clock that cannot be read holds nothing up.
    #[test]
    fn a_commit_that_nothing_reached_is_work_when_its_minute_is_over() {
        let notes = BTreeMap::from([(event(1), Time::new(100).unwrap())]);
        let tried = Tried::new().with_unreached(notes);
        let mut queue = Queue::at("/e".to_string(), PIECE);
        let content = Content::Bytes(commit("/w"));
        queue.files.insert(name(1), content);
        let has_work = |queue: &Queue, now: Option<u64>, is_free: bool| {
            let (none, now) = (News::default(), now.and_then(Time::new));
            queue.has_work(&tried, false, now, &none, |_| !is_free)
        };
        for (now, expected) in [
            (Some(1), false),
            (Some(100), false),
            (Some(159), false),
            (Some(160), true),
            (None, true),
        ] {
            assert_eq!(has_work(&queue, now, true), expected, "{now:?}");
            assert!(!has_work(&queue, now, false));
        }
        let mut other = Queue::at("/e".to_string(), PIECE);
        other.files = queue.files.clone();
        let content = Content::Bytes(rewrite("/w", How::Amend, 100, 1));
        other.files.insert(name(2), content);
        assert!(has_work(&other, Some(100), true));
        let content = Content::Bytes(commit("/w"));
        queue.files.insert(name(3), content);
        assert!(has_work(&queue, Some(100), true));
    }

    // REQ-LINEAGE-001, REQ-NFR-004 (ARCHITECTURE section 5.1): an old rewrite that was handled is no work as long as its new commit has
    // a note whose minute is not over.
    #[test]
    fn an_old_rewrite_is_work_when_the_minute_of_its_new_commit_is_over() {
        let id = |letter: &str| CommitId::new(&letter.repeat(40)).unwrap();
        let text = |noted: usize| {
            format!(
                "{{\"decided\":[\"{}\"],\"events\":{{}},\"t\":\"tried\",\"unreached\":{{\"{}\":5000}},\"v\":1}}",
                name(2),
                name(noted)
            )
        };
        let pair = Rewrite {
            at: Time::new(1).unwrap(),
            worktree: AbsolutePath::new("/w").unwrap(),
            how: How::Amend,
            pairs: Pairs::new(vec![(id("b"), id("a"))]).unwrap(),
        };
        let pair = Event::new(Body::Rewrite(pair)).unwrap().encode().to_vec();
        let mut queue = Queue::at("/e".to_string(), PIECE);
        // The event is of the commit `a`.
        queue.files.insert(name(1), Content::Bytes(commit("/w")));
        queue.files.insert(name(2), Content::Bytes(pair));
        // With the event that has the note. Without one of its own the commit is looked at.
        let cases = [
            (1, 5000, false),
            (1, 5059, false),
            (1, 5060, true),
            (3, 5000, true),
        ];
        for (noted, now, expected) in cases {
            let Ok(register_core::drain::Parsed::Known(tried)) =
                Tried::parse(text(noted).as_bytes())
            else {
                panic!("{noted}");
            };
            let has_work =
                queue.has_work(&tried, false, Time::new(now), &News::default(), |_| false);
            assert_eq!(has_work, expected, "{noted} {now}");
        }
    }

    // REQ-LINEAGE-001, REQ-CAPTURE-009: the commits of a sequence start no round, unless there are more than a round takes,
    // because then a commit of another worktree can be behind them.
    #[test]
    fn a_round_has_work_when_a_commit_is_not_held_up() {
        let mut queue = Queue::at("/e".to_string(), PIECE);
        let asked = RefCell::new(0);
        let has_work = |queue: &Queue| {
            let none = News::default();
            queue.has_work(&Tried::new(), false, Time::new(9), &none, |worktree| {
                *asked.borrow_mut() += 1;
                worktree == "/busy"
            })
        };
        let add = |queue: &mut Queue, number: usize, worktree: &str| {
            let content = Content::Bytes(commit(worktree));
            queue.files.insert(name(number), content);
        };
        assert!(!has_work(&queue));
        (0..MAX_EVENTS).for_each(|number| add(&mut queue, number, "/busy"));
        assert!(!has_work(&queue));
        // Each worktree is asked about once.
        assert_eq!(*asked.borrow(), 1);
        add(&mut queue, MAX_EVENTS, "/free");
        assert!(has_work(&queue));
        queue.files.pop_first();
        assert!(has_work(&queue));
        queue.files.pop_last();
        assert!(!has_work(&queue));
    }

    // REQ-CAPTURE-009: files that this version leaves alone hide none that it handles, however many there are and in whatever
    // order the directory gives them. No more names are held than a piece has.
    #[test]
    fn an_event_behind_many_others_is_found() {
        for count in [2, 3, 4, 5, 9, 10, 11] {
            let left = (0..count).map(|number| (number, pushed()));
            let mut host = host(left.chain([(count, session()), (count + 1, commit("/w"))]));
            let mut queue = Queue::at("/e".to_string(), 3);
            assert!(look(&mut queue, &mut host), "{count}");
            assert_eq!(names(&queue), [name(count), name(count + 1)]);
            assert_eq!(queue.give().0.len(), 2);
            assert!(!look(&mut queue, &mut host));
            assert_eq!(names(&queue).len(), 2);
        }
    }

    // REQ-CAPTURE-009: with the bound of the listings that everything else has.
    #[test]
    fn an_event_behind_more_than_a_listing_is_found() {
        let many = MAX_DIR_ENTRIES + 1;
        let left = (0..many).map(|number| (number, pushed()));
        let mut host = host(left.chain([(many, session())]));
        let mut queue = Queue::at("/e".to_string(), PIECE);
        assert!(look(&mut queue, &mut host));
        assert_eq!(names(&queue), [name(many)]);
        assert!(queue.classes.len() <= MAX_REMEMBERED);
    }

    // REQ-CAPTURE-009, REQ-NFR-004: one more of each kind than a round takes, the oldest first, and what waits beside them.
    // Files are opened once.
    #[test]
    fn a_look_keeps_what_a_round_can_take() {
        let sessions = (0..MAX_EVENTS + 5).map(|number| (number, session()));
        let commits = (20_000..20_000 + MAX_EVENTS + 5).map(|number| (number, commit("/w")));
        let mut host = host(sessions.chain(commits));
        let mut queue = Queue::at("/e".to_string(), PIECE);
        assert!(look(&mut queue, &mut host));
        let kept = names(&queue);
        assert_eq!(kept.len(), 2 * (MAX_EVENTS + 1));
        assert_eq!(kept[MAX_EVENTS], name(MAX_EVENTS));
        assert_eq!(kept.last(), Some(&name(20_000 + MAX_EVENTS)));
        let opened = host.calls;
        // When some have gone, others come up.
        queue.give();
        host.remove_file(&format!("/e/{}", name(0))).unwrap();
        assert!(look(&mut queue, &mut host));
        assert_eq!(names(&queue)[MAX_EVENTS], name(MAX_EVENTS + 1));
        assert!(host.calls - opened < 10, "{}", host.calls - opened);
        // The pieces do not matter: no file counts twice.
        let after = names(&queue);
        queue.piece = 3000;
        look(&mut queue, &mut host);
        assert_eq!(names(&queue), after);
    }

    /// What a round leaves behind: the event of a session failed, and the commit waits for the session that its marker names.
    fn carried(failed: usize, waiting: usize) -> Carried {
        let named = BTreeMap::from([("codex".to_string(), Some("t".to_string()))]);
        let commit = Commit {
            at: Time::new(1).unwrap(),
            commit: CommitId::new(&"b".repeat(40)).unwrap(),
            worktree: AbsolutePath::new("/v").unwrap(),
            markers: Markers::new(named).unwrap(),
        };
        let commit = Event::new(Body::Commit(commit)).unwrap().encode().to_vec();
        let files = [(failed, session()), (waiting, commit)];
        let begun = begin(Opening {
            files: files
                .map(|(number, bytes)| File {
                    name: name(number),
                    content: Content::Bytes(bytes),
                })
                .into(),
            carried: Carried::default(),
            others: BTreeSet::new(),
            replaced: Replacements::default(),
            news: BTreeSet::new(),
            tried: Ok(register_core::drain::Parsed::Known(Tried::new())),
            now: Time::new(2).unwrap(),
            is_paused: false,
            worktrees: vec![AbsolutePath::new("/v").unwrap()],
        });
        // Nobody answers for the session, which is a failure.
        let captured = begun.answer(BTreeMap::new()).answer(BTreeMap::new());
        let ledger = register_core::ledger::Ledger::new();
        let standing = BTreeMap::from([(event(waiting), Standing::Here)]);
        let matched = captured.answer(&ledger);
        let matched = matched.answer(&standing, BTreeSet::new(), &BTreeMap::new());
        let session = SessionKey::new("codex:t").unwrap();
        let searched = BTreeMap::from([(session, Searched::NotFound)]);
        let weighed = matched.answer(Ok(LookedAt {
            searched,
            ..LookedAt::default()
        }));
        let (planned, _) = weighed
            .answer(&BTreeMap::new())
            .plan(None, &BTreeMap::new());
        let carried = planned
            .answer(Written::Whole)
            .answer(&BTreeSet::new())
            .carried;
        assert!(carried.is_done(&event(failed)) && carried.is_waiting(&event(waiting)));
        carried
    }

    // REQ-CAPTURE-009, REQ-LINK-008: a commit that waits is given to every round, however many are before it, and what failed
    // in this drain takes no place from another.
    #[test]
    fn what_waits_has_a_place_and_what_failed_has_none() {
        let last = 2 * MAX_EVENTS;
        let carried = carried(0, last);
        let sessions = (0..2).map(|number| (number, session()));
        let commits = (2..MAX_EVENTS + 4).map(|number| (number, commit("/w")));
        let mut host = host(sessions.chain(commits).chain([(last, commit("/v"))]));
        let mut queue = Queue::at("/e".to_string(), PIECE);
        queue.list(&mut host, &Tried::new(), &carried).unwrap();
        let kept = names(&queue);
        assert_eq!(kept.len(), 1 + MAX_EVENTS + 1 + 1);
        assert_eq!((&kept[0], kept.last()), (&name(1), Some(&name(last))));
        assert_eq!(queue.give().1, BTreeSet::from([event(0)]));
    }

    // REQ-CAPTURE-008: what `tried` says of an event is not lost because the event has no place in the round.
    #[test]
    fn an_event_without_a_place_is_named_when_it_was_tried() {
        let many = MAX_EVENTS + 3;
        let mut host = host((0..many).map(|number| (number, session())));
        let failed = BTreeSet::from([event(1), event(many - 1)]);
        let (tried, _) = Tried::new().after(&failed, &failed);
        let note = Time::new(9).unwrap();
        let notes = [event(2), event(many - 2)].map(|event| (event, note));
        let tried = tried.with_unreached(BTreeMap::from(notes));
        let mut queue = Queue::at("/e".to_string(), PIECE);
        queue.list(&mut host, &tried, &Carried::default()).unwrap();
        let expected = BTreeSet::from([event(many - 2), event(many - 1)]);
        assert_eq!(queue.give().1, expected);
    }

    // REQ-CAPTURE-008: a name that is not text cannot be named by a round. It is counted and set aside, once.
    #[test]
    fn a_name_that_is_not_text_is_set_aside() {
        let mut host = host([(1, session())]);
        host.unnamed.insert("/e".to_string(), 2);
        let mut queue = Queue::at("/e".to_string(), PIECE);
        look(&mut queue, &mut host);
        assert!(!queue.is_empty());
        assert_eq!(queue.set_unnamed_aside(&mut host), 2);
        assert_eq!(host.unnamed["/e/failed"], 2);
        assert_eq!(queue.set_unnamed_aside(&mut host), 0);
        look(&mut queue, &mut host);
        assert!(!queue.has_unnamed && names(&queue).len() == 1);

        // Those that cannot be moved start no round again and again.
        host.unnamed.insert("/e".to_string(), 1);
        look(&mut queue, &mut host);
        host.unnamed.clear();
        assert_eq!(queue.set_unnamed_aside(&mut host), 0);
        host.unnamed.insert("/e".to_string(), 1);
        look(&mut queue, &mut host);
        assert!(!queue.has_unnamed);

        // Alone they are work too.
        let mut host = self::host([(1, pushed())]);
        host.unnamed.insert("/e".to_string(), 1);
        let mut queue = Queue::at("/e".to_string(), PIECE);
        look(&mut queue, &mut host);
        let none = News::default();
        let has_work = |queue: &Queue| {
            let now = Time::new(9);
            queue.has_work(&Tried::new(), false, now, &none, |_| false)
        };
        assert!(!queue.is_empty() && has_work(&queue));
        assert_eq!(queue.set_unnamed_aside(&mut host), 1);
        assert!(queue.is_empty() && !has_work(&queue));
    }

    // REQ-CAPTURE-009: a drain for an answer tells what was there when it began from what came later, also when that has an
    // earlier time, and when there are too many names to remember. Its rounds are not given what came later. They are told what
    // that replaced, and which of the events that `tried` names are there.
    // model: Drain.ADrainEnds
    #[test]
    fn what_was_there_at_the_first_look_is_known() {
        let (tried, carried) = (Tried::new(), Carried::default());
        let mut queue = Queue {
            first: Some(First::default()),
            ..Queue::at("/e".to_string(), PIECE)
        };
        let mut host = host([(20_000, session()), (20_001, commit("/w"))]);
        let found = |is_new, is_left, is_later| Found {
            is_new,
            is_left,
            is_later,
        };
        let first = [name(20_000), name(20_001)];
        let look =
            |queue: &mut Queue, host: &mut FakeHost| queue.list(host, &tried, &carried).unwrap();
        assert_eq!(look(&mut queue, &mut host), found(true, false, false));
        queue.give();
        assert_eq!(look(&mut queue, &mut host), found(false, true, false));
        let write = |host: &mut FakeHost, number: usize| {
            let path = format!("/e/{}", name(number));
            host.write_file_atomic(&path, &session()).unwrap();
        };
        write(&mut host, 20_002);
        assert_eq!(look(&mut queue, &mut host), found(false, true, true));
        for number in 0..=MAX_EVENTS {
            write(&mut host, number);
        }
        assert_eq!(look(&mut queue, &mut host), found(false, true, true));
        assert_eq!(names(&queue), first);
        host.remove_file(&format!("/e/{}", first[1])).unwrap();
        assert_eq!(look(&mut queue, &mut host), found(false, true, true));
        host.remove_file(&format!("/e/{}", first[0])).unwrap();
        assert_eq!(look(&mut queue, &mut host), found(false, false, true));
        assert_eq!(names(&queue), [""; 0]);

        let path = format!("/e/{}", name(20_003));
        let bytes = rewrite("/w", How::Amend, 1, 1);
        host.write_file_atomic(&path, &bytes).unwrap();
        let notes = BTreeMap::from([(event(20_002), Time::new(1).unwrap())]);
        let noted = Tried::new().with_unreached(notes);
        queue.list(&mut host, &noted, &carried).unwrap();
        let (files, others, replaced) = queue.give();
        let old = CommitId::new(&format!("a{:039x}", 0)).unwrap();
        assert!(files.is_empty() && replaced.has(&old));
        assert_eq!(others, BTreeSet::from([event(20_002)]));

        // What failed, waits for a transcript or is for another command keeps no drain going.
        let carried = self::carried(1, 2);
        let mut queue = Queue {
            first: Some(First::default()),
            ..Queue::at("/e".to_string(), PIECE)
        };
        let mut host = self::host([(1, session()), (2, commit("/v")), (3, pushed())]);
        let looked = queue.list(&mut host, &tried, &Carried::default());
        assert_eq!(looked.unwrap(), found(true, false, false));
        queue.give();
        let looked = queue.list(&mut host, &tried, &carried);
        assert_eq!(looked.unwrap(), found(false, false, false));

        // Files that are no events can be left without a round that says so.
        for (is_new, is_left, has_more, goes_on) in [
            (true, false, false, true),
            (false, true, true, true),
            (false, true, false, false),
            (false, false, true, false),
        ] {
            let found = found(is_new, is_left, true);
            assert_eq!(found.has_more(has_more), goes_on);
        }

        let mut first = First::default();
        for number in 0..MAX_REMEMBERED + 2 {
            first.see(&name(number));
        }
        assert_eq!(first.names.len(), MAX_REMEMBERED);
        assert!(first.has(&name(0)) && first.has(&name(MAX_REMEMBERED + 1)));
        assert!(!first.has(&name(MAX_REMEMBERED + 2)));
    }
}
