//! Looking at a remote, fetching into the store and pushing from it, with real Git and remotes on this machine.
//!
//! Every test runs with the Git on `PATH`, and once more with the one that `GITREGISTER_OLD_GIT` names, on both ends of
//! the connection. The dev shell sets that variable; where it is not set the tests run once.

mod answers;
mod cleanup;
mod environment;
mod errors;
mod fetch;
mod forms;
mod hooks;
mod limits;
mod names;
mod partial;
mod private;
mod push;
mod race;
mod refusals;
mod remotes;
mod reports;
mod settings;
mod signatures;
mod signing;
mod stored;
#[path = "../support/mod.rs"]
mod support;
mod unwritten;
mod whole;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionId};
use register_core::sync::transport::{Ask, Change, RemoteRef, Seen};
use register_host::transport::{End, Fetched, Pushed, Transport, TransportError, Wanted, Words};
use register_host::{Host, Layout, Limits, Locked, Mode, RealHost, StoreError};
use support::{Footprint, TempDir, git, make_repository, plain_env, put_program};

const LEDGER: &str = "refs/register/ledger";

/// The bytes of a file of the project, which some records have too.
const PROJECT: &str = "one\n";

/// Runs `test` with each Git, given the directories to put before those of `PATH`.
fn each_git(test: impl Fn(&str)) {
    eprintln!("with the git on PATH");
    test("");
    if let Some(old) = std::env::var_os("GITREGISTER_OLD_GIT") {
        eprintln!("with {}", old.display());
        let old = Path::new(&old);
        assert!(old.is_absolute() && old.is_file());
        test(old.parent().unwrap().to_str().unwrap());
    }
}

/// A bare remote with a branch and tags, and room for clones of it.
struct Field {
    dir: TempDir,
    /// Where the Git under test is, or nothing.
    git: String,
    remote: String,
}

/// A clone with a store.
struct Clone {
    code: String,
    layout: Layout,
    host: RealHost,
}

impl Field {
    fn new(git: &str, object_format: &str) -> Field {
        Field::below(git, object_format, "work")
    }

    /// The same in a directory with this name.
    fn below(git: &str, object_format: &str, name: &str) -> Field {
        let dir = TempDir::new();
        std::fs::create_dir(dir.at(name)).unwrap();
        let (seed, remote) = (dir.at("seed"), dir.at(&format!("{name}/remote.git")));
        make_repository(&seed, object_format);
        support::git("/", &["clone", "-q", "--bare", &seed, &remote]);
        support::git(&remote, &["config", "uploadpack.allowFilter", "true"]);
        std::fs::create_dir(dir.at("home")).unwrap();
        Field {
            dir,
            git: git.to_string(),
            remote,
        }
    }

    fn url(&self) -> String {
        format!("file://{}", self.remote)
    }

    /// A path beside the remote.
    fn at(&self, name: &str) -> String {
        let parent = Path::new(&self.remote).parent().unwrap();
        assert!(parent.starts_with(self.dir.path()));
        parent.join(name).to_str().unwrap().to_string()
    }

    /// A clone over the protocol, in which something of everything is changed.
    fn clone(&self, name: &str) -> Clone {
        self.clone_with(name, &[])
    }

    fn clone_with(&self, name: &str, options: &[&str]) -> Clone {
        let code = self.at(name);
        let (command, url) = (["clone", "-q"], self.url());
        git("/", &[&command, options, &[&url, &code]].concat());
        std::fs::write(format!("{code}/staged"), "staged\n").unwrap();
        git(&code, &["add", "staged"]);
        std::fs::write(format!("{code}/file"), "changed\n").unwrap();
        std::fs::write(format!("{code}/unknown"), "unknown\n").unwrap();
        self.open(&code)
    }

    /// The host in a directory of a clone, with a store.
    fn open(&self, code: &str) -> Clone {
        self.open_with(code, &[])
    }

    fn open_with(&self, code: &str, extra: &[(&str, &str)]) -> Clone {
        let mut host = self.host(code, extra);
        host.ensure_store().unwrap();
        Clone {
            code: code.to_string(),
            layout: host.discover().unwrap(),
            host,
        }
    }

    /// The host of a user whose home is `home`, in the background.
    fn host(&self, code: &str, extra: &[(&str, &str)]) -> RealHost {
        let mut env = plain_env(Path::new(&self.dir.at("home")));
        if !self.git.is_empty() {
            env.push(("PATH".into(), self.path().into()));
        }
        env.extend(
            extra
                .iter()
                .map(|(name, value)| (name.into(), value.into())),
        );
        RealHost::new(code.into(), env, "/bin/sh".into(), Mode::Background)
    }

    /// `PATH` with the Git under test first.
    fn path(&self) -> String {
        let path = std::env::var("PATH").unwrap();
        match self.git.as_str() {
            "" => path,
            git => format!("{git}:{path}"),
        }
    }

    /// The path of the Git under test, for a program that takes its place.
    fn real_git(&self) -> String {
        let path = self.path();
        let git = std::env::split_paths(&path).map(|dir| dir.join("git"));
        let git = git.into_iter().find(|git| git.is_file()).unwrap();
        git.to_str().unwrap().to_string()
    }

