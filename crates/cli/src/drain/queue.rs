//! The files of `events/`.

use std::collections::{BTreeMap, BTreeSet};

use register_core::drain::round::Ended;
use register_core::drain::{Carried, Content, FAILED, File, batch};
use register_core::event::{self, Body, Parsed};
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

    /// Whether the files hold something for a drain. If not, it does not take the lock.
    pub fn has_work(&self) -> bool {
        let batch = batch(self.files(), &Carried::default());
        !batch.sessions.is_empty() || !batch.damaged.is_empty()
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

/// Whether this version's drain handles a file. The events of commits and rewrites are written before the drain can link
/// them, so they wait here untouched. This is the only place that knows about it: packet M3-5c takes it away, and the
/// round gets every file.
fn is_handled(content: &Content) -> bool {
    let Content::Bytes(bytes) = content else {
        return true;
    };
    match event::parse(bytes) {
        Ok(Parsed::Known(event)) => !matches!(event.body(), Body::Commit(_) | Body::Rewrite(_)),
        Ok(Parsed::Newer) | Err(_) => true,
    }
}
