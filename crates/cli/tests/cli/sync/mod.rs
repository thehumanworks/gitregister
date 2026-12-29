//! `sync` between two clones and a bare repository: what goes, what is held back, and what is left after a refusal, a race or
//! an interruption (ARCHITECTURE section 5.5). Each test runs with both Gits where Git decides.

mod answers;
mod auto;
mod dry;
pub(super) mod history;
mod interrupted;
mod ledger;
mod levels;
mod meanwhile;
mod newer;
mod published;
mod races;
mod restore;
mod sessions;
mod shared_with;
pub mod signing;
mod stopped;
mod went;

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use register_core::ids::CommitId;
use register_core::json::Json;
use register_core::ledger::Ledger;
use register_core::record::Record;
use register_core::sync::{Parsed, RemoteError};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::disturbed::Disturbed;
use crate::plant::{self, File, file, ledger_format};
use crate::processes::{Counted, gits};
use crate::recorded::{key, transcript};
use crate::{Fixture, Ran, everything, git, real, run_on};

/// Two clones and the bare repository that is the `origin` of both.
pub struct Two {
    pub a: Fixture,
    pub b: Fixture,
    pub remote: String,
    pub git: PathBuf,
}

impl Two {
    pub fn new(git_program: PathBuf) -> Two {
        Two::of("sha1", git_program)
    }

    pub fn of(format: &str, git_program: PathBuf) -> Two {
        let (a, b) = (Fixture::with_store(format), Fixture::with_store(format));
        let remote = a.dir.at("remote.git");
        let format = format!("--object-format={format}");
        let init = ["init", "-q", "--bare", "--initial-branch=main"];
        git("/", &[&init[..], &[&format, &remote]].concat());
        for one in [&a, &b] {
            git(&one.code, &["remote", "add", "origin", &remote]);
        }
        git(&a.code, &["push", "-q", "origin", "main"]);
        git(&b.code, &["fetch", "-q", "origin"]);
        git(&b.code, &["reset", "-q", "--hard", "origin/main"]);
        Two {
            a,
            b,
            remote,
            git: git_program,
        }
    }

    /// Both share with `origin` at this level.
    pub fn sharing(level: &str, git_program: PathBuf) -> Two {
        let two = Two::new(git_program);
        for one in [&two.a, &two.b] {
            one.ok(&["share", "origin", level]);
        }
        two
    }

    /// A clone of the remote that has no file contents of its own, with a register.
    fn partial(&self) -> Fixture {
        let code = self.a.dir.at("partial/code");
        git(&self.remote, &["config", "uploadpack.allowFilter", "true"]);
        let url = format!("file://{}", self.remote);
        git("/", &["clone", "-q", "--filter=blob:none", &url, &code]);
        for (name, value) in [("user.name", "A"), ("user.email", "a@example.com")] {
            git(&code, &["config", name, value]);
        }
        real(&code).ensure_store().unwrap();
        Fixture {
            dir: crate::support::TempDir::new(),
            code,
        }
    }

    /// A machine in a clone with the Git of this test.
    pub fn machine(&self, of: &Fixture) -> Disturbed {
        Disturbed::on(Counted::new(of, &self.git).host())
    }

    pub fn run(&self, of: &Fixture, arguments: &[&str]) -> Ran {
        run_on(arguments, &mut self.machine(of))
    }

    /// Runs `sync` with more arguments, checks the status, and gives what is said about `origin`.
    #[track_caller]
    pub fn sync(&self, of: &Fixture, more: &[&str], status: u8) -> Json {
        self.sync_on(&mut self.machine(of), more, status)
    }

    #[track_caller]
    pub fn sync_on(&self, machine: &mut Disturbed, more: &[&str], status: u8) -> Json {
        let ran = run_on(&[&["sync", "origin", "--json"], more].concat(), machine);
        assert_eq!(ran.status, status, "{} {}", ran.out, ran.err);
        about(&ran, "origin")
    }

    /// The names and the values of the refs of the register on the remote.
    pub fn refs(&self) -> Vec<(String, String)> {
        refs(&self.remote, "refs/register/")
    }

