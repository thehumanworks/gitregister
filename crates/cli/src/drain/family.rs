//! Looking at a session together with those that it started (REQ-CAPTURE-010).

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::{LookAt, SearchFor, Searched};
use register_core::drain::{Family, Fault, Looked, SubSessions};
use register_core::event::AbsolutePath;
use register_core::ids::SessionKey;

use super::look::Looker;
use super::places::{Child, Started, find, format_of, started};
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
    path: String,
    /// Why it is not looked at: its file could not be read, or the files of those that it started could not be listed. That
    /// must not look like a session that started nobody.
    fault: Option<Fault>,
}

impl Relatives {
    /// All the sessions.
    fn sessions(&self) -> impl Iterator<Item = &SessionKey> {
        let subs = self.subs.iter().map(|(_, sub)| sub);
        [&self.main].into_iter().chain(subs).map(|one| &one.session)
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
        let asks = asks.iter().zip(&relatives);
        asks.map(|(ask, relatives)| (ask.session.clone(), self.family(ask, relatives)))
            .collect()
    }

    /// Looks at the candidates of the commits, and for the sessions that only a marker names.
    pub fn candidates(
        &mut self,
        asks: &[LookAt<'_>],
        searches: &[SearchFor<'_>],
    ) -> (BTreeMap<SessionKey, Family>, BTreeMap<SessionKey, Searched>) {
        let mut searched = BTreeMap::new();
        let mut found = Vec::new();
        for search in searches {
            let session = search.session;
            match find(self.machine, session, search.worktree.as_str()) {
                Ok(path) => match path.as_deref().and_then(AbsolutePath::new) {
                    Some(transcript) => found.push((search, transcript)),
                    None => {
                        searched.insert(session.clone(), Searched::NotFound);
                    }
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
            last: search.at,
            is_required: search.is_required,
        });
        let all: Vec<LookAt<'_>> = asks.iter().cloned().chain(of_found).collect();
        let mut families = self.families(&all);
        for (search, transcript) in &found {
            if let Some(family) = families.remove(search.session) {
                let found = Searched::Found {
                    transcript: transcript.clone(),
                    family: Box::new(family),
                };
                searched.insert(search.session.clone(), found);
            }
        }
        for (session, family) in &mut families {
            if matches!(
                family.main,
                Looked::Failed(Fault::Missing | Fault::Unreadable) | Looked::Refused(_)
            ) && let Some(facts) = self.stored_facts(session)
            {
                family.main = Looked::AsCaptured(facts);
            }
        }
        (families, searched)
    }

    /// Finds the sessions that the one that `ask` is about started, by the places and the starts of their files.
    fn relatives(&mut self, ask: &LookAt<'_>) -> Relatives {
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
                        Some(session) => Relative {
                            session,
                            path: child.path.clone(),
                            fault: Some(Fault::Unreadable),
                        },
                        None => continue,
                    },
                };
                members.insert(relative.session.clone());
                room.add(level, relative.session.clone(), Looked::Skipped);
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
        let children = self.places.children(self.machine, format, session, path);
        let (children, fault) = match children {
            Ok(children) => (children, None),
            Err(fault) => (Vec::new(), Some(fault)),
        };
        let relative = Relative {
            session: session.clone(),
            path: path.to_string(),
            fault,
        };
        (relative, children)
    }

    /// Looks at everything that `ask` is about.
    fn family(&mut self, ask: &LookAt<'_>, relatives: &Relatives) -> Family {
        let main = self.member(ask, &relatives.main);
        let mut subs = SubSessions::new();
        // In the next round everything is asked again.
        if matches!(main, Looked::NoRoom) {
            return Family { main, subs };
        }
        for (level, relative) in &relatives.subs {
            let looked = self.member(ask, relative);
            subs.add(*level, relative.session.clone(), looked);
        }
        (0..relatives.left_out).for_each(|_| subs.leave_out());
        Family { main, subs }
    }

    fn member(&mut self, ask: &LookAt<'_>, relative: &Relative) -> Looked {
        if let Some(fault) = relative.fault {
            return Looked::Failed(fault);
        }
        if let Some(looked) = self.seen.get(&relative.session) {
            return looked.clone();
        }
        let looked = self.look(&relative.session, &relative.path, ask.last, ask.is_required);
        self.seen.insert(relative.session.clone(), looked.clone());
        looked
    }
}
