//! The races of AutoSync.tla. Real Git, bare remotes, markers made where the hook or a killed process would leave them.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use register_core::event::{self, Body, Pushed, RemoteName, Updates};
use register_core::ids::Time;
use register_core::sync::Reason;
use register_core::sync::transport::{RemoteRef, proposed_updates};

use super::signing::signer::{Says, no_directory};
use super::*;
use crate::drain::name;
use crate::random::Rng;

// No such Linux or macOS process. A sync started behind a Git that has already ended.
const AUTO: &[&str] = &["sync", "--after-push", "origin", "--pid", "99999999"];

fn auto_args(digest: &str) -> Vec<&str> {
    [AUTO, &["--updates", digest]].concat()
}

fn proposal(two: &Two, new: &str, old: &str) -> Updates {
    proposed_updates(
        &RemoteName::new("origin").unwrap(),
        two.remote.as_bytes(),
        format!("refs/heads/main {new} refs/heads/main {old}\n").as_bytes(),
    )
    .unwrap()
}

// The original push that created main on the bare remote.
fn accepted(two: &Two) -> Updates {
    let tip = git(&two.remote, &["rev-parse", "main"]);
    proposal(two, tip.trim(), &"0".repeat(tip.trim().len()))
}

fn proposing(two: &Two, n: u64, new: &str) {
    let old = git(&two.remote, &["rev-parse", "main"]);
    let updates = proposal(two, new, old.trim());
    note(&two.a, n, "origin", 1, Some(99_999_999), Some(updates));
}

fn enable(a: &Fixture) {
    git(&a.code, &["config", "register.origin.auto", "true"]);
}

fn marker(a: &Fixture, n: u64, remote: &str, age: u64, pusher: Option<u32>) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    marker_at(a, n, remote, now - age, pusher);
}

fn marker_at(a: &Fixture, n: u64, remote: &str, at: u64, pusher: Option<u32>) {
    note(a, n, remote, at, pusher, None);
}

fn note(a: &Fixture, n: u64, remote: &str, at: u64, pusher: Option<u32>, updates: Option<Updates>) {
    a.queue(
        n,
        Body::Pushed(Pushed {
            updates,
            at: Time::new(at).unwrap(),
            remote: RemoteName::new(remote).unwrap(),
            pusher: pusher.and_then(std::num::NonZeroU32::new),
        }),
    );
}

/// The marker of a push to `origin` whose Git has ended.
pub(super) fn over(a: &Fixture, n: u64) {
    marker(a, n, "origin", 0, Some(99_999_999));
}

fn silent(ran: &Ran) {
    assert_eq!((ran.status, &*ran.out, &*ran.err), (0, "", ""));
}

fn automatic(two: &Two) {
    let updates = accepted(two);
    silent(&run_on(
        &auto_args(&updates.as_slice()[0]),
        Counted::new(&two.a, &two.git).host(),
    ));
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

// REQ-SYNC-008, D110. A matching marker already on disk is never evidence for the new worker.
// model: PushWitness.AbstentionKeepsTheReminder
#[test]
fn abstention_keeps_the_reminder() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let a = &two.a;
    enable(a);
    a.did("codex:1", "one", 1, "HEAD");
    let good = accepted(&two);
    note(a, 1, "origin", 1, Some(99_999_999), Some(good.clone()));
    over(a, 2);
    let mismatch = "a".repeat(64);
    for (args, refused) in [
        (AUTO.to_vec(), false),
        (auto_args(&mismatch), false),
        (auto_args(&good.as_slice()[0]), true),
    ] {
        let mut machine = two.machine(a);
        machine.auto_log = true;
        machine.refuses = refused.then_some("ls-remote");
        silent(&run_on(&args, &mut machine));
        assert_eq!(a.queued(), [name(1), name(2)]);
        assert!(two.refs().is_empty());
        assert!(a.error().is_none());
        assert!(a.logged().last().unwrap().contains("not-tried"));
    }
}

// REQ-SYNC-008, D110. Blind waiting keeps a reminder for the hour even on a real match.
// model: PushWitness.ARealMatchGetsATurn
#[test]
fn a_real_match_gets_a_turn() {
    for pusher in [None, Some(99_999_999)] {
        let two = Two::sharing("ledger", gits()[0].clone());
        let a = &two.a;
        enable(a);
        a.did("codex:1", "one", 1, "HEAD");
        let mut machine = two.machine(a);
        machine.auto_log = true;
        let updates = accepted(&two);
        let at = machine.now / 1_000_000_000 - 30;
        note(a, 1, "origin", at, pusher, Some(updates.clone()));
        let digest = &updates.as_slice()[0];
        let args = match pusher {
            Some(_) => auto_args(digest),
            None => vec!["sync", "--after-push", "origin", "--updates", digest],
        };
        silent(&run_on(&args, &mut machine));
        assert_eq!(two.records_on_remote().len(), 2);
        assert_eq!(a.queued().contains(&name(1)), pusher.is_none());
        if pusher.is_none() {
            assert!(machine.pauses > 0);
        }
    }
}