    pub fn session_on_remote(&self, session: &str) -> Option<String> {
        let name = session_name(session);
        let refs = self.refs().into_iter();
        refs.filter(|(one, _)| *one == name)
            .map(|(_, id)| id)
            .next()
    }

    /// The IDs of the snapshots in the ref of a session on the remote.
    fn snapshots_on_remote(&self, session: &str) -> Vec<String> {
        let name = session_name(session);
        let paths = git(&self.remote, &["ls-tree", "-r", "--name-only", &name]);
        let manifests = paths.lines().filter(|path| path.contains("manifest"));
        let snapshots = manifests.map(|path| {
            let mut parts = path.split('/').filter(|part| part.len() == 64);
            parts.next().unwrap_or(path).to_string()
        });
        snapshots.collect()
    }

    /// The paths of the records on the remote.
    pub fn records_on_remote(&self) -> Vec<String> {
        if self.refs().iter().all(|(name, _)| name != LEDGER_REF) {
            return Vec::new();
        }
        let paths = git(&self.remote, &["ls-tree", "-r", "--name-only", LEDGER_REF]);
        let records = paths.lines().filter(|path| *path != "format");
        records.map(str::to_string).collect()
    }

    /// Makes a commit with these records the ledger of the remote.
    fn plant(&self, parent: Option<&CommitId>, records: &[Record]) -> CommitId {
        let records = records.iter();
        let records = records.map(|record| file(record.path(), record.encode()));
        let files: Vec<File> = [ledger_format()].into_iter().chain(records).collect();
        let id = plant::commit_at(&self.remote, 1, "records\n", parent, &files);
        plant::point(&self.remote, LEDGER_REF, id.as_str());
        id
    }

    /// Writes a hook of the remote.
    pub fn hook(&self, name: &str, script: &str) {
        self.a
            .script(&format!("{}/hooks/{name}", self.remote), script);
    }
}

impl Fixture {
    /// Records a session with this prompt and links it to a commit.
    pub fn did(&self, session: &str, prompt: &str, minutes: u64, commit: &str) {
        // A file of the same size and time counts as unchanged.
        self.put_at(
            self.worked_here(session, prompt, minutes),
            1_790_000_000 + minutes,
        );
        let ran = self.import();
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        self.ok(&["link", commit, session]);
    }

    /// The transcript of a session that ran in this clone and nowhere else, so that nothing but its links holds it back.
    pub fn worked_here(&self, session: &str, prompt: &str, minutes: u64) -> String {
        let cwd = format!("\"cwd\":\"{}\",\"model\"", self.code);
        let first = transcript(session, prompt, 1).replacen("\"model\"", &cwd, 1);
        // Each more minute goes on where the one before ended.
        let more = (1..minutes).map(|minute| {
            let at = 1_790_600_060 + 60 * minute;
            format!("{{\"kind\":\"response\",\"at\":{at},\"text\":\"More.\"}}\n")
        });
        first + &more.collect::<String>()
    }

    /// Makes a commit on the current branch and gives its ID.
    pub fn committed(&self, message: &str) -> String {
        let commit = ["commit", "-q", "--allow-empty", "-m", message];
        git(&self.code, &commit);
        self.id("HEAD")
    }

    fn error_path(&self) -> String {
        format!("{}/state/remotes/origin/error", self.register())
    }

    /// The kind of the problem that is remembered about `origin`.
    pub fn error(&self) -> Option<&'static str> {
        let bytes = fs::read(self.error_path()).ok()?;
        match RemoteError::parse(&bytes) {
            Ok(Parsed::Known(error)) => Some(error.reason().as_str()),
            other => panic!("{other:?}"),
        }
    }

    fn trusted(&self) -> Option<Vec<u8>> {
        fs::read(format!("{}/state/remotes/origin/trusted", self.register())).ok()
    }

    /// What the store keeps of `origin`: names after the remote's own and values.
    pub fn kept(&self) -> Vec<(String, String)> {
        let start = "refs/register/remotes/origin/";
        let refs = refs(&self.store(), start).into_iter();
        refs.map(|(name, id)| (name.replacen(start, "refs/register/", 1), id))
            .collect()
    }

    /// Keeps the transcripts that a repository has as those of `origin`, as `transcript --fetch` leaves them. No `sync` asks for one
    /// that only others captured.
    fn knows_the_transcripts(&self, of: &str) {
        let all = "+refs/register/sessions/*:refs/register/remotes/origin/sessions/*";
        git(self.store(), &["fetch", "-q", of, all]);
    }

    /// Writes a program, by a process of its own: Linux does not start a file that is open for writing.
    pub fn script(&self, path: &str, script: &str) {
        let write = "mkdir -p \"${2%/*}\" && printf '%s' \"$1\" > \"$2\" && chmod +x \"$2\"";
        let text = format!("#!/bin/sh\n{script}\n");
        let done = std::process::Command::new("/bin/sh")
            .envs([crate::support::ceiling()])
            .args(["-c", write, "sh", &text, path])
            .status();
        assert!(done.unwrap().success());
    }
}

