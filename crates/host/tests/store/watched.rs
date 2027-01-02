//! The real host with every call written down, and with one fault if a test asks for it.

use register_core::plan::StorePlan;
use register_host::forge::Bounds;
use register_host::{
    Applied, EntryKind, Host, HostError, Layout, Limits, Listing, Locked, Metadata, Output,
    RealHost, Repo, Store, StoreError,
};

/// How a call goes wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// It fails, and the program goes on.
    Fails,
    /// The process ends while it writes the input of Git, which gets the first half. A call without an input is not
    /// made at all.
    EndsWithin,
    /// The process ends when the call is done, and does not see the answer. For what is on the disk that is the same as
    /// an end before the next call.
    EndsAfter,
}

fn killed() -> HostError {
    HostError::Killed {
        program: "test".to_string(),
        signal: 9,
    }
}

/// The error for a path that may not be looked at.
pub fn denied(path: &str) -> HostError {
    HostError::Io {
        operation: "look at",
        path: path.to_string(),
        kind: std::io::ErrorKind::PermissionDenied,
        code: Some(13),
    }
}

/// Whether this is in the directory of a run that signs.
fn is_of_signing(path: &str) -> bool {
    path.contains("/register/signing/")
}

/// What another process does.
type Happens = Box<dyn FnOnce()>;

/// A question about the input of a Git command.
pub type OfInput = fn(&str) -> bool;

