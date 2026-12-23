//! The two machines of the tests: one in memory, and the real one with every call written down.

use std::io::ErrorKind;

use register_cli::Machine;
use register_host::fake::FakeHost;
use register_host::{
    EntryKind, GitVersion, Host, HostError, Layout, Listing, Locked, Metadata, ObjectFormat,
    Output, RealHost, Repo,
};

/// A host with what a command needs beside it.
pub struct With<H> {
    pub host: H,
    pub layout: Result<Layout, HostError>,
    /// Each call that is not a question about the clock or the environment.
    pub calls: Vec<String>,
    /// A path that may not be looked at.
    pub refused: String,
    /// A directory with an entry whose name is not UTF-8. Some filesystems do not take such a name.
    pub not_utf8: String,
    /// Whether the filesystem has no locks.
    pub without_locks: bool,
    /// What another program does before each command of Git, given its arguments.
    pub meanwhile: Option<Meanwhile>,
}

/// What happens before a command of Git, given its arguments.
pub type Meanwhile = Box<dyn FnMut(&[&str])>;

/// The layout of a repository that is not there.
pub fn layout() -> Layout {
    Layout {
        common_dir: "/code/.git".to_string(),
        git_dir: "/code/.git".to_string(),
        worktree: Some("/code".to_string()),
        is_bare: false,
        object_format: ObjectFormat::Sha1,
        git_version: GitVersion {
            major: 2,
            minor: 50,
        },
    }
}

/// A machine in memory with a repository, or without one.
pub fn fake(host: FakeHost, layout: Result<Layout, HostError>) -> With<FakeHost> {
    With {
        host,
        layout,
        calls: Vec::new(),
        refused: String::new(),
        not_utf8: String::new(),
        without_locks: false,
        meanwhile: None,
    }
}

/// The real machine.
pub fn watched(mut host: RealHost) -> With<RealHost> {
    With {
        layout: host.discover(),
        host,
        calls: Vec::new(),
        refused: String::new(),
        not_utf8: String::new(),
        without_locks: false,
        meanwhile: None,
    }
}

/// What a program that ended well printed.
pub fn printed(text: &str) -> Result<Output, HostError> {
    Ok(Output {
        status: 0,
        stdout: text.into(),
        stderr: Vec::new(),
    })
}

impl<H: Host> With<H> {
    fn note(&mut self, call: String) -> &mut H {
        self.calls.push(call);
        &mut self.host
    }

    /// The same for a call about a path, unless that is refused.
    fn look(&mut self, call: &str, path: &str) -> Result<&mut H, HostError> {
        if path == self.refused {
            return Err(HostError::Io {
                operation: "look at",
                path: path.to_string(),
                kind: ErrorKind::PermissionDenied,
                code: Some(13),
            });
        }
        Ok(self.note(format!("{call} {path}")))
    }
}

impl<H: Host> Machine for &mut With<H> {
    fn discover(&mut self) -> Result<Layout, HostError> {
        self.layout.clone()
    }

    fn ensure_store(&mut self) -> Result<bool, HostError> {
        self.calls.push("ensure_store".to_string());
        Err(HostError::GitFailed {
            operation: "init",
            status: 128,
        })
    }
}

impl<H: Host> Host for &mut With<H> {
    fn git(&mut self, repo: Repo, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        if let Some(meanwhile) = &mut self.meanwhile {
            meanwhile(args);
        }
        let host = self.note(format!("{repo:?}: git {}", args.join(" ")));
        host.git(repo, args, stdin)
    }

    fn run(&mut self, program: &str, args: &[&str], stdin: &[u8]) -> Result<Output, HostError> {
        let host = self.note(format!("run {program} {}", args.join(" ")));
        host.run(program, args, stdin)
    }

    fn spawn_detached(&mut self, args: &[&str]) -> Result<(), HostError> {
        panic!("started {args:?} in the background")
    }

    fn read_file(&mut self, path: &str, limit: u64) -> Result<Vec<u8>, HostError> {
        self.look("read", path)?.read_file(path, limit)
    }

    fn write_file_atomic(&mut self, path: &str, _: &[u8]) -> Result<(), HostError> {
        panic!("wrote {path}")
    }

    fn create_exclusive(&mut self, path: &str, _: &[u8]) -> Result<bool, HostError> {
        panic!("created {path}")
    }

    fn append(&mut self, path: &str, _: &[u8]) -> Result<(), HostError> {
        panic!("wrote to {path}")
    }

    fn rename(&mut self, from: &str, _: &str) -> Result<(), HostError> {
        panic!("renamed {from}")
    }

    fn remove_file(&mut self, path: &str) -> Result<(), HostError> {
        panic!("removed {path}")
    }

    fn remove_dir(&mut self, path: &str) -> Result<(), HostError> {
        panic!("removed {path}")
    }

    fn list_dir(&mut self, path: &str) -> Result<Listing, HostError> {
        let not_utf8 = usize::from(path == self.not_utf8);
        let mut listing = self.look("list", path)?.list_dir(path)?;
        listing.not_utf8 += not_utf8;
        Ok(listing)
    }

    fn visit_dir(
        &mut self,
        path: &str,
        see: &mut dyn FnMut(Option<&str>, EntryKind) -> bool,
    ) -> Result<(), HostError> {
        if path == self.not_utf8 && !see(None, EntryKind::File) {
            return Ok(());
        }
        self.look("visit", path)?.visit_dir(path, see)
    }

    fn metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        self.look("metadata", path)?.metadata(path)
    }

    fn target_metadata(&mut self, path: &str) -> Result<Metadata, HostError> {
        self.look("target_metadata", path)?.target_metadata(path)
    }

    fn absolute(&self, path: &str) -> Result<String, HostError> {
        self.host.absolute(path)
    }

    fn resolve(&mut self, path: &str) -> Result<String, HostError> {
        self.look("resolve", path)?.resolve(path)
    }

    fn read_link(&mut self, path: &str) -> Result<String, HostError> {
        self.look("read_link", path)?.read_link(path)
    }

    fn probe_lock(&mut self, path: &str) -> Result<Option<Locked>, HostError> {
        let without_locks = self.without_locks;
        let locked = self.look("probe_lock", path)?.probe_lock(path)?;
        Ok(locked.map(|locked| {
            if without_locks {
                Locked::Unsupported
            } else {
                locked
            }
        }))
    }

    fn try_lock(&mut self, path: &str) -> Result<Locked, HostError> {
        let without_locks = self.without_locks;
        let host = self.note(format!("try_lock {path}"));
        match without_locks {
            true => Ok(Locked::Unsupported),
            false => host.try_lock(path),
        }
    }

    fn unlock(&mut self, path: &str) -> Result<(), HostError> {
        self.note(format!("unlock {path}")).unlock(path)
    }

    fn env(&self, name: &str) -> Option<String> {
        self.host.env(name)
    }

    fn now(&self) -> u64 {
        self.host.now()
    }
}
