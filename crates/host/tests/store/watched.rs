//! The real host with every call written down, and with one fault if a test asks for it.

use register_host::{Host, HostError, Listing, Locked, Metadata, Output, RealHost, Repo};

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

pub struct Watched {
    pub inner: RealHost,
    /// The fault, and at which call from 1 on.
    pub fault: Option<(usize, Fault)>,
    pub calls: usize,
    /// An answer that is given for a Git command with this word, once, without running it.
    pub answer: Option<(&'static str, Output)>,
    /// The arguments and the input of each Git command.
    pub git: Vec<(Vec<String>, Vec<u8>)>,
}

impl Watched {
    pub fn new(inner: RealHost) -> Watched {
        Watched {
            inner,
            fault: None,
            calls: 0,
            answer: None,
            git: Vec::new(),
        }
    }

    /// The lines that `cat-file` was asked, with or without the content of the objects.
    pub fn asked(&self, option: &str) -> Vec<String> {
        let calls = self.git.iter();
        let of_kind = calls.filter(|(args, _)| args[0] == "cat-file" && args[1] == option);
        let lines = of_kind.flat_map(|(_, input)| std::str::from_utf8(input).unwrap().lines());
        lines.map(str::to_string).collect()
    }

    /// Passes a call on, unless the fault says otherwise. It is given how much of its input to use.
    fn pass<T>(
        &mut self,
        call: impl FnOnce(&mut RealHost, bool) -> Result<T, HostError>,
    ) -> Result<T, HostError> {
        self.calls += 1;
        let gone = Err(HostError::Killed {
            program: "test".to_string(),
            signal: 9,
        });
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
        assert_eq!(
            repo,
            Repo::Store,
            "the store has nothing to ask the code repository"
        );
        let words = args.iter().map(|arg| arg.to_string()).collect();
        self.git.push((words, stdin.to_vec()));
        if let Some((_, output)) = self.answer.take_if(|(word, _)| args.contains(word)) {
            return Ok(output);
        }
        self.pass(|host, whole| {
            let end = if whole { stdin.len() } else { stdin.len() / 2 };
            if !whole && stdin.is_empty() {
                return Err(HostError::NoStore);
            }
            host.git(repo, args, &stdin[..end])
        })
    }

    fn run(&mut self, _: &str, _: &[&str], _: &[u8]) -> Result<Output, HostError> {
        panic!("the store runs no program but Git")
    }

    fn spawn_detached(&mut self, _: &[&str]) -> Result<(), HostError> {
        panic!("the store starts nothing in the background")
    }

    fn read_file(&mut self, _: &str, _: u64) -> Result<Vec<u8>, HostError> {
        panic!("the store reads no file itself, a report of a crash least of all")
    }

    fn write_file_atomic(&mut self, _: &str, _: &[u8]) -> Result<(), HostError> {
        panic!("the store writes no file itself")
    }

    fn create_exclusive(&mut self, _: &str, _: &[u8]) -> Result<bool, HostError> {
        panic!("the store writes no file itself")
    }

    fn append(&mut self, _: &str, _: &[u8]) -> Result<(), HostError> {
        panic!("the store writes no log")
    }

    fn rename(&mut self, _: &str, _: &str) -> Result<(), HostError> {
        panic!("the store renames no file")
    }

    fn remove_file(&mut self, path: &str) -> Result<(), HostError> {
        self.pass(|host, whole| match whole {
            true => host.remove_file(path),
            false => Ok(()),
        })
    }

    fn list_dir(&mut self, path: &str) -> Result<Listing, HostError> {
        self.pass(|host, _| host.list_dir(path))
    }

    fn metadata(&mut self, _: &str) -> Result<Metadata, HostError> {
        panic!("the store looks at no permissions and no times")
    }

    fn try_lock(&mut self, _: &str) -> Result<Locked, HostError> {
        panic!("the lock is the caller's")
    }

    fn unlock(&mut self, _: &str) -> Result<(), HostError> {
        panic!("the lock is the caller's")
    }

    fn env(&self, name: &str) -> Option<String> {
        self.inner.env(name)
    }

    fn now(&self) -> u64 {
        self.inner.now()
    }
}
