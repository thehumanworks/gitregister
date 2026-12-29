//! The races of AutoSync.tla. Real Git, bare remotes, markers made where the hook or a killed process would leave them.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use register_core::event::{Body, Pushed, RemoteName};
use register_core::ids::Time;
use register_core::sync::Reason;
use register_core::sync::transport::RemoteRef;

use super::signing::signer::{Says, no_directory};
use super::*;
use crate::drain::name;
use crate::random::Rng;

// No such Linux or macOS process. A sync started behind a Git that has already ended.
const AUTO: &[&str] = &["sync", "--after-push", "origin", "--pid", "99999999"];

fn enable(a: &Fixture) {
    git(&a.code, &["config", "register.origin.auto", "true"]);
}

fn marker(a: &Fixture, n: u64, remote: &str, age: u64, pusher: Option<u32>) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    a.queue(
        n,
        Body::Pushed(Pushed {
            at: Time::new(now - age).unwrap(),
            remote: RemoteName::new(remote).unwrap(),
            pusher: pusher.and_then(std::num::NonZeroU32::new),
        }),
    );
}

fn over(a: &Fixture, n: u64) {
    marker(a, n, "origin", 0, Some(99_999_999));
}

fn silent(ran: &Ran) {
    assert_eq!((ran.status, &*ran.out, &*ran.err), (0, "", ""));
}

fn automatic(two: &Two) {
    silent(&run_on(AUTO, Counted::new(&two.a, &two.git).host()));
}

fn remember(a: &Fixture, reason: Reason, name: RemoteRef) {
    let error = RemoteError::new(Time::new(1).unwrap(), reason).about(name);
    fs::write(a.error_path(), error.encode().unwrap()).unwrap();
}

fn status(a: &Fixture) -> Json {
    let rows = list(&a.run(&["status", "--json"]).json(), "remotes");
    rows.into_iter()
        .find(|row| text(row, "remote") == "origin")
        .unwrap()
}

// REQ-SYNC-008
// model: AutoSync.ShownAsDoneIsDone
// model: Sharing.AWaitingPushIsShownEverywhere
#[test]
fn a_marker_goes_only_with_a_sync_that_saw_its_push() {
    let two = Rc::new(Two::sharing("ledger", gits()[0].clone()));
    let a = &two.a;
    over(a, 1);
    marker(a, 2, "elsewhere", 0, Some(99_999_999));
    two.sync(a, &["--dry-run"], 0);
    assert_eq!(a.queued(), [name(1), name(2)]);
    a.ok(&["fetch", "origin"]);
    assert_eq!(a.queued(), [name(1), name(2)]);
    // A push ends after the drain. With auto off the second marker has to stay.
    let mut machine = two.machine(a);
    machine.auto_log = true;
    let beside = two.clone();
    machine.after_look = Some(Box::new(move || over(&beside.a, 3)));
    two.sync_on(&mut machine, &[], 0);
    assert_eq!(a.queued(), [name(2), name(3)]);
    two.sync(a, &[], 0);
    assert_eq!(a.queued(), [name(2)]);
}

// REQ-SYNC-008
// model: AutoSync.ShownAsDoneIsDone
#[test]
fn a_sync_whose_drain_did_not_end_clears_no_marker() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let a = &two.a;
    over(a, 1);
    let commit = a.commit(10, &["one"]);
    a.queue_commit(2, 10, &commit);
    let mut machine = two.machine(a);
    machine.busy = 200; // every try of the drain, no more
    let ran = run_on(&["sync", "origin"], &mut machine);
    assert_eq!(ran.status, 0, "{}", ran.err);
    assert!(ran.err.contains("events"), "{}", ran.err);
    assert_eq!(a.queued(), [name(1), name(2)]);
    two.sync(a, &[], 0);
    assert!(!a.queued().contains(&name(1)));
}

// REQ-SYNC-008
// model: AutoSync.EveryRunEnds
// model: AutoSync.ShownAsDoneIsDone
#[test]
fn a_sync_ends_while_another_push_is_under_way() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let a = &two.a;
    enable(a);
    marker(a, 1, "origin", 60, Some(std::process::id()));
    marker(a, 2, "origin", 86_401, Some(std::process::id()));
    marker(a, 3, "origin", 60, None);
    automatic(&two);
    assert_eq!(a.queued(), [name(1), name(3)]);
    assert_eq!(a.logged().len(), 1);
    let mut machine = two.machine(a);
    machine.auto_log = true;
    let pid = std::process::id().to_string();
    silent(&run_on(
        &["sync", "--after-push", "origin", "--pid", &pid],
        &mut machine,
    ));
    assert_eq!(machine.pauses, 3000);
    assert_eq!(machine.locked, 0);
    assert!(machine.git.iter().all(|cmd| !cmd.contains("ls-remote")));
    assert_eq!(a.queued(), [name(1), name(3)]);
    assert_eq!(a.logged().len(), 2);
    assert!(a.logged()[1].contains("not-tried"));
}

