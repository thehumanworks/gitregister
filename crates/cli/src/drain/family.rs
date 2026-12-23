//! Looking at a session together with those that it started (REQ-CAPTURE-010).

use std::collections::BTreeSet;

use register_core::drain::round::LookAt;
use register_core::drain::{Family, Fault, Looked, SubSessions};
use register_core::ids::SessionKey;

use super::look::{Looker, format_of};
use super::places::{Child, Started, started};
use crate::machine::Machine;

/// A session with those that it started, before any of them is looked at.
pub struct Relatives {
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
    pub fn sessions(&self) -> impl Iterator<Item = &SessionKey> {
        let subs = self.subs.iter().map(|(_, sub)| sub);
        [&self.main].into_iter().chain(subs).map(|one| &one.session)
    }
}

impl<M: Machine> Looker<'_, '_, '_, '_, M> {
    /// Finds the sessions that the one that `ask` is about started, by the places and the starts of their files.
    pub fn relatives(&mut self, ask: &LookAt<'_>) -> Relatives {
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
    pub fn family(&mut self, ask: &LookAt<'_>, relatives: &Relatives) -> Family {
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