pub fn session_name(session: &str) -> String {
    session_ref(key(session).id().as_str()).unwrap()
}

pub fn refs(repository: &str, start: &str) -> Vec<(String, String)> {
    let format = "--format=%(refname) %(objectname)";
    let printed = git(repository, &["for-each-ref", format, start]);
    let refs = printed.lines().map(|line| line.split_once(' ').unwrap());
    refs.map(|(name, id)| (name.to_string(), id.to_string()))
        .collect()
}

/// What a document says about a remote. Something is an error exactly when the status says so.
#[track_caller]
pub fn about(ran: &Ran, remote: &str) -> Json {
    let document = ran.json();
    let one = list(&document, "remotes")
        .into_iter()
        .find(|one| text(one, "remote") == remote);
    let one = one.unwrap_or_else(|| panic!("{}", ran.out));
    assert_eq!(one.get("error").is_some(), ran.status == 2, "{}", ran.out);
    assert_eq!(document.get("error").is_some(), ran.status == 2);
    if ran.status == 2 {
        let problem = format!("{remote}: {}", text(&one, "error"));
        let said = ran.err.lines().filter(|line| line.ends_with(&problem));
        assert_eq!(said.count(), 1, "{} {}", ran.out, ran.err);
        assert!(problem.ends_with('.'), "{problem}");
    }
    one
}

#[track_caller]
pub fn text(document: &Json, name: &str) -> String {
    match document.get(name) {
        Some(Json::String(text)) => text.clone(),
        other => panic!("{name}: {other:?}"),
    }
}

#[track_caller]
pub fn number(document: &Json, name: &str) -> u64 {
    match document.get(name) {
        Some(Json::Number(number)) => number.parse().unwrap(),
        other => panic!("{name}: {other:?}"),
    }
}

#[track_caller]
pub fn list(document: &Json, name: &str) -> Vec<Json> {
    match document.get(name) {
        Some(Json::Array(list)) => list.clone(),
        other => panic!("{name}: {other:?}"),
    }
}

/// How the two halves ended.
#[track_caller]
fn ends(one: &Json) -> (String, String) {
    (text(one, "fetched"), text(one, "published"))
}

fn as_ends(fetched: &str, published: &str) -> (String, String) {
    (fetched.to_string(), published.to_string())
}

/// How many links, session records, withdrawals and tombstones went. Their paths are as many.
#[track_caller]
fn sent(one: &Json) -> [u64; 4] {
    let records = one.get("records").unwrap();
    let numbers = ["links", "sessions", "voids", "tombstones"].map(|name| number(records, name));
    assert_eq!(
        list(records, "paths").len() as u64,
        numbers.iter().sum::<u64>()
    );
    numbers
}

/// The session keys of the transcripts that went.
fn transcripts(one: &Json) -> Vec<String> {
    let all = list(one, "transcripts").into_iter();
    all.map(|one| text(one.get("session").unwrap(), "key"))
        .collect()
}

/// What was held back: each `what why`.
fn held(one: &Json) -> Vec<String> {
    let all = list(one, "held").into_iter();
    all.map(|one| format!("{} {}", text(&one, "what"), text(&one, "why")))
        .collect()
}

/// Makes a repository of a user without a register and without anything of `one` clone.
fn ledger_of(one: &Fixture) -> Ledger {
    one.ledger()
}
