//! The evidence `env:<provider>`: the committing process carried the marker of an agent program. A marker that names a
//! session is that session's. One that does not goes to the session with `tool-commit`, or else to the root of the only
//! family of the program that was at work in the worktree.

use std::collections::BTreeMap;

use super::place::Place;
use super::{NoEnv, NoToolCommit, Observer, Session};
use crate::ids::{SessionKey, Time};

/// The most steps from a session to the root of its family (FORMATS section 3.3).
const MAX_STEPS: usize = 16;

/// A session with those that it started, and those that they started.
#[derive(Default)]
struct Family {
    is_working: bool,
    has_tool_commit: bool,
}

/// What the markers of the committing process say about the sessions.
pub(super) struct Marked<'s> {
    /// For each provider with a marker the session that it names, if that is one of the sessions. None for a scan.
    markers: Option<BTreeMap<&'s str, Option<&'s SessionKey>>>,
    /// By their roots.
    families: BTreeMap<&'s SessionKey, Family>,
}

impl<'s> Marked<'s> {
    /// The markers and the families at `time`. `tool_commits` has the result of each session, in the order of the map.
    pub fn new(
        observer: &'s Observer,
        time: Time,
        place: &Place<'_>,
        sessions: &'s BTreeMap<SessionKey, Session<'_>>,
        tool_commits: &[Result<(), NoToolCommit>],
    ) -> Marked<'s> {
        let named = |provider: &str, native: &str| {
            let key = SessionKey::new(&format!("{provider}:{native}"))?;
            sessions.get_key_value(&key).map(|(key, _)| key)
        };
        let markers = match observer {
            Observer::Scan => None,
            Observer::Hook { markers } => {
                let markers = markers.iter().map(|(provider, native)| {
                    let native = native.as_deref();
                    let session = native.and_then(|native| named(provider, native));
                    (provider.as_str(), session)
                });
                Some(markers.collect())
            }
        };
        let mut families: BTreeMap<&SessionKey, Family> = BTreeMap::new();
        for ((key, session), tool_commit) in sessions.iter().zip(tool_commits) {
            let family = families.entry(root(key, sessions)).or_default();
            family.is_working |= is_working(session, place, time);
            family.has_tool_commit |= tool_commit.is_ok();
        }
        Marked { markers, families }
    }

    /// Whether the evidence holds for the session `key`. It holds for at most one of a provider.
    pub fn rule(
        &self,
        key: &SessionKey,
        tool_commit: Result<(), NoToolCommit>,
    ) -> Result<(), NoEnv> {
        let markers = self.markers.as_ref().ok_or(NoEnv::Scan)?;
        let marker = markers.get(key.provider()).ok_or(NoEnv::NoMarker)?;
        if let Some(named) = marker {
            let is_named = *named == key;
            return is_named.then_some(()).ok_or(NoEnv::OtherSessionNamed);
        }
        if tool_commit.is_ok() {
            return Ok(());
        }
        match self.families.get(key) {
            None => Err(NoEnv::NotRoot),
            Some(family) if family.has_tool_commit => Err(NoEnv::ToolCommitInFamily),
            Some(family) if !family.is_working => Err(NoEnv::NotWorking),
            Some(_) if self.has_other(key) => Err(NoEnv::SeveralFamilies),
            Some(_) => Ok(()),
        }
    }

    /// Whether another family of the same provider than that of `root` is working in the worktree.
    fn has_other(&self, root: &SessionKey) -> bool {
        let mut families = self.families.iter();
        families.any(|(key, family)| {
            family.is_working && key.provider() == root.provider() && *key != root
        })
    }
}

/// The root of the family of `start`: the first session, from parent to parent, whose own parent is not known. A walk
/// that is longer than `MAX_STEPS` or goes in a circle makes `start` its own root, so that a false parent can split a
/// family and never joins two.
fn root<'s>(
    start: &'s SessionKey,
    sessions: &'s BTreeMap<SessionKey, Session<'_>>,
) -> &'s SessionKey {
    let mut key = start;
    // A circle never comes to a root, so the limit of steps finds it too.
    for _ in 0..=MAX_STEPS {
        match parent(key, sessions) {
            Some(parent) => key = parent,
            None => return key,
        }
    }
    start
}

/// The parent of the session, if it is one of the sessions. An agent program starts only sessions of its own.
fn parent<'s>(
    key: &SessionKey,
    sessions: &'s BTreeMap<SessionKey, Session<'_>>,
) -> Option<&'s SessionKey> {
    let parent = sessions.get(key)?.parent.as_ref()?;
    let is_known = parent.provider() == key.provider() && sessions.contains_key(parent);
    is_known.then_some(parent)
}

/// Whether `time` lies between the first and the last moment, both included, at which an edit or a shell call shows the
/// session in the worktree.
fn is_working(session: &Session<'_>, place: &Place<'_>, time: Time) -> bool {
    let edits = session.edits.iter();
    let edits = edits.filter(|edit| place.below(edit.path).is_some());
    let calls = session.calls.iter();
    let calls = calls.filter(|call| call.cwd.is_some_and(|cwd| place.below(cwd).is_some()));
    let spans = calls.filter_map(|call| call.span(session.last));
    let ends = spans.flat_map(|(start, end)| [start, end]);
    let (mut is_begun, mut is_over) = (false, true);
    for moment in edits.filter_map(|edit| edit.at).chain(ends) {
        is_begun |= moment <= time;
        is_over &= moment < time;
    }
    is_begun && !is_over
}
