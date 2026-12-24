//! The files of `events/`.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::Ended;
use register_core::drain::{Before, Carried, Content, FAILED, File, Queued, Tried, batch, is_due};
use register_core::event::{self, Body, Commit, Parsed};
use register_core::ids::Time;
use register_host::{Host, HostError, Layout, MAX_DIR_ENTRIES};
use register_kernel::limits::MAX_CANONICAL_BYTES;

pub struct Queue {
    directory: String,
    /// What was listed last. An event never changes, so its content is read once; one that could not be read is read again.
    files: BTreeMap<String, Content>,
    /// The files that stay whatever a round says, because they could not be removed.
    staying: BTreeSet<String>,
}

impl Queue {
    pub fn new(layout: &Layout) -> Queue {
        Queue {
            directory: format!("{}/events", layout.register()),
            files: BTreeMap::new(),
            staying: BTreeSet::new(),
        }
    }

    /// Looks at the directory. True when it has a file that the last look did not find. Of more files than a listing may
    /// have it takes that many, and the next look finds others.
    pub fn list(&mut self, host: &mut impl Host) -> Result<bool, HostError> {
        let mut names = Vec::new();
        let visited = host.visit_dir(&self.directory, &mut |name, _| {
            names.extend(name.map(str::to_string));
            names.len() < MAX_DIR_ENTRIES
        });
        match visited {
            Err(error) if error.is_not_found() => names.clear(),
            visited => visited?,
        }
        names.retain(|name| name != FAILED && !self.staying.contains(name));
        let mut before = std::mem::take(&mut self.files);
        let mut is_new = false;
        for name in names {
            let read = before.remove(&name);
            let was_there = read.is_some();
            let content = match read {
                Some(Content::Bytes(bytes)) => Content::Bytes(bytes),
                Some(Content::Unreadable) | None => {
                    let path = format!("{}/{name}", self.directory);
                    match host.read_file(&path, MAX_CANONICAL_BYTES as u64) {
                        Ok(bytes) => Content::Bytes(bytes),
                        // It is gone, or is a link that leads nowhere, which is listed again and again.
                        Err(error) if error.is_not_found() => continue,
                        Err(_) => Content::Unreadable,
                    }
                }
            };
            is_new |= !was_there;
            self.files.insert(name, content);
        }
        Ok(is_new)
    }

    /// Whether nothing at all was found.
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Whether the files hold something for a drain at `now`. If not, it does not take the lock. `is_busy` says of a worktree
    /// that Git is at work there, so that its commits wait.
    pub fn has_work(
        &self,
        tried: &Tried,
        is_paused: bool,
        now: Option<Time>,
        mut is_busy: impl FnMut(&str) -> bool,
    ) -> bool {
        let batch = batch(self.files(), &Carried::default());
        // While capture is paused the events of the sessions stay, and are of use only to a commit.
        let has_sessions = !batch.sessions.is_empty() && (!is_paused || !batch.commits.is_empty());
        if has_sessions || !batch.damaged.is_empty() || batch.more {
            return true;
        }
        // A commit that waits has no news without an event of a session, and nobody ends without one.
        let is_due = |queued: &&Queued<Commit>| {
            let before = Before {
                is_decided: tried.is_decided(&queued.name),
                has_news: false,
                is_awaited: true,
            };
            now.is_none_or(|now| is_due(queued.event.at, now, before))
        };
        let due = batch.commits.iter().filter(is_due);
        let worktrees: BTreeSet<&str> = due.map(|queued| queued.event.worktree.as_str()).collect();
        worktrees.into_iter().any(|worktree| !is_busy(worktree))
    }

    /// The files for a round.
    pub fn files(&self) -> Vec<File> {
        let files = self.files.iter().filter(|(_, content)| is_handled(content));
        let file = |(name, content): (&String, &Content)| File {
            name: name.clone(),
            content: content.clone(),
        };
        files.map(file).collect()
    }

    /// Deletes and moves the files that a round is done with.
    pub fn finish(&mut self, host: &mut impl Host, ended: &Ended) {
        for event in &ended.settled {
            let name = event.to_string();
            let path = format!("{}/{name}", self.directory);
            if host.remove_file(&path).is_err() {
                self.staying.insert(name);
            }
        }
        for name in &ended.set_aside {
            let path = format!("{}/{name}", self.directory);
            let aside = format!("{}/{FAILED}/{name}", self.directory);
            if host.rename(&path, &aside).is_err() {
                self.staying.insert(name.clone());
            }
        }
    }
}

/// Whether this version's drain handles a file. The events of rewrites are written before the drain can copy links, so
/// they wait here untouched. This is the only place that knows about it: packet M3-7 takes it away, and the round gets
/// every file.
fn is_handled(content: &Content) -> bool {
    let Content::Bytes(bytes) = content else {
        return true;
    };
    match event::parse(bytes) {
        Ok(Parsed::Known(event)) => !matches!(event.body(), Body::Rewrite(_)),
        Ok(Parsed::Newer) | Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use register_core::drain::MAX_EVENTS;
    use register_core::event::{AbsolutePath, Event};
    use register_core::ids::CommitId;
    use register_core::marker::Markers;

    use super::*;

    // REQ-LINEAGE-001, REQ-CAPTURE-009: the commits of a sequence start no round, unless there are more than a round takes,
    // because then a commit of another worktree can be behind them.
    #[test]
    fn a_round_has_work_when_a_commit_is_not_held_up() {
        let mut queue = Queue {
            directory: String::new(),
            files: BTreeMap::new(),
            staying: BTreeSet::new(),
        };
        let asked = RefCell::new(0);
        let has_work = |queue: &Queue| {
            queue.has_work(&Tried::new(), false, Time::new(9), |worktree| {
                *asked.borrow_mut() += 1;
                worktree == "/busy"
            })
        };
        let add = |queue: &mut Queue, number: usize, worktree: &str| {
            let commit = Commit {
                at: Time::new(1).unwrap(),
                commit: CommitId::new(&"a".repeat(40)).unwrap(),
                worktree: AbsolutePath::new(worktree).unwrap(),
                markers: Markers::new(BTreeMap::new()).unwrap(),
            };
            let content = Event::new(Body::Commit(commit)).unwrap().encode().to_vec();
            let name = format!("{number:020}-{:010}-{:06}", 1, 0);
            queue.files.insert(name, Content::Bytes(content));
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
}
