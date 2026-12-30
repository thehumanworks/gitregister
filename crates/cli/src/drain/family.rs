//! Looking at a session together with those that it started (REQ-CAPTURE-010).

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::{LookAt, LookedAt, Matched, Searched};
use register_core::drain::{Family, Fault, Looked, Refused, SessionFacts, SubSessions};
use register_core::event::AbsolutePath;
use register_core::ids::SessionKey;

use super::above::{line, parent};
use super::look::Looker;
use super::places::{Child, Started, format_of, started};
use super::search::{MAX_LOOKED, find};
use crate::machine::Machine;

/// A session with those that it started, before any of them is looked at.
struct Relatives {
    /// The session itself.
    main: Relative,
    /// The others, each with its level.
    subs: Vec<(usize, Relative)>,
    /// How many more there are.
    left_out: u64,
}

/// One of them.
struct Relative {
    session: SessionKey,
    /// Its files. Only a Codex thread can have more than one, and then the one that began it is the first.
    files: Vec<String>,
    /// What is said of it without a look at it: its file lies outside the folders or could not be read, or the files of those
    /// that it started could not be listed. That must not look like a session that started nobody.
    known: Option<Looked>,
}

impl Relative {
    fn known(session: SessionKey, path: &str, looked: Looked) -> Relative {
        Relative {
            session,
            files: vec![path.to_string()],
            known: Some(looked),
        }
    }
}

impl Relatives {
    /// All of them, the session itself first.
    fn all(&self) -> impl Iterator<Item = &Relative> {
        let subs = self.subs.iter().map(|(_, sub)| sub);
        [&self.main].into_iter().chain(subs)
    }

    /// All the sessions.
    fn sessions(&self) -> impl Iterator<Item = &SessionKey> {
        self.all().map(|one| &one.session)
    }
}

