//! Work that only another remote has: which tracking branches here are not of the remote that says what is published, and which of
//! them has a commit (ARCHITECTURE section 5.5, "pending work"; DECISIONS D83). Such a branch never publishes anything. It can only
//! hold back.

use std::collections::{BTreeMap, BTreeSet};

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionKey};
use register_host::Host;

use super::published::{ask, ask_with};

/// Where Git puts the branches of remotes unless it is told otherwise.
const REMOTES: &str = "refs/remotes/";

/// A tracking branch of another remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    /// Its name as `git branch -r` has it.
    pub name: String,
    /// The remote that it is of, when the configuration has one for it.
    pub remote: Option<String>,
}

/// The branches of other remotes, and what is published.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Away {
    /// In the order of their names.
    branches: Vec<(Branch, CommitId)>,
    published: Vec<CommitId>,
}

/// Where the fetches of one remote put what they bring: the part of a refspec after the colon.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    remote: String,
    /// What a name there begins with, and what it ends with when it has more between the two.
    start: String,
    end: Option<String>,
}

impl Place {
    /// Reads a fetch refspec. One that brings a ref to no name, or keeps one away, has no place.
    fn of(remote: &str, refspec: &str) -> Option<Place> {
        let refspec = refspec.strip_prefix('+').unwrap_or(refspec);
        if refspec.starts_with('^') {
            return None;
        }
        let (_, to) = refspec.split_once(':')?;
        if !to.starts_with("refs/") {
            return None;
        }
        let (start, end) = match to.split_once('*') {
            Some((start, end)) => (start, Some(end.to_string())),
            None => (to, None),
        };
        Some(Place {
            remote: remote.to_string(),
            start: start.to_string(),
            end,
        })
    }

    fn has(&self, name: &str) -> bool {
        match (name.strip_prefix(self.start.as_str()), &self.end) {
            (Some(rest), Some(end)) => rest.ends_with(end.as_str()),
            (Some(rest), None) => rest.is_empty(),
            (None, _) => false,
        }
    }

    /// The part up to its last slash, below which Git is asked for refs, or the whole name.
    fn below(&self) -> &str {
        match (&self.end, self.start.rsplit_once('/')) {
            (Some(_), Some((below, _))) => below,
            _ => &self.start,
        }
    }
}

/// The places of all remotes, from what `git config -z --get-regexp` prints about their refspecs.
fn places(printed: &str, own: &RemoteName) -> Vec<Place> {
    let entries = printed.split('\0');
    let entries = entries.filter_map(|entry| entry.split_once('\n'));
    let mut places: Vec<Place> = entries
        .filter_map(|(key, refspec)| {
            let remote = key.strip_prefix("remote.")?.strip_suffix(".fetch")?;
            Place::of(remote, refspec)
        })
        .collect();
    // A remote that is configured without a refspec can have branches from before.
    if !places.iter().any(|place| place.remote == own.as_str()) {
        let usual = format!("+refs/heads/*:{REMOTES}{}/*", own.as_str());
        places.extend(Place::of(own.as_str(), &usual));
    }
    places
}

/// Whether a ref is a tracking branch of a remote other than `own`. It is of the remote whose place says the most about its name:
/// `up/stream/x` is a branch of `up/stream` and not one of `up`. Where two remotes share a place, it is taken for the other one's,
/// because that holds back. A branch below `refs/remotes/` that no place has is of a remote that is not configured any more.
fn of_other(name: &str, own: &RemoteName, places: &[Place]) -> Option<Branch> {
    let has = places.iter().filter(|place| place.has(name));
    let best = has.max_by_key(|place| (place.start.len(), place.remote != own.as_str()));
    let remote = match best {
        Some(place) if place.remote == own.as_str() => return None,
        Some(place) => Some(place.remote.clone()),
        None if name.starts_with(REMOTES) => None,
        None => return None,
    };
    Some(Branch {
        name: name.strip_prefix(REMOTES).unwrap_or(name).to_string(),
        remote,
    })
}

impl Away {
    /// Looks for the tracking branches of the remotes other than `own`.
    pub(super) fn find(
        host: &mut impl Host,
        own: &RemoteName,
        published: Vec<CommitId>,
        program: &str,
    ) -> Result<Away, String> {
        let read = ["config", "--get-regexp", "-z", "^remote\\..*\\.fetch$"];
        // 1 is for no such key at all.
        let configured = ask_with(host, &read, "", &[0, 1], program)?;
        let places = places(&String::from_utf8_lossy(&configured), own);
        let below = places.iter().map(Place::below);
        let below: BTreeSet<&str> = below.chain([REMOTES.trim_end_matches('/')]).collect();
        let format = "--format=%(objectname) %(refname) %(symref)";
        let below: Vec<&str> = below.into_iter().collect();
        let args = [&["for-each-ref", format], &below[..]].concat();
        // The name of a branch can have any bytes, and is only shown.
        let refs = ask_with(host, &args, "", &[0], program)?;
        let refs = String::from_utf8_lossy(&refs);
        let refs = refs.lines().filter_map(|line| {
            let mut parts = line.split(' ');
            let commit = CommitId::new(parts.next()?)?;
            let name = parts.next()?;
            // `HEAD` of a remote says which of its branches is the first one.
            let is_symbolic = parts.next().is_some_and(|target| !target.is_empty());
            let branch = of_other(name, own, &places).filter(|_| !is_symbolic)?;
            Some((branch, commit))
        });
        let mut branches: Vec<(Branch, CommitId)> = refs.collect();
        branches.sort_by(|(one, _), (other, _)| one.name.cmp(&other.name));
        Ok(Away {
            branches,
            published,
        })
    }