// REQ-SYNC-008, D110.
// model: PushWitness.ByHandNeedsNoWitness
#[test]
fn by_hand_needs_no_witness() {
    for reminder in [false, true] {
        let two = Two::sharing("ledger", gits()[0].clone());
        let a = &two.a;
        enable(a);
        a.did("codex:1", "one", 1, "HEAD");
        if reminder {
            over(a, 1);
        }
        two.sync(a, &[], 0);
        assert_eq!(two.records_on_remote().len(), 2);
        assert!(a.queued().is_empty());
    }
}

// REQ-SYNC-008, D103, D110. A surviving blind marker cannot be paired with a new
// reminder. A marker unreadable before the drain is not a new push when readable again.
#[test]
fn a_follow_up_needs_its_own_newly_ended_proposal() {
    for hand in [false, true] {
        for incomplete in [false, true] {
            let two = Rc::new(Two::sharing("ledger", gits()[0].clone()));
            let a = &two.a;
            enable(a);
            let mut machine = two.machine(a);
            machine.auto_log = true;
            let beside = two.clone();
            let updates = accepted(&two);
            if incomplete {
                a.queue_bytes(&name(1), b"unreadable");
                let once = Cell::new(false);
                let recovered = updates.clone();
                machine.after_read = Some(Box::new(move |path| {
                    if path.ends_with(&name(1)) && !once.replace(true) {
                        note(
                            &beside.a,
                            1,
                            "origin",
                            1,
                            Some(99_999_999),
                            Some(recovered.clone()),
                        );
                    }
                }));
            } else {
                let at = machine.now / 1_000_000_000 - 30;
                note(a, 1, "origin", at, None, Some(updates.clone()));
                let once = Cell::new(false);
                machine.after_look = Some(Box::new(move || {
                    if !once.replace(true) {
                        over(&beside.a, 2);
                    }
                }));
            }
            if hand {
                two.sync_on(&mut machine, &[], 0);
            } else {
                silent(&run_on(&auto_args(&updates.as_slice()[0]), &mut machine));
            }
            if incomplete {
                assert_eq!(a.queued(), [name(1)]);
            } else {
                assert_eq!(a.queued(), [name(1), name(2)]);
            }
        }
    }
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
// Count files, including two that wait for the same remote after a successful sync.
#[test]
fn status_counts_every_push_even_when_the_remotes_repeat() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let a = &two.a;
    let mirror = a.dir.at("mirror");
    git("/", &["init", "-q", "--bare", &mirror]);
    git(&a.code, &["remote", "add", "mirror", &mirror]);
    git(&a.code, &["config", "register.mirror.commits", "origin"]);
    a.ok(&["share", "mirror", "ledger"]);
    // The sync reads the test machine's fixed clock. Only the fourth push is old enough to clear.
    let mut machine = two.machine(a);
    let now = machine.now / 1_000_000_000;
    for (n, remote) in [(1, "origin"), (2, "origin"), (3, "mirror")] {
        marker_at(a, n, remote, now - 30, None);
    }
    marker_at(a, 4, "origin", now - 3601, None);
    assert_eq!(a.queued(), [name(1), name(2), name(3), name(4)]);
    two.sync_on(&mut machine, &[], 0);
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
        silent(&run_on(
            &auto_args(&accepted(&two).as_slice()[0]),
            &mut machine,
        ));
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

// REQ-SYNC-008, REQ-QUERY-009. Repeated pushes to a remote which is not
// shared, even after it is renamed, need only one reminder. A new name is
// important: a sync already in progress can still clear any of the old ones.
// model: AutoSyncMarkers.LivePushesStay
// model: AutoSyncMarkers.SharedIsUntouched
// model: AutoSyncMarkers.ASingletonIsNotRewritten
// model: AutoSyncMarkers.OneFileSuffices
#[test]
fn repair_combines_only_ended_pushes_to_an_unshared_remote() {
    let two = Two::sharing("ledger", gits()[0].clone());
    let a = &two.a;
    git(&a.code, &["config", "register.unclear.share", "future"]);
    git(&a.code, &["config", "register.gone.share", "ledger"]);
    for (i, remote) in ["origin", "gone", "unclear"].into_iter().enumerate() {
        for k in 1..=2 {
            marker(a, 2 * i as u64 + k, remote, 60, Some(99_999_999));
        }
    }
    marker(a, 7, "renamed", 60, Some(std::process::id()));
    marker(a, 8, "renamed", 30, None);
    marker(a, 9, "renamed", 3601, None);
    for n in 10..=30 {
        marker(a, n, "renamed", 60, Some(99_999_999));
    }
    a.ok(&["repair"]);
    let after = a.queued();
    assert_eq!(after.len(), 9, "{after:?}");
    for n in 1..=30 {
        assert_eq!(after.contains(&name(n)), n <= 8, "{n}: {after:?}");
    }
    a.ok(&["repair"]);
    assert_eq!(a.queued(), after);
    // The reminder still counts for the same remote, if that name returns.
    git(&a.code, &["remote", "add", "renamed", &two.remote]);
    a.ok(&["share", "renamed", "ledger"]);
    a.ok(&["sync", "renamed"]);
    assert_eq!(a.queued(), (1..=8).map(name).collect::<Vec<_>>());
}

// REQ-SYNC-008. A sync saw the first push. Between its drain and its
// completion another push ends, the settings change and repair runs.
// model: AutoSyncMarkers.AWaitingPushIsShown
#[test]
fn an_earlier_sync_cannot_clear_a_newer_push_combined_with_its_own() {
    let two = Rc::new(Two::sharing("ledger", gits()[0].clone()));
    let a = &two.a;
    note(a, 1, "origin", 1, Some(99_999_999), Some(accepted(&two)));
    let mut machine = two.machine(a);
    machine.auto_log = true;
    let beside = two.clone();
    let once = Cell::new(false);
    machine.after_look = Some(Box::new(move || {
        if !once.replace(true) {
            let a = &beside.a;
            note(a, 2, "origin", 1, Some(99_999_999), Some(accepted(&beside)));
            git(&a.code, &["config", "register.origin.share", "none"]);
            a.ok(&["repair"]);
            git(&a.code, &["config", "register.origin.share", "ledger"]);
        }
    }));
    two.sync_on(&mut machine, &[], 0);
    let waiting = a.queued();
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    assert!(![name(1), name(2)].contains(&waiting[0]));
    let bytes = fs::read(format!("{}/events/{}", a.register(), waiting[0])).unwrap();
    let event::Parsed::Known(reminder) = event::parse(&bytes).unwrap() else {
        panic!()
    };
    assert!(matches!(
        reminder.body(),
        Body::Pushed(Pushed { updates: None, .. })
    ));
    assert_eq!(status(a).get("hasPushWaiting"), Some(&Json::Bool(true)));
    two.sync(a, &[], 0);
    assert!(a.queued().is_empty());
}

// REQ-SYNC-008, REQ-STORE-007. A successful sync can have seen all the
// originals. No duplicate is left when it takes them before the new write.
// model: AutoSyncMarkers.NoDuplicateAfterASync
#[test]
fn a_repair_overtaken_by_a_sync_leaves_no_extra_marker() {
    for without_locks in [false, true] {
        let two = Two::new(gits()[0].clone());
        let a = &two.a;
        over(a, 1);
        over(a, 2);
        let mut machine = two.machine(a);
        machine.drains = true;
        machine.without_locks = without_locks;
        let events = format!("{}/events/", a.register());
        let code = a.code.clone();
        machine.before_write = Some(Box::new(move |path| {
            if path.starts_with(&events) {
                git(&code, &["config", "register.origin.share", "ledger"]);
                for n in [1, 2] {
                    fs::remove_file(format!("{events}{}", name(n))).unwrap();
                }
            }
        }));
        let ran = run_on(&["repair"], &mut machine);
        assert!(a.queued().is_empty(), "{ran:?}");
    }
}

// REQ-STORE-007. Until the new reminder is safely written, every old
// reminder stays. A killed repair can leave a duplicate just for the next run.
// model: AutoSyncMarkers.AWaitingPushIsShown
#[test]
fn a_repair_cut_after_the_new_marker_is_safe_to_repeat() {
    let two = Two::new(gits()[0].clone());
    let a = &two.a;
    over(a, 1);
    over(a, 2);
    let mut machine = two.machine(a);
    machine.drains = true;
    machine.ends_after_writing = Some("/events/");
    let ran = run_on(&["repair"], &mut machine);
    drop(machine);
    let waiting = a.queued();
    assert_eq!(waiting.len(), 3, "{ran:?}");
    assert!(waiting.contains(&name(1)) && waiting.contains(&name(2)));
    a.ok(&["repair"]);
    let single = a.queued();
    assert_eq!(single.len(), 1);
    a.ok(&["repair"]);
    assert_eq!(a.queued(), single);
}
