//! Two clones and a remote, of which one has recorded a session and the other only knows of it, and what the tests ask of them.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use register_core::json::Json;
use register_core::record::Manifest;
use register_host::{Limits, Store};

use crate::disturbed::{Disturbed, Fault};
use crate::plant::{self, File};
use crate::processes::gits;
use crate::recorded::key;
use crate::support::TempDir;
use crate::sync::{Two, refs, session_name};
use crate::{Fixture, Ran, git, real, run_on};

/// The session that the first clone records and shares.
pub const SESSION: &str = "codex:1";
/// A word that only its transcript has.
pub const MARKER: &str = "zorblax";
/// The commands that ask for its transcript.
pub const READ: [&str; 2] = ["transcript", SESSION];
pub const FETCH: [&str; 3] = ["transcript", SESSION, "--fetch"];

/// The first clone shares a session with `origin` at the level `all`. The second one ran `fetch` and nothing else.
pub fn shared(git_program: PathBuf) -> Two {
    let two = recorded(git_program);
    let ran = two.run(&two.b, &["fetch", "origin"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    two
}

/// The same before the second clone ran anything.
pub fn recorded(git_program: PathBuf) -> Two {
    let two = Two::new(git_program);
    two.a.ok(&["share", "origin", "all"]);
    let prompt = format!("{MARKER} is what I ask for");
    two.a.did(SESSION, &prompt, 1, "HEAD");
    two.sync(&two.a, &[], 0);
    assert!(two.session_on_remote(SESSION).is_some());
    two
}

/// With the first Git.
pub fn plain() -> Two {
    shared(gits()[0].clone())
}

/// Runs a command, and gives the commands of Git that it ran too.
pub fn asked(two: &Two, of: &Fixture, arguments: &[&str]) -> (Ran, Vec<String>) {
    let mut machine = two.machine(of);
    let ran = run_on(arguments, &mut machine);
    let git = std::mem::take(&mut machine.git);
    (ran, git)
}

/// Whether one of these commands of Git went to a remote.
pub fn went_out(two: &Two, git: &[String]) -> bool {
    let words = ["ls-remote", " fetch ", " push ", "file://", &two.remote];
    let goes = |one: &String| words.iter().any(|word| one.contains(word));
    git.iter().any(goes)
}

/// Runs a command that has to print something and say nothing.
#[track_caller]
pub fn prints(two: &Two, of: &Fixture, arguments: &[&str]) -> String {
    let (ran, _) = asked(two, of, arguments);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{arguments:?}");
    ran.out
}

/// Runs a command that has to print nothing, and gives its message.
#[track_caller]
pub fn says(two: &Two, of: &Fixture, arguments: &[&str]) -> String {
    let (ran, _) = asked(two, of, arguments);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{}", ran.err);
    assert_eq!(apart(&ran.err).1.len(), 1, "{}", ran.err);
    ran.err
}

/// The lines on standard error that Git wrote, and those of gitregister itself.
pub fn apart(err: &str) -> (Vec<&str>, Vec<&str>) {
    err.lines().partition(|line| line.starts_with("  Git: "))
}

/// The names of the refs of the register that lead to something of a session.
pub fn refs_of(of: &Fixture, session: &str) -> Vec<String> {
    let id = key(session).id().as_str().to_string();
    let refs = refs(&of.store(), "refs/register/").into_iter();
    let names = refs.map(|(name, _)| name);
    names.filter(|name| name.ends_with(&id)).collect()
}

/// The ref under which a transcript of a remote is kept.
pub fn kept_as(remote: &str, session: &str) -> String {
    let own = session_name(session);
    own.replacen(
        "refs/register/",
        &format!("refs/register/remotes/{remote}/"),
        1,
    )
}

/// Whether any object of a store, in any form, has these words.
pub fn holds(of: &Fixture, words: &str) -> bool {
    let printed = Command::new("git")
        .envs([
            crate::support::ceiling(),
            ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
        ])
        .args(["cat-file", "--batch-all-objects", "--batch"])
        .current_dir(of.store())
        .output()
        .unwrap();
    assert!(printed.status.success() && !printed.stdout.is_empty());
    let words = words.as_bytes();
    printed.stdout.windows(words.len()).any(|at| at == words)
}

/// The manifest and the transcript of the state that a clone captured last.
pub fn captured(of: &Fixture, session: &str) -> (Manifest, Vec<u8>) {
    let (mut host, layout) = (real(&of.code), of.layout());
    let mut store = Store::new(&mut host, &layout, Limits::default());
    let snapshot = of.snapshots(session)[0].clone();
    let content = store.read_session_content(&key(session), Some(&snapshot));
    let content = content.unwrap().unwrap();
    let manifest = content.tree().manifest(&snapshot).unwrap().clone();
    (manifest, content.transcript().unwrap().to_vec())
}

/// Puts a tree with these files where a remote has the session.
pub fn put(remote: &str, session: &str, ended: u64, files: &[File]) -> String {
    let commit = plant::session_at(remote, &key(session), ended, files);
    commit.as_str().to_string()
}

/// A second remote of a clone, which has the commits of the first one.
pub fn second(of: &Fixture, name: &str) -> String {
    let path = of.dir.at(&format!("{name}.git"));
    git(
        "/",
        &["init", "-q", "--bare", "--initial-branch=main", &path],
    );
    git(&of.code, &["remote", "add", name, &path]);
    git(&of.code, &["push", "-q", name, "HEAD:refs/heads/main"]);
    path
}

/// Copies the register of one remote to another.
pub fn mirror(from: &str, to: &str) {
    git(
        to,
        &["fetch", "-q", from, "+refs/register/*:refs/register/*"],
    );
}

/// A clone of the remote that lacks something, with a register that has fetched.
pub fn clone(two: &Two, name: &str, option: &str) -> Fixture {
    let dir = TempDir::new();
    let code = dir.at(&format!("{name}/code"));
    git(&two.remote, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", two.remote);
    git("/", &["clone", "-q", option, &url, &code]);
    let clone = Fixture { dir, code };
    let ran = two.run(&clone, &["fetch", "origin"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    clone
}

/// The store's copy of the ledger of `origin`.
const COPY: &str = "refs/register/remotes/origin/ledger";

/// Moves that copy, and not the ledger of the clone, to what the remote has.
pub fn takes_the_copy(store: &str, remote: &str) {
    let ledger = format!("+refs/register/ledger:{COPY}");
    let fetch = ["fetch", "-q", "--no-write-fetch-head", remote, &ledger];
    git(store, &fetch);
}

/// Whether a merge with `origin` was cut short: the copy of its ledger has a file that the ledger of the clone lacks.
pub fn is_cut(of: &Fixture) -> bool {
    let store = of.store();
    let files = |name: &str| -> BTreeSet<String> {
        if refs(&store, name).is_empty() {
            return BTreeSet::new();
        }
        let listed = git(&store, &["ls-tree", "-r", "--name-only", name]);
        listed.lines().map(str::to_string).collect()
    };
    !files(COPY).is_subset(&files("refs/register/ledger"))
}

/// A `fetch` in this clone that is killed inside its merge: the copy of the ledger of the remote has moved, and the ledger of the
/// clone has not. The clone needs something to fetch.
#[track_caller]
pub fn cuts_a_merge(two: &Two, of: &Fixture) {
    let saved = of.dir.at("before-the-cut");
    crate::copy(&of.register(), &saved);
    for at in 1..60 {
        let mut machine = two.machine(of);
        machine.at_write = Some((at, Fault::EndsAfter));
        run_on(&["fetch", "origin"], &mut machine);
        drop(machine);
        if is_cut(of) {
            return;
        }
        crate::copy(&saved, &of.register());
    }
    panic!("no write of a fetch leaves a merge that was cut");
}

/// A machine that lets another program act at one request for the lock, from 1 on.
pub fn at_request(
    two: &Two,
    of: &Fixture,
    number: usize,
    mut act: impl FnMut() + 'static,
) -> Disturbed {
    let mut machine = two.machine(of);
    let mut requests = 0;
    machine.before_lock = Some(Box::new(move || {
        requests += 1;
        if requests == number {
            act();
        }
    }));
    machine
}

/// A machine that lets another program act once, just before the first look at a remote.
pub fn before_look(two: &Two, of: &Fixture, act: impl FnOnce() + 'static) -> Disturbed {
    let (mut machine, mut act) = (two.machine(of), Some(act));
    machine.before_git = Some(Box::new(move |args| {
        if args.contains(&"ls-remote")
            && let Some(act) = act.take()
        {
            act();
        }
    }));
    machine
}

/// The same just after the look with this number was answered, from 1 on. What the first one saw is used in the lock that comes
/// after it, and the second one follows a fetch.
pub fn after_look(
    two: &Two,
    of: &Fixture,
    number: usize,
    mut act: impl FnMut() + 'static,
) -> Disturbed {
    let mut machine = two.machine(of);
    let mut looks = 0;
    machine.after_look = Some(Box::new(move || {
        looks += 1;
        if looks == number {
            act();
        }
    }));
    machine
}

/// A member of a member of a document.
#[track_caller]
pub fn below<'j>(json: &'j Json, names: &[&str]) -> Option<&'j Json> {
    names.iter().try_fold(json, |json, name| json.get(name))
}

pub fn word<'j>(json: &'j Json, names: &[&str]) -> Option<&'j str> {
    below(json, names)?.as_str()
}