// REQ-SYNC-008
// model: AutoSync.ShownAsDoneIsDone
#[test]
fn a_marker_without_a_process_stays_for_an_hour() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let a = &two.a;
    enable(a);
    marker(a, 1, "origin", 30, None);
    marker(a, 2, "origin", 3601, None);
    automatic(&two);
    assert_eq!(a.queued(), [name(1)]);
    assert_eq!(a.logged().len(), 1);
    assert_eq!(status(a).get("hasPushWaiting"), Some(&Json::Bool(true)));
}

// REQ-QUERY-009, REQ-SYNC-008 (FORMATS section 8): the alias and the remote it follows each get their own markers.
// Count files, including two that wait for the same remote. A successful sync can still leave all three behind.
#[test]
fn status_counts_every_push_even_when_the_remotes_repeat() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let a = &two.a;
    let mirror = a.dir.at("mirror");
    git("/", &["init", "-q", "--bare", &mirror]);
    git(&a.code, &["remote", "add", "mirror", &mirror]);
    git(&a.code, &["config", "register.mirror.commits", "origin"]);
    a.ok(&["share", "mirror", "ledger"]);
    for (n, remote) in [(1, "origin"), (2, "origin"), (3, "mirror")] {
        marker(a, n, remote, 30, None);
    }
    two.sync(a, &[], 0);
    let out = a.run(&["status"]).out;
    assert!(out.contains("3 events, 0 failed"), "{out}");
    assert!(
        out.contains("0 of sessions, 0 of commits, 0 of rewrites, 3 of pushes"),
        "{out}"
    );
    assert!(out.contains("without a process number"), "{out}");
    let json = a.run(&["status", "--json"]).json();
    let waiting = json.get("waiting").unwrap();
    assert_eq!(number(waiting, "events"), 3);
    assert_eq!(number(waiting, "pushEvents"), 3);
    assert!(list(waiting, "lowerBounds").is_empty());
    let rows = list(&json, "remotes");
    assert_eq!(rows.len(), 2);
    for row in rows {
        assert_eq!(row.get("hasPushWaiting"), Some(&Json::Bool(true)));
    }
    assert_eq!(a.queued(), [name(1), name(2), name(3)]);
}

// REQ-SYNC-008, REQ-QUERY-009
// model: Sharing.EveryPushIsFollowedEverywhere
// model: AutoSync.NothingWaitsWithoutAReason
#[test]
fn every_push_is_followed_by_a_sync() {
    for git_program in gits() {
        let two = Two::sharing("ledger", git_program);
        let a = &two.a;
        enable(a);
        let mirror = a.dir.at("mirror");
        git("/", &["init", "-q", "--bare", &mirror]);
        git(&a.code, &["remote", "add", "mirror", &mirror]);
        git(&a.code, &["config", "register.mirror.commits", "origin"]);
        git(&a.code, &["config", "register.mirror.auto", "true"]);
        a.ok(&["share", "mirror", "ledger"]);
        a.did("codex:1", "one", 1, "HEAD");
        // The first remote in name order stops before it looks. The second one gets its records.
        marker(a, 1, "mirror", 0, Some(99_999_999));
        over(a, 2);
        let error = format!("{}/state/remotes/mirror/error", a.register());
        fs::write(&error, "damaged").unwrap();
        automatic(&two);
        assert_eq!(a.queued(), [name(1)]);
        assert_eq!(two.records_on_remote().len(), 2);
        assert_eq!(a.logged().len(), 2);
        fs::remove_file(error).unwrap();
        automatic(&two);
        assert!(a.queued().is_empty());
        assert_eq!(
            git(&mirror, &["ls-tree", "-r", "--name-only", LEDGER_REF])
                .lines()
                .count(),
            3
        );
        for row in list(&a.run(&["status", "--json"]).json(), "remotes") {
            assert_eq!(row.get("hasPushWaiting"), Some(&Json::Bool(false)));
            assert_eq!(number(&row, "notThere"), 0);
        }
    }
}