    pub(super) fn tips(&self) -> Vec<&CommitId> {
        self.branches.iter().map(|(_, tip)| tip).collect()
    }

    /// The first branch by name that has one of the commits, for each session. It is one more question, however many there are,
    /// and none when no session is held back for this.
    pub(super) fn branches(
        &self,
        host: &mut impl Host,
        sessions: &BTreeMap<SessionKey, BTreeSet<CommitId>>,
        program: &str,
    ) -> Result<BTreeMap<SessionKey, Branch>, String> {
        if sessions.is_empty() {
            return Ok(BTreeMap::new());
        }
        let tips = self.tips().into_iter().map(|tip| ("", tip));
        let published = self.published.iter().map(|commit| ("^", commit));
        let asked = tips.chain(published);
        let asked: String = asked
            .flat_map(|(not, commit)| [not, commit.as_str(), "\n"])
            .collect();
        let printed = ask(host, &["rev-list", "--parents", "--stdin"], &asked, program)?;
        let parents = printed.lines().filter_map(|line| {
            let (commit, parents) = line.split_once(' ').unwrap_or((line, ""));
            (!commit.is_empty()).then_some((commit, parents))
        });
        let parents: BTreeMap<&str, &str> = parents.collect();
        // Each commit gets the first branch that reaches it, and what is below it then has one too.
        let mut first: BTreeMap<&str, usize> = BTreeMap::new();
        for (at, (_, tip)) in self.branches.iter().enumerate() {
            let mut next = vec![tip.as_str()];
            while let Some(commit) = next.pop() {
                let Some(more) = parents.get(commit).filter(|_| !first.contains_key(commit)) else {
                    continue;
                };
                first.insert(commit, at);
                next.extend(more.split(' ').filter(|parent| !parent.is_empty()));
            }
        }
        let named = sessions.iter().filter_map(|(session, commits)| {
            let of_session = commits
                .iter()
                .filter_map(|commit| first.get(commit.as_str()));
            let (branch, _) = self.branches.get(*of_session.min()?)?;
            Some((session.clone(), branch.clone()))
        });
        Ok(named.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-SYNC-004: whose a tracking branch is, is what the refspecs say.
    #[test]
    fn a_tracking_branch_is_of_the_remote_that_fetches_it() {
        let up = "remote.up.fetch\n+refs/heads/*:refs/remotes/up/*\0";
        let stream = "remote.up/stream.fetch\n+refs/heads/*:refs/remotes/up/stream/*\0";
        let one = "remote.one.fetch\n+refs/heads/main:refs/remotes/one/main\0remote.one.fetch\n^refs/heads/x\0remote.one.fetch\nrefs/heads/y\0";
        let aside = "remote.aside.fetch\n+refs/heads/*:refs/aside/*/head\0";
        let twin = "remote.twin.fetch\n+refs/heads/*:refs/remotes/up/*\0";
        let bare = "remote.up.url\nx\0";
        let own = |name: &str| RemoteName::new(name).unwrap();
        let cases = [
            // what is configured, whose heads were given, the ref, the name and the remote of a branch that holds back
            ([up, stream].concat(), "up", "refs/remotes/up/x", None),
            (
                [up, stream].concat(),
                "up",
                "refs/remotes/up/stream/x",
                Some(("up/stream/x", Some("up/stream"))),
            ),
            ([up, one].concat(), "one", "refs/remotes/one/main", None),
            (
                [up, one].concat(),
                "one",
                "refs/remotes/one/old",
                Some(("one/old", None)),
            ),
            (
                [up, aside].concat(),
                "up",
                "refs/aside/x/head",
                Some(("refs/aside/x/head", Some("aside"))),
            ),
            ([up, aside].concat(), "up", "refs/aside/x", None),
            ([up, aside].concat(), "aside", "refs/aside/x/head", None),
            // Two remotes with one place.
            (
                [up, twin].concat(),
                "up",
                "refs/remotes/up/x",
                Some(("up/x", Some("twin"))),
            ),
            // The own remote has no refspec, and one is not configured any more.
            (bare.to_string(), "up", "refs/remotes/up/x", None),
            (
                bare.to_string(),
                "up",
                "refs/remotes/gone/x",
                Some(("gone/x", None)),
            ),
            (String::new(), "up", "refs/heads/x", None),
        ];
        for (configured, whose, name, expected) in cases {
            let own = own(whose);
            let found = of_other(name, &own, &places(&configured, &own));
            let expected = expected.map(|(name, remote)| Branch {
                name: name.to_string(),
                remote: remote.map(str::to_string),
            });
            assert_eq!(found, expected, "{whose}: {name}");
        }
    }

    #[test]
    fn git_is_asked_below_the_place() {
        let below = |refspec| Place::of("x", refspec).unwrap().below().to_string();
        assert_eq!(below("+refs/heads/*:refs/remotes/x/*"), "refs/remotes/x");
        assert_eq!(below("+refs/*:refs/*"), "refs");
        assert_eq!(below("+refs/heads/*:refs/x/pre-*"), "refs/x");
        assert_eq!(below("refs/heads/a:refs/x/a"), "refs/x/a");
    }
}
