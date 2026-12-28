//! The store against real Git: reading it, what it refuses, writing to it, interruptions and races.

mod apply;
mod beside_gc;
mod check;
mod commands;
mod crash;
mod held;
mod index;
mod keys;
mod killed;
mod leftovers;
mod make;
mod measure;
mod names;
mod part;
mod passing;
#[path = "../support/person.rs"]
mod person;
mod plant;
mod race;
mod read;
mod reader;
mod remote;
#[path = "../support/running.rs"]
mod running;
mod session;
mod strangers;
#[path = "../support/mod.rs"]
mod support;
mod unreadable;
mod unreferenced;
mod untrusted;
mod watched;
mod writers;

use std::path::Path;
use std::time::{Duration, Instant};

use register_core::ids::{CommitId, SessionKey};
use register_core::plan::{Moves, StorePlan};
use register_host::{Applied, Host, Layout, Limits, Locked, Mode, RealHost, Store, StoreError};
use support::{Footprint, TempDir, git, make_repository, plain_env};

/// The two kinds of repositories. Every test runs in both, unless it says why not.
const FORMATS: [&str; 2] = ["sha1", "sha256"];

/// A repository with an empty store. At the end of the test the repository itself must be as it was (REQ-STORE-001,
/// REQ-STORE-004).
struct Fixture {
    dir: TempDir,
    code: String,
    layout: Layout,
    host: RealHost,
    before: Footprint,
}

impl Fixture {
    fn new(object_format: &str) -> Fixture {
        let dir = TempDir::new();
        let code = dir.at("code");
        make_repository(&code, object_format);
        let before = Footprint::of(&code);
        let mut host = host(&code);
        host.ensure_store().unwrap();
        let layout = host.discover().unwrap();
        Fixture {
            dir,
            code,
            layout,
            host,
            before,
        }
    }

    fn store(&mut self) -> Store<'_, RealHost> {
        self.store_with(Limits::default())
    }

    /// Applies a plan like a command that a person runs: with the lock.
    fn apply(&mut self, plan: &StorePlan<'_>) -> Result<Applied, StoreError> {
        let lock = hold(&mut self.host, &self.layout);
        let applied = self.store().apply(plan, lock);
        self.host.unlock(&self.layout.lock()).unwrap();
        applied
    }

    fn store_with(&mut self, limits: Limits) -> Store<'_, RealHost> {
        Store::new(&mut self.host, &self.layout, limits)
    }

    /// Runs a plain Git command on the store.
    fn git(&self, args: &[&str]) -> String {
        git(self.layout.store(), args)
    }

    /// Every ref of the store with its object ID.
    fn refs(&self) -> String {
        self.git(&["for-each-ref", "--format=%(refname) %(objectname)"])
    }

    fn head(&mut self) -> Option<CommitId> {
        self.store().ledger_head().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            assert_eq!(Footprint::of(&self.code), self.before);
        }
    }
}

fn host(code: &str) -> RealHost {
    let env = plain_env(Path::new("/dev/null"));
    RealHost::new(code.into(), env, "/bin/sh".into(), Mode::Background)
}

/// How long a test waits for what has to come at some time. Only a test that fails waits that long.
const PATIENCE: Duration = Duration::from_secs(120);

/// Waits until `is_so`.
fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < PATIENCE, "waited for: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Takes the lock of the store, and waits as long as another has it: a writer, or for a moment a program that another
/// thread of the tests is starting, which has every open file of this process until it runs.
fn hold(host: &mut RealHost, layout: &Layout) -> Locked {
    let lock = layout.lock();
    wait_until("the lock", || host.try_lock(&lock).unwrap() == Locked::Held);
    Locked::Held
}

/// What a plan moved.
fn moves(applied: Result<Applied, StoreError>) -> Moves {
    match applied {
        Ok(Applied::Done(moves)) => moves,
        other => panic!("the plan was not applied: {other:?}"),
    }
}

/// The commit of the ref of a session.
fn session_head(host: &mut impl Host, layout: &Layout, session: &SessionKey) -> Option<CommitId> {
    let mut store = Store::new(host, layout, Limits::default());
    let read = store.read_session(session).unwrap();
    read.map(|manifests| manifests.commit().clone())
}