impl<M: Machine> Looker<'_, '_, '_, '_, M> {
    /// Looks at sessions, each with those that it started.
    pub fn families(&mut self, asks: &[LookAt<'_>]) -> BTreeMap<SessionKey, Family> {
        if asks.is_empty() {
            return BTreeMap::new();
        }
        let relatives: Vec<Relatives> = asks.iter().map(|ask| self.relatives(ask)).collect();
        self.prepare(relatives.iter().flat_map(Relatives::sessions));
        self.look_at_all(asks, &relatives)
    }

    /// Looks at the transcripts of these families.
    fn look_at_all(
        &mut self,
        asks: &[LookAt<'_>],
        relatives: &[Relatives],
    ) -> BTreeMap<SessionKey, Family> {
        // What is required comes first. Then the transcripts for which no round of this drain had room, of whichever family they are:
        // an agent that writes on would have the room again and again.
        let had_room = std::mem::take(&mut self.had_room);
        let all = asks.iter().zip(relatives);
        for (ask, relatives) in all.clone().filter(|(ask, _)| ask.is_required) {
            relatives.all().for_each(|one| drop(self.member(ask, one)));
        }
        for (ask, relatives) in all.clone() {
            let new = relatives
                .all()
                .filter(|one| !had_room.contains(&one.session));
            new.for_each(|one| drop(self.member(ask, one)));
        }
        self.had_room = had_room;
        all.map(|(ask, relatives)| (ask.session.clone(), self.family(ask, relatives)))
            .collect()
    }

    /// Looks at the candidates of the commits, and for the sessions that only a marker names, and says what the store has of those
    /// whose files cannot be used. It fails when nobody can tell which sessions the store has.
    pub fn candidates(&mut self, matched: &Matched<'_>) -> Result<LookedAt, Fault> {
        if !matched.asks_store() {
            return Ok(LookedAt::default());
        }
        let searches = matched.searches();
        let mut searched = BTreeMap::new();
        let mut found = Vec::new();
        let mut absent = Vec::new();
        for search in &searches {
            let session = search.session;
            let places = &mut self.places;
            let worktree = search.worktree.as_str();
            match find(places, self.machine, session, worktree, MAX_LOOKED) {
                Ok(path) => match path.as_deref().and_then(AbsolutePath::new) {
                    Some(transcript) => found.push((search, transcript)),
                    None => absent.push(session),
                },
                Err(_) => {
                    let failed = Searched::Failed(Fault::Unreadable);
                    searched.insert(session.clone(), failed);
                }
            }
        }
        let of_found = found.iter().map(|(search, transcript)| LookAt {
            session: search.session,
            transcript,
            directories: Vec::new(),
            workspaces_missing: false,
            is_outside: false,
            last: search.at,
            is_required: search.is_required,
        });
        let all: Vec<LookAt<'_>> = matched.sessions().into_iter().chain(of_found).collect();
        let relatives: Vec<Relatives> = all.iter().map(|ask| self.relatives(ask)).collect();
        let sessions = relatives.iter().flat_map(Relatives::sessions);
        let sessions = sessions.chain(absent.iter().copied());
        let sessions: BTreeSet<&SessionKey> = sessions.collect();
        self.learn_store(sessions.iter().copied())?;
        self.prepare(sessions);
        let mut families = self.look_at_all(&all, &relatives);
        for ask in &all {
            if let Some(family) = families.get_mut(ask.session) {
                family.stored = self.stored(ask, family);
            }
        }
        let known = matched.known().into_iter();
        let stored = known.map(|(ask, family)| (ask.session.clone(), self.stored(&ask, family)));
        let stored = stored.collect();
        for session in absent {
            // Somebody imported it, or another file of it was captured, and the store says enough.
            let stored = match self.is_withheld(session, &[]) {
                Ok(false) => self.stored_facts(session, None).map(Looked::AsCaptured),
                Ok(true) => Some(Looked::Excluded),
                Err(fault) => Some(Looked::Withheld(fault)),
            };
            let stored = match stored {
                Some(looked) => Searched::Stored {
                    transcript: self.captured_from(session),
                    family: Box::new(Family::alone(looked)),
                },
                None => Searched::NotFound,
            };
            searched.insert(session.clone(), stored);
        }
        for (search, transcript) in &found {
            if let Some(family) = families.remove(search.session) {
                let found = Searched::Found {
                    transcript: transcript.clone(),
                    family: Box::new(family),
                };
                searched.insert(search.session.clone(), found);
            }
        }
        Ok(LookedAt {
            families,
            searched,
            stored,
        })
    }

    /// Finds the sessions that the one that `ask` is about started, by the places and the starts of their files.
    fn relatives(&mut self, ask: &LookAt<'_>) -> Relatives {
        if ask.workspaces_missing {
            let main = Relative::known(
                ask.session.clone(),
                ask.transcript.as_str(),
                Looked::Excluded,
            );
            return Relatives {
                main,
                subs: Vec::new(),
                left_out: 0,
            };
        }
        let format = format_of(ask.session);
        let limit = u64::try_from(self.around.config.max_bytes).unwrap_or(u64::MAX);
        let mut members = BTreeSet::from([ask.session.clone()]);
        let (main, mut children) = self.relative(ask.session, ask.transcript.as_str());
        let mut subs = Vec::new();
        // It says how many are taken. What it is given for each does not matter.
        let mut room = SubSessions::new();
        let mut level = 1;
        while !children.is_empty() {
            let mut next = Vec::new();
            for child in &children {
                if !room.has_room(level) {
                    room.leave_out();
                    continue;
                }
                let is_new = |one: &Started| {
                    let parent = one.parent.as_ref();
                    !members.contains(&one.session) && parent.is_some_and(|of| members.contains(of))
                };
                if !self.places.folders.have(self.machine, format, &child.path) {
                    // Whose it is says its place alone, because it is not read.
                    let guess = child.guess.clone();
                    if let Some(session) = guess.filter(|one| !members.contains(one)) {
                        members.insert(session.clone());
                        room.add(level, session.clone(), Looked::Purged);
                        let outside = Looked::Refused(Refused::Outside);
                        subs.push((level, Relative::known(session, &child.path, outside)));
                    }
                    continue;
                }
                let relative = match started(self.machine, format, &child.path, limit) {
                    Ok(started) => match started.filter(is_new) {
                        Some(started) => {
                            let (relative, below) = self.relative(&started.session, &child.path);
                            next.extend(below);
                            relative
                        }
                        None => continue,
                    },
                    // It went since its directory was listed.
                    Err(error) if error.is_not_found() => continue,
                    // It is a file of the session that has this place, and another try can go better.
                    Err(_) => match child.guess.clone().filter(|one| !members.contains(one)) {
                        Some(session) => {
                            let unreadable = Looked::Failed(Fault::Unreadable);
                            Relative::known(session, &child.path, unreadable)
                        }
                        None => continue,
                    },
                };
                members.insert(relative.session.clone());
                room.add(level, relative.session.clone(), Looked::Purged);
                subs.push((level, relative));
            }
            children = next;
            level += 1;
        }
        Relatives {
            main,
            subs,
            left_out: room.left_out(),
        }
    }

    /// One session, and the files that can be of those that it started.
    fn relative(&mut self, session: &SessionKey, path: &str) -> (Relative, Vec<Child>) {
        let format = format_of(session);
        let known = |looked| (Relative::known(session.clone(), path, looked), Vec::new());
        if !self.places.folders.have(self.machine, format, path) {
            return known(Looked::Refused(Refused::Outside));
        }
        let files = match self.places.parts(self.machine, session, path) {
            Ok(files) => files,
            Err(fault) => return known(Looked::Failed(fault)),
        };
        for file in &files {
            if !self.places.folders.have(self.machine, format, file) {
                return known(Looked::Refused(Refused::Outside));
            }
        }
        // The sessions that it started began after its first file.
        let first = files.first().map_or(path, String::as_str);
        match self.places.children(self.machine, format, session, first) {
            Ok(children) => {
                let relative = Relative {
                    session: session.clone(),
                    files,
                    known: None,
                };
                (relative, children)
            }
            Err(fault) => known(Looked::Failed(fault)),
        }
    }

    /// Looks at everything that `ask` is about.
    fn family(&mut self, ask: &LookAt<'_>, relatives: &Relatives) -> Family {
        let main = self.member(ask, &relatives.main);
        let mut family = Family::alone(main);
        for (level, relative) in &relatives.subs {
            let looked = self.member(ask, relative);
            let session = relative.session.clone();
            family.subs.add(*level, session, looked);
        }
        (0..relatives.left_out).for_each(|_| family.subs.leave_out());
        if self.has_commits {
            family.parents = self.parents(&family);
            family.above = self.above_main(ask, &family.main);
        }
        family
    }

    /// What the store has of those of a family whose files cannot be used, or are gone.
    fn stored(&mut self, ask: &LookAt<'_>, family: &Family) -> BTreeMap<SessionKey, SessionFacts> {
        let is_of_no_use =
            |looked: &Looked| matches!(looked, Looked::Failed(_) | Looked::Refused(_));
        let members = [(ask.session, &family.main)].into_iter();
        let members: BTreeMap<&SessionKey, &Looked> = members.chain(family.subs.iter()).collect();
        let mut wanted = BTreeSet::new();
        if let Some(view) = &self.view {
            wanted = view.below(&members.keys().copied().collect());
        }
        let of_no_use = members.iter().filter(|(_, looked)| is_of_no_use(looked));
        wanted.extend(of_no_use.map(|(session, _)| SessionKey::clone(session)));
        let wanted = wanted.into_iter();
        let stored = wanted.filter_map(|session| {
            let facts = self.stored_facts(&session, ask.directory())?;
            Some((session, facts))
        });
        stored.collect()
    }

    /// Who started each of the sub-sessions of a family, by the ledger, which was asked about them before they were looked at.
    fn parents(&self, family: &Family) -> BTreeMap<SessionKey, SessionKey> {
        let subs = family.subs.iter();
        let parents = subs.filter_map(|(session, _)| {
            let state = self.view.as_ref()?.state(session)?;
            Some((session.clone(), state.parent()?.clone()))
        });
        parents.collect()
    }

    /// The sessions above the main one of a family. Nearly always its transcript says that there is none.
    fn above_main(&mut self, ask: &LookAt<'_>, main: &Looked) -> Vec<SessionKey> {
        let parent = match main {
            Looked::AsCaptured(facts) | Looked::Remembered(facts) | Looked::Read { facts, .. } => {
                match facts.parent() {
                    Some(parent) => parent.clone(),
                    None => return Vec::new(),
                }
            }
            Looked::Failed(_) | Looked::Withheld(_) => match self.parent(ask.session) {
                Some(parent) => parent,
                None => return Vec::new(),
            },
            _ => return Vec::new(),
        };
        let mut above = line(&parent, |session| self.parent(session));
        above.insert(0, parent);
        above
    }

    /// The sessions above each of these.
    pub fn above_all(&mut self, asks: &[LookAt<'_>]) -> BTreeMap<SessionKey, Vec<SessionKey>> {
        let asks = asks.iter();
        let above = asks.map(|ask| {
            let above = line(ask.session, |session| self.parent(session));
            (ask.session.clone(), above)
        });
        above.collect()
    }

    /// The session that started one, by the files here, or by the ledger as far as it was read.
    fn parent(&mut self, session: &SessionKey) -> Option<SessionKey> {
        let here = parent(self.machine, self.around.layout, &mut self.places, session);
        let state = self.view.as_ref().and_then(|view| view.state(session));
        here.or_else(|| state?.parent().cloned())
    }

    fn member(&mut self, ask: &LookAt<'_>, relative: &Relative) -> Looked {
        if let Some(known) = &relative.known {
            // A purged session is that first, wherever its file lies (ARCHITECTURE section 5.6).
            if self.is_purged(&relative.session) {
                return Looked::Purged;
            }
            return self.unless_withheld(ask, &relative.session, known.clone());
        }
        let seen = self.seen.get(&relative.session);
        let had_no_room =
            |looked: &&Looked| matches!(looked, Looked::NoRoom | Looked::Remembered(_));
        if let Some(looked) = seen.filter(|looked| !(ask.is_required && had_no_room(looked))) {
            return looked.clone();
        }
        let looked = self.look(ask, &relative.session, &relative.files);
        let looked = self.unless_withheld(ask, &relative.session, looked);
        self.seen.insert(relative.session.clone(), looked.clone());
        looked
    }
}