    /// Changes the configuration of the user, which counts for every clone.
    fn configure(&self, key: &str, value: &str) {
        let file = self.dir.at("home/.gitconfig");
        git("/", &["config", "--file", &file, "--add", key, value]);
    }

    /// What the remote has at a ref, or nothing.
    fn value(&self, name: &str) -> String {
        value(&self.remote, name)
    }

    /// Puts a hook on the remote.
    fn remote_hook(&self, name: &str, body: &str) {
        script(&format!("{}/hooks/{name}", self.remote), body);
    }
}

/// The words of Git that are passed on.
fn passed(words: &Words) -> &str {
    match words {
        Words::Passed(words) => words,
        Words::HeldBack { status } => panic!("held back, status {status}"),
    }
}

impl Clone {
    fn transport(&mut self) -> Transport<'_, RealHost> {
        Transport::new(&mut self.host, &self.layout)
    }

    fn footprint(&self) -> Footprint {
        Footprint::of(&self.code)
    }

    /// Makes a commit with these files in the store and with no ref.
    fn commit(&self, files: &[(&str, &str)], parents: &[&CommitId]) -> CommitId {
        make_commit(&self.layout.store(), files, parents)
    }

    fn look(&mut self, asked: &[Ask]) -> Result<Seen, TransportError> {
        self.transport().look(&origin(), asked)
    }

    /// The commit of the ledger on the remote.
    fn ledger(&mut self) -> Option<CommitId> {
        let name = RemoteRef::ledger();
        let seen = self.look(&[Ask::Ref(name.clone())]).unwrap();
        seen.at(&name).cloned()
    }

    /// Pushes like a caller who has not asked for the lock. The push may need it and does not wait. What had it before gave
    /// it back, but a program that another test starts can have a copy for a moment. Nothing was done then, and it is
    /// pushed again.
    fn push(&mut self, changes: &[Change]) -> Result<Pushed, TransportError> {
        let mut pushed = Err(StoreError::Busy.into());
        wait_until("the lock", || {
            pushed = self.push_with(changes, None);
            pushed != Err(StoreError::Busy.into())
        });
        pushed
    }

    /// Pushes, given what the caller has of the lock.
    fn push_with(
        &mut self,
        changes: &[Change],
        lock: Option<Locked>,
    ) -> Result<Pushed, TransportError> {
        self.transport().push(&origin(), changes.to_vec(), lock)
    }

    /// What became of the only change.
    fn push_one(&mut self, change: Change) -> End {
        let pushed = self.push(std::slice::from_ref(&change)).unwrap();
        assert_eq!(pushed.ends.len(), 1);
        assert_eq!(&pushed.ends[0].0, change.name());
        pushed.ends[0].1
    }

    /// Publishes a ledger that has to be taken.
    fn publish(&mut self, new: &CommitId, expected: Option<&CommitId>) {
        let change = Change::write(RemoteRef::ledger(), new.clone(), expected.cloned());
        assert_eq!(self.push_one(change), End::Taken);
    }

    fn fetch(
        &mut self,
        name: &RemoteRef,
        commit: &CommitId,
        tip: Option<&CommitId>,
    ) -> Result<Fetched, TransportError> {
        self.fetch_with(name, commit, tip, Limits::default())
    }

    /// Fetches a commit by its ID, whatever the ref has.
    fn fetch_commit(
        &mut self,
        name: &RemoteRef,
        commit: &CommitId,
    ) -> Result<Fetched, TransportError> {
        let lock = self.layout.lock();
        wait_until("the lock", || self.host.try_lock(&lock) == Ok(Locked::Held));
        let mut transport = Transport::new(&mut self.host, &self.layout);
        let limits = Limits::default();
        let fetched = transport.fetch_commit(&origin(), (name, commit), Locked::Held, limits);
        self.host.unlock(&lock).unwrap();
        fetched
    }

    /// Fetches with the lock, like a command that a person runs.
    fn fetch_with(
        &mut self,
        name: &RemoteRef,
        commit: &CommitId,
        tip: Option<&CommitId>,
        limits: Limits,
    ) -> Result<Fetched, TransportError> {
        let lock = self.layout.lock();
        wait_until("the lock", || self.host.try_lock(&lock) == Ok(Locked::Held));
        let wanted = Wanted { name, commit, tip };
        let fetched = self
            .transport()
            .fetch(&origin(), wanted, Locked::Held, limits);
        self.host.unlock(&lock).unwrap();
        fetched
    }

    /// Fetches the ledger that a look shows, and checks that the store has all of it and no ref of it.
    fn fetch_ledger(&mut self, tip: Option<&CommitId>) -> CommitId {
        let commit = self.ledger().unwrap();
        let fetched = self.fetch(&RemoteRef::ledger(), &commit, tip);
        assert_eq!(fetched, Ok(Fetched::Whole));
        self.assert_whole(&commit);
        commit
    }

    /// Asks a plain Git whether the store alone has everything of a commit.
    fn assert_whole(&self, commit: &CommitId) {
        let store = self.layout.store();
        let refs = git(&store, &["for-each-ref"]);
        assert_eq!(refs, "", "the fetch wrote a ref");
        git(&store, &["rev-list", "--objects", commit.as_str()]);
        let all = git(&store, &["log", "--format=%H", commit.as_str()]);
        for commit in all.lines() {
            // It reads every file.
            git(&store, &["archive", "--output=/dev/null", commit]);
        }
        assert!(!Path::new(&format!("{store}/shallow")).exists());
        assert!(!Path::new(&format!("{store}/objects/info/commit-graph")).exists());
        assert!(!Path::new(&format!("{store}/objects/info/commit-graphs")).exists());
        let sizes = git(&store, &["count-objects", "-v"]);
        assert!(sizes.contains("garbage: 0"), "{sizes}");
    }

    /// The IDs of the objects in each pack of the store.
    fn packs(&self) -> Vec<Vec<String>> {
        let packs = format!("{}/objects/pack", self.layout.store());
        let names = std::fs::read_dir(&packs).unwrap();
        let names = names.map(|entry| entry.unwrap().path());
        let indexes = names.filter(|path| path.extension().is_some_and(|end| end == "idx"));
        let ids = |path: std::path::PathBuf| {
            let listed = git(&packs, &["verify-pack", "-v", path.to_str().unwrap()]);
            let kinds = ["commit", "tree", "blob", "tag"];
            let lines = listed.lines().map(|line| line.split_whitespace());
            let ids = lines.filter_map(|mut words| {
                let (id, kind) = (words.next()?, words.next()?);
                kinds.contains(&kind).then(|| id.to_string())
            });
            ids.collect()
        };
        indexes.map(ids).collect()
    }
}

