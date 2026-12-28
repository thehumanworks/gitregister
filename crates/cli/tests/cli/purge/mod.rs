//! `purge`: what is left of a session here, on a remote and in the clone of somebody else (REQ-PRIV-002). Each test runs with
//! both Gits where Git decides.

mod arrived;
mod cut;
mod document;
mod failed;
mod gaps;
mod gc;
mod given_up;
mod here;
mod left;
mod lockless;
mod meanwhile;
mod others;
mod remotes;
mod senders;
mod signing;
mod state;
mod steps;
mod traces;

use std::fs;
use std::process::Command;

use register_core::json::Json;
use register_core::sync::Parsed;
use register_core::sync::purge::Purging;

use crate::disturbed::Disturbed;
use crate::processes::gits;
use crate::recorded::key;
use crate::sync::{Two, about, list, number, text};
use crate::{Fixture, Ran, git, run_on};

/// A word that only the transcripts of the session that is purged have.
const MARKER: &str = "zorblax";
const SESSION: &str = "codex:1";

/// The part of a hook that waits until the test makes this file. After five minutes the hook fails, so none stays when the test
/// ended early.
fn hook_waits(path: &str) -> String {
    format!(
        "i=0; while ! test -e \"{path}\"; do i=$((i + 1)); [ $i -gt 6000 ] && exit 1; sleep 0.05; done"
    )
}

impl Fixture {
    /// Whether any object of the store, in any form, has these words.
    fn holds(&self, words: &str) -> bool {
        let printed = Command::new("git")
            .envs([
                crate::support::ceiling(),
                ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
            ])
            .args(["cat-file", "--batch-all-objects", "--batch"])
            .current_dir(self.store())
            .output()
            .unwrap();
        assert!(printed.status.success());
        assert!(!printed.stdout.is_empty());
        let words = words.as_bytes();
        printed.stdout.windows(words.len()).any(|at| at == words)
    }

    /// The remotes where the deletion of a session waits, and how the last try ended there.
    fn waits(&self, session: &str) -> Vec<(String, Option<&'static str>)> {
        let Ok(bytes) = fs::read(self.note(session)) else {
            return Vec::new();
        };
        let Ok(Parsed::Known(purging)) = Purging::parse(&bytes) else {
            panic!("it cannot be read");
        };
        let remotes = purging.remotes().iter();
        let remotes = remotes.map(|one| {
            let last = one.last.map(|last| last.as_str());
            (one.remote.as_str().to_string(), last)
        });
        remotes.collect()
    }

    fn note(&self, session: &str) -> String {
        let id = key(session).id().as_str().to_string();
        format!("{}/state/purging/{id}", self.register())
    }

    /// What `show` says of the commit that everything here is linked to. No prompt of the session is in it.
    #[track_caller]
    fn shows_purged(&self) {
        let out = self.ok(&["show", "HEAD"]);
        assert!(out.contains("purged"), "{out}");
        assert!(!out.contains(MARKER));
    }
}

impl Two {
    /// The session of the tests is in both clones and on the remote, with a transcript of each clone, and each clone has captured
    /// another one that stays.
    fn with_session(level: &str, git: std::path::PathBuf) -> Two {
        let two = Two::sharing(level, git);
        two.a.did("codex:7", "stays", 1, "HEAD");
        two.a.did(SESSION, &format!("{MARKER} of a"), 1, "HEAD");
        two.b.did(SESSION, &format!("{MARKER} of b"), 2, "HEAD");
        two.b.did("codex:6", "stays", 1, "HEAD");
        for one in [&two.a, &two.b, &two.a] {
            two.sync(one, &[], 0);
        }
        two
    }

    /// Runs `purge` for the session of the tests, checks the status, and gives the document.
    #[track_caller]
    fn purge(&self, of: &Fixture, status: u8) -> Json {
        purge_on(&mut self.machine(of), SESSION, status)
    }

    fn has_marker(&self) -> bool {
        let names = self.refs().into_iter();
        let mut contents = names.map(|(name, _)| {
            let paths = git(&self.remote, &["ls-tree", "-r", "--name-only", &name]);
            let paths = paths.lines().map(str::to_string);
            let of = |path| {
                git(
                    &self.remote,
                    &["cat-file", "blob", &format!("{name}:{path}")],
                )
            };
            paths.map(of).collect::<String>()
        });
        contents.any(|content| content.contains(MARKER))
    }

    /// The paths of the tombstones on the remote.
    fn tombstones(&self) -> Vec<String> {
        let mut records = self.records_on_remote();
        records.retain(|path| path.starts_with("tombstones/"));
        records
    }
}

#[track_caller]
fn purge_on(machine: &mut Disturbed, session: &str, status: u8) -> Json {
    let ran = run_on(&["purge", session, "--json"], machine);
    assert_eq!(ran.status, status, "{} {}", ran.out, ran.err);
    of(&ran, session)
}

/// The same for a purge that goes well and first ends the merge of another run: it says that, once, and nothing else.
#[track_caller]
fn purge_after_a_cut_merge(machine: &mut Disturbed, session: &str) -> Json {
    let mut ran = run_on(&["purge", session, "--json"], machine);
    let note = "gitregister: an earlier run was cut short while it merged its ledger, and that merge was finished first.\n";
    assert_eq!(
        (ran.status, std::mem::take(&mut ran.err)),
        (0, note.to_string())
    );
    of(&ran, session)
}

/// The document of a run. It has an error exactly when the status says so, and never a word of the transcript.
#[track_caller]
fn of(ran: &Ran, session: &str) -> Json {
    let document = ran.json();
    assert_eq!(document.get("error").is_some(), ran.status == 2);
    assert_eq!(ran.err.is_empty(), ran.status == 0, "{}", ran.err);
    assert!(!ran.out.contains(MARKER) && !ran.err.contains(MARKER));
    let named = document.get("session").unwrap();
    assert_eq!(text(named, "key"), session);
    assert_eq!(text(named, "id"), key(session).id().as_str());
    document
}

/// The remotes of a document, and how each ended.
#[track_caller]
fn results(document: &Json) -> Vec<(String, String)> {
    let remotes = list(document, "remotes").into_iter();
    let remotes = remotes.map(|one| {
        let is_good =
            ["done", "nothing there", "given up"].contains(&text(&one, "result").as_str());
        assert_eq!(one.get("error").is_some(), !is_good, "{one:?}");
        (text(&one, "remote"), text(&one, "result"))
    });
    remotes.collect()
}

fn ended(remote: &str, result: &str) -> Vec<(String, String)> {
    vec![(remote.to_string(), result.to_string())]
}

fn waiting(remote: &str, last: &'static str) -> Vec<(String, Option<&'static str>)> {
    vec![(remote.to_string(), Some(last))]
}

fn is(document: &Json, name: &str) -> bool {
    match document.get(name) {
        Some(Json::Bool(is)) => *is,
        other => panic!("{name}: {other:?}"),
    }
}

/// How many snapshots and bytes of transcripts were here.
fn here(document: &Json) -> (u64, u64) {
    let here = document.get("here").unwrap();
    (number(here, "snapshots"), number(here, "bytes"))
}