// REQ-SYNC-005, REQ-SYNC-008, REQ-QUERY-009
// model: AutoSync.NothingWaitsWithoutAReason
// model: AutoSync.NoFailureIsStale
#[test]
fn nothing_waits_without_a_reason_when_every_program_has_ended() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let a = &two.a;
    enable(a);
    a.did("codex:1", "one", 1, "HEAD");
    two.hook("pre-receive", "exit 1");
    for n in 1..=4 {
        over(a, n);
        let mut machine = two.machine(a);
        machine.auto_log = true;
        silent(&run_on(AUTO, &mut machine));
        assert_eq!(a.error(), Some("refused"));
        assert_eq!(
            machine.git.iter().any(|cmd| cmd.contains("ls-remote")),
            n == 1
        );
        assert_eq!(a.logged().len(), n as usize);
        assert_eq!(a.queued().len(), n as usize);
        let row = status(a);
        assert_eq!(row.get("hasPushWaiting"), Some(&Json::Bool(true)));
        assert_eq!(text(row.get("error").unwrap(), "kind"), "refused");
        let words = a.run(&["status"]).out;
        assert!(
            words.contains("gitregister sync origin") && words.contains("refused"),
            "{words}"
        );
    }
    two.hook("pre-receive", "exit 0");
    two.sync(a, &[], 0);
    assert!(a.queued().is_empty());
    assert!(a.error().is_none());
}

// REQ-SYNC-005, REQ-LEDGER-004
// model: AutoSync.ANoIsKept
// model: AutoSync.AnAutomaticSyncDoesNotAskAgain
// model: Signing.AnAutomaticSyncDoesNotAskAgain
#[test]
fn an_automatic_sync_leaves_the_key_alone_after_a_failure() {
    let (two, signer) = Two::signing("ledger", &gits()[0]);
    let a = &two.a;
    enable(a);
    a.did("codex:1", "one", 1, "HEAD");
    signer.says(Says::No);
    for n in 1..=4 {
        over(a, n);
        automatic(&two);
        assert_eq!(signer.asked().len(), 1);
        assert_eq!(a.error(), Some("unsigned"));
        assert!(a.queued().contains(&name(n)));
        assert!(no_directory(a));
    }
    assert!(a.run(&["status"]).out.contains("unsigned"));
    assert_eq!(text(status(a).get("error").unwrap(), "kind"), "unsigned");
}

// REQ-SYNC-005, REQ-LEDGER-004
// model: AutoSync.APersonIsNeverTurnedAway
// model: Signing.ASyncByHandAsksAgain
#[test]
fn a_sync_by_hand_asks_the_key_again() {
    let (two, signer) = Two::signing("ledger", &gits()[0]);
    let a = &two.a;
    a.did("codex:1", "one", 1, "HEAD");
    signer.says(Says::No);
    two.sync(a, &[], 2);
    assert_eq!(a.error(), Some("unsigned"));
    signer.says(Says::Yes);
    two.sync(a, &[], 0);
    assert_eq!(signer.asked().len(), 2);
    assert!(a.error().is_none());
}

mod races;

// REQ-QUERY-009, REQ-PRIV-001
#[test]
fn the_local_status_counts_records_and_changes_of_consent_without_a_look() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let a = &two.a;
    enable(a);
    a.did("codex:1", "one", 1, "HEAD");
    let before = status(a);
    assert_eq!(number(&before, "notThere"), 2);
    assert_eq!(text(&before, "consent"), "stands");
    assert!(before.get("fetchedAt").is_none());
    two.sync(a, &[], 0);
    let after = status(a);
    assert_eq!(number(&after, "notThere"), 0);
    assert!(text(&after, "fetchedAt").ends_with('Z'));
    git(
        &a.code,
        &[
            "config",
            "remote.origin.url",
            "https://me:PLANTED@invalid.example/a",
        ],
    );
    git(&a.code, &["config", "register.origin.share", "all"]);
    git(&a.code, &["config", "register.origin.commits", "other"]);
    git(&a.code, &["config", "register.zz.fetch", "false"]);
    git(&a.code, &["config", "register.aa.share", "none"]);
    fs::create_dir_all(format!("{}/state/remotes/old", a.register())).unwrap();
    let mut machine = two.machine(a);
    let ran = run_on(&["status", "--json"], &mut machine);
    let rows = list(&ran.json(), "remotes");
    assert_eq!(
        rows.iter().map(|r| text(r, "remote")).collect::<Vec<_>>(),
        ["aa", "old", "origin", "zz"]
    );
    assert_eq!(text(&rows[2], "consent"), "share again");
    assert_eq!(text(&rows[2], "level"), "ledger");
    assert_eq!(
        list(&rows[2], "changed"),
        ["urls", "level", "commits"].map(|s| Json::String(s.to_string()))
    );
    let words = run_on(&["status"], &mut machine).out;
    assert!(
        words.contains("share again") && words.contains("gitregister share origin"),
        "{words}"
    );
    assert!(!words.contains("PLANTED") && !ran.out.contains("PLANTED"));
    for cmd in machine.git {
        assert!(
            !["ls-remote", "://", "rev-list"]
                .iter()
                .any(|word| cmd.contains(word)),
            "{cmd}"
        );
    }
}