pub struct Watched {
    pub inner: RealHost,
    /// The fault, and at which call from 1 on.
    pub fault: Option<(usize, Fault)>,
    pub calls: usize,
    /// Each call in short.
    pub log: Vec<String>,
    /// An answer that is given for a Git command with this word, once, without running it.
    pub answer: Option<(&'static str, Output)>,
    /// The same, and it is given each time.
    pub refusal: Option<(&'static str, Output)>,
    /// What happens in another process just before a Git command with this word, once.
    pub before: Option<(&'static str, Happens)>,
    /// The same just before this call, from 1 on.
    pub before_call: Option<(usize, Happens)>,
    /// The time, if it is not that of the clock.
    pub time: Option<u64>,
    /// A directory that has one more entry, with a name that is not UTF-8. Some filesystems do not take such a name.
    pub not_utf8: Option<String>,
    /// A file that somebody else removes just before it is looked at.
    pub vanishes: Option<String>,
    /// A path that may not be looked at.
    pub denied: Option<String>,
    /// Whether the answer to a Git command with this word and this input is larger than a host takes.
    pub too_large: Option<(&'static str, OfInput)>,
    /// An object, and the size that Git says it has, whatever it has.
    pub size: Option<(String, u64)>,
    /// The arguments and the input of each Git command.
    pub git: Vec<(Vec<String>, Vec<u8>)>,
}

impl Watched {
    pub fn new(inner: RealHost) -> Watched {
        Watched {
            inner,
            fault: None,
            calls: 0,
            log: Vec::new(),
            answer: None,
            refusal: None,
            before: None,
            before_call: None,
            time: None,
            not_utf8: None,
            vanishes: None,
            denied: None,
            too_large: None,
            size: None,
            git: Vec::new(),
        }
    }

    /// Applies a plan. With [`Locked::Held`] it has the lock from before the plan until after it.
    pub fn apply(
        &mut self,
        layout: &Layout,
        plan: &StorePlan<'_>,
        lock: Locked,
    ) -> Result<Applied, StoreError> {
        if lock == Locked::Held {
            crate::hold(&mut self.inner, layout);
        }
        let applied = Store::new(self, layout, Limits::default()).apply(plan, lock);
        self.inner.unlock(&layout.lock()).unwrap();
        applied
    }

    /// The lines that `cat-file` was asked, with or without the content of the objects.
    pub fn asked(&self, option: &str) -> Vec<String> {
        let calls = self.git.iter();
        let of_kind = calls.filter(|(args, _)| args[0] == "cat-file" && args[1] == option);
        let lines = of_kind.flat_map(|(_, input)| std::str::from_utf8(input).unwrap().lines());
        lines.map(str::to_string).collect()
    }

    /// What happens when a file is looked at.
    fn meets(&mut self, path: &str) -> Result<(), HostError> {
        if self.vanishes.take_if(|gone| gone == path).is_some() {
            std::fs::remove_file(path).unwrap();
        }
        if self.denied.as_deref() == Some(path) {
            return Err(denied(path));
        }
        Ok(())
    }

    /// Passes a call on, unless the fault says otherwise. It is given how much of its input to use.
    fn pass<T>(
        &mut self,
        what: String,
        call: impl FnOnce(&mut RealHost, bool) -> Result<T, HostError>,
    ) -> Result<T, HostError> {
        self.calls += 1;
        self.log.push(what);
        if let Some((_, happens)) = self.before_call.take_if(|(at, _)| *at == self.calls) {
            happens();
        }
        let gone = Err(killed());
        let Some((at, fault)) = self.fault else {
            return call(&mut self.inner, true);
        };
        match (self.calls.cmp(&at), fault) {
            (std::cmp::Ordering::Less, _) | (std::cmp::Ordering::Greater, Fault::Fails) => {
                call(&mut self.inner, true)
            }
            (std::cmp::Ordering::Equal, Fault::EndsAfter) => {
                let _ = call(&mut self.inner, true);
                gone
            }
            (std::cmp::Ordering::Equal, Fault::EndsWithin) => {
                let _ = call(&mut self.inner, false);
                gone
            }
            _ => gone,
        }
    }
}

impl Host for Watched {
    fn git(&mut self, repo: Repo, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        assert_ne!(
            repo,
            Repo::Code,
            "the store has nothing to ask the code repository"
        );
        let part = (repo != Repo::Store).then(|| format!("{repo:?}:"));
        let words = args.iter().map(|arg| arg.to_string());
        let words = part.into_iter().chain(words).collect();
        self.git.push((words, stdin.to_vec()));
        if let Some((_, output)) = self.answer.take_if(|(word, _)| args.contains(word)) {
            return Ok(output);
        }
        if let Some((_, output)) = self
            .refusal
            .as_ref()
            .filter(|(word, _)| args.contains(word))
        {
            return Ok(output.clone());
        }
        if let Some((word, is_large)) = self.too_large
            && args.contains(&word)
            && is_large(std::str::from_utf8(stdin).unwrap())
        {
            return Err(HostError::OutputTooLarge {
                program: "git".to_string(),
                limit: 1,
            });
        }
        if let Some((_, happens)) = self.before.take_if(|(word, _)| args.contains(word)) {
            happens();
        }
        let size = self
            .size
            .clone()
            .filter(|_| args.contains(&"--batch-check"));
        let answer = self.pass(format!("git {}", args.join(" ")), |host, whole| {
            let end = if whole { stdin.len() } else { stdin.len() / 2 };
            if !whole && stdin.is_empty() {
                return Err(HostError::NoStore);
            }
            host.git(repo, args, &stdin[..end])
        });
        answer.map(|mut output| {
            if let Some((id, size)) = size {
                let lines = String::from_utf8(output.stdout).unwrap();
                let lines = lines.lines().map(|line| match line.strip_prefix(&id) {
                    Some(kind) => {
                        format!("{id} {} {size}\n", kind.split(' ').nth(1).unwrap())
                    }
                    None => format!("{line}\n"),
                });
                output.stdout = lines.collect::<String>().into_bytes();
            }
            output
        })
    }

    fn run(&mut self, _: &str, _: &[&str], _: &[u8]) -> Result<Output, HostError> {
        panic!("the store runs no program but Git")
    }

    fn run_within(
        &mut self,
        _: &str,
        _: &[&str],
        _: &[u8],
        _: Bounds,
    ) -> Result<Output, HostError> {
        panic!("the store asks no forge")
    }

    fn spawn_detached(&mut self, _: &[&str]) -> Result<(), HostError> {
        panic!("the store starts nothing in the background")
    }

    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        let is_keep = path.contains("/objects/pack/") && path.ends_with(".keep") && limit <= 64;
        // What can name a commit and is no ref.
        let names = path.ends_with("/store.git/HEAD") || path.contains("/store.git/logs/");
        // The IDs of what is in a pack, and none of its content.
        let is_index = path.contains("/store.git/objects/pack/") && path.ends_with(".idx");
        assert!(
            is_keep || names || is_index,
            "the store reads {path}, and a report of a crash least of all"
        );
        self.meets(path)?;
        self.pass(format!("read {path}"), |host, _| {
            host.read_file(path, limit)
        })
    }

    fn read_start(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        // Whether there is anything in the file of a single object, and whether it can be read.
        let is_single = path.contains("/store.git/objects/") && !path.contains("/pack/");
        assert!(is_single && limit == 1, "the store reads files whole");
        self.meets(path)?;
        self.pass(format!("read {path}"), |host, _| {
            host.read_start(path, limit)
        })
    }

    fn write_file_atomic(&mut self, path: &str, bytes: &[u8]) -> Result<(), HostError> {
        if is_of_signing(path) {
            return self.inner.write_file_atomic(path, bytes);
        }
        // Like signing, the synced marker has its own failure tests, separate from Git's call sequence.
        if let Some((_, id)) = path.rsplit_once("/register/state/drafts/") {
            assert!(register_core::ids::SessionId::new(id).is_some());
            assert!(bytes.is_empty());
            if matches!(self.fault, Some((at, Fault::EndsWithin | Fault::EndsAfter)) if at <= self.calls)
            {
                return Err(killed());
            }
            self.meets(path)?;
            return self.inner.write_file_atomic(path, bytes);
        }
        panic!("the store writes no file itself")
    }

    fn write_unsynced(&mut self, _: &str, _: &[u8]) -> Result<(), HostError> {
        panic!("the store writes no file itself")
    }

    fn create_directory(&mut self, _: &str) -> Result<bool, HostError> {
        panic!("a store does not announce a drain")
    }
    fn write_from(&mut self, _: &str, _: &str, _: &[u8]) -> Result<(), HostError> {
        panic!("a store does not write the state of a drain")
    }
    fn remove_temporaries(&mut self, _: &str, _: u64) -> Result<u64, HostError> {
        panic!("the store removes its own temporary files")
    }

    fn create_unsynced(&mut self, _: &str, _: &[u8]) -> Result<bool, HostError> {
        panic!("the store writes no file itself")
    }

    fn create_all_unsynced(&mut self, _: &[(String, &[u8])]) -> Result<Vec<bool>, HostError> {
        panic!("the store writes no file itself")
    }

    fn replace_unsynced(&mut self, _: &str, _: &[u8]) -> Result<(), HostError> {
        panic!("the store writes no file itself")
    }

    fn exchange(&mut self, _: &str, _: Option<&[u8]>, _: &[u8], _: u32) -> Result<bool, HostError> {
        panic!("the store writes no file itself")
    }

    fn set_mode(&mut self, _: &str, _: &[u8], _: u32) -> Result<bool, HostError> {
        panic!("the store writes no file itself")
    }

    fn append(&mut self, _: &str, _: &[u8]) -> Result<(), HostError> {
        panic!("the store writes no log")
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<(), HostError> {
        // The only one is that of an index that Git has made.
        assert!(from.contains("/objects/pack/tmp_idx_") && to.ends_with(".idx"));
        self.pass(format!("rename {from}"), |host, whole| match whole {
            true => host.rename(from, to),
            false => Ok(()),
        })
    }

    fn remove_file(&mut self, path: &str) -> Result<(), HostError> {
        self.pass(format!("remove {path}"), |host, whole| match whole {
            true => host.remove_file(path),
            false => Ok(()),
        })
    }

    fn list_dir(&mut self, path: &str) -> Result<Listing, HostError> {
        if self.denied.as_deref() == Some(path) {
            return Err(denied(path));
        }
        let not_utf8 = usize::from(self.not_utf8.as_deref() == Some(path));
        let mut listing = self.pass(format!("list {path}"), |host, _| host.list_dir(path))?;
        listing.not_utf8 += not_utf8;
        Ok(listing)
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), HostError> {
        self.pass(
            format!("remove directory {path}"),
            |host, whole| match whole {
                true => host.remove_dir(path),
                false => Ok(()),
            },
        )
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        self.meets(path)?;
        self.pass(format!("metadata {path}"), |host, _| host.metadata(path))
    }

    fn visit_dir(
        &mut self,
        _: &str,
        _: &mut dyn FnMut(Option<&str>, EntryKind) -> bool,
    ) -> Result<(), HostError> {
        panic!("the store lists its directories")
    }

    fn target_metadata(&mut self, _: &str) -> Result<Metadata, HostError> {
        panic!("the store follows no link")
    }

    fn absolute(&self, _: &str) -> Result<String, HostError> {
        panic!("the store has absolute paths")
    }

    fn resolve(&mut self, _: &str) -> Result<String, HostError> {
        panic!("the store follows no link")
    }

    fn read_link(&mut self, _: &str) -> Result<String, HostError> {
        panic!("the store follows no link")
    }

    fn probe_lock(&mut self, path: &str) -> Result<Option<Locked>, HostError> {
        assert!(is_of_signing(path), "the lock is the caller's");
        self.inner.probe_lock(path)
    }

    fn try_lock(&mut self, path: &str) -> Result<Locked, HostError> {
        assert!(is_of_signing(path), "the lock is the caller's");
        self.inner.try_lock(path)
    }

    fn unlock(&mut self, path: &str) -> Result<(), HostError> {
        assert!(is_of_signing(path), "the lock is the caller's");
        self.inner.unlock(path)
    }

    fn env(&self, name: &str) -> Option<String> {
        self.inner.env(name)
    }

    fn now(&self) -> u64 {
        self.time.unwrap_or(self.inner.now())
    }
}