/// Compares two footprints, and names the files that differ.
fn assert_same(before: &Footprint, after: &Footprint) {
    let differ = |(path, content): &(&std::path::PathBuf, &Vec<u8>)| {
        before.files.get(*path) != Some(*content) || after.files.get(*path) != Some(*content)
    };
    let all = before.files.iter().chain(&after.files);
    let changed: Vec<_> = all.filter(differ).map(|(path, _)| path).collect();
    assert!(changed.is_empty(), "changed: {changed:?}");
    assert!(before == after, "Git says something else");
}

fn origin() -> RemoteName {
    RemoteName::new("origin").unwrap()
}

/// The ref of the session whose ID consists of this digit.
fn session(digit: char) -> RemoteRef {
    let id = SessionId::new(&digit.to_string().repeat(64)).unwrap();
    RemoteRef::session(&id).unwrap()
}

/// The value of a ref of a repository, or nothing.
fn value(repository: &str, name: &str) -> String {
    let format = "--format=%(objectname)";
    let value = git(repository, &["for-each-ref", format, name]);
    value.trim_end().to_string()
}

/// Runs a plain Git with something on its standard input.
fn feed(repository: &str, args: &[&str], input: &str) -> String {
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(repository)
        .env_clear()
        .envs([support::ceiling()]);
    command.env("PATH", std::env::var_os("PATH").unwrap());
    for (name, value) in [
        ("HOME", "/dev/null"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_AUTHOR_NAME", "gitregister"),
        ("GIT_AUTHOR_EMAIL", "gitregister@localhost"),
        ("GIT_AUTHOR_DATE", "1700000000 +0000"),
        ("GIT_COMMITTER_NAME", "gitregister"),
        ("GIT_COMMITTER_EMAIL", "gitregister@localhost"),
        ("GIT_COMMITTER_DATE", "1700000000 +0000"),
    ] {
        command.env(name, value);
    }
    let started = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
    let mut child = started.unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "git {args:?}");
    let output = String::from_utf8(output.stdout).unwrap();
    output.trim_end().to_string()
}

/// Makes a commit with these files, each in the directory `records`, and with no ref.
fn make_commit(repository: &str, files: &[(&str, &str)], parents: &[&CommitId]) -> CommitId {
    let mut entries = Vec::new();
    for (name, content) in files {
        let blob = feed(repository, &["hash-object", "-w", "--stdin"], content);
        entries.push(format!("100644 blob {blob}\t{name}\n"));
    }
    entries.sort_by_key(|entry| entry.split_once('\t').unwrap().1.to_string());
    let records = feed(repository, &["mktree"], &entries.concat());
    let root = format!("040000 tree {records}\trecords\n");
    let tree = feed(repository, &["mktree"], &root);
    let mut args = vec!["commit-tree", &tree];
    for parent in parents {
        args.extend(["-p", parent.as_str()]);
    }
    CommitId::new(&feed(repository, &args, "register\n")).unwrap()
}

/// Writes a program.
fn script(path: &str, body: &str) {
    put_program(path, format!("#!/bin/sh\n{body}\n"), 0o755);
}

/// Waits until `is_so`. Only a test that fails waits for all of this time.
fn wait_until(what: &str, mut is_so: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_so() {
        let waited = start.elapsed();
        assert!(waited < Duration::from_secs(120), "waited for: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}
