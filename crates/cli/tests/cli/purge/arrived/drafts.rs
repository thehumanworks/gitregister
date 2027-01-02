//! D112: the only local evidence of a session can be a killed writer's draft.

use super::*;
use crate::sync::session_name;
use register_host::{Locked, Store};

const OTHER: &str = "codex:7";
const FETCH: &[&str] = &["fetch", "origin"];
const ALONE: &[&str] = &["repair", "--nothing-running"];
// Still young at the receiving machine's clock, even without locks.
const RUN: &str = "refs/register/tmp/1800000000000000000-2-3";

fn draft(session: &str) -> String {
    format!("{RUN}/{}", key(session).id().as_str())
}

fn marker(one: &Fixture) -> String {
    format!(
        "{}/state/drafts/{}",
        one.register(),
        key(SESSION).id().as_str()
    )
}

/// The remote carries the tombstone but no session ref. Copy the old session tree alone,
/// as after fast-import, alongside a ledger draft and a draft of a session that stays.
fn receiving(command: &str, with_session: bool) -> Two {
    let two = Two::sharing("ledger", gits()[0].clone());
    let (a, b) = (&two.a, &two.b);
    a.did(SESSION, MARKER, 1, "HEAD");
    two.sync(a, &[], 0);
    b.did(OTHER, "quagga", 1, "HEAD");
    let store = b.store();
    git(&store, &["update-ref", &draft(OTHER), &session_name(OTHER)]);
    git(
        &store,
        &[
            "update-ref",
            &format!("{RUN}/ledger"),
            "refs/register/ledger",
        ],
    );
    if with_session {
        let spec = format!("{}:{}", session_name(SESSION), draft(SESSION));
        git(
            &store,
            &[
                "fetch",
                "--no-write-fetch-head",
                "--no-tags",
                &a.store(),
                &spec,
            ],
        );
        assert!(b.holds(MARKER));
    }
    if command == "scrub" {
        a.configure("register.redact.literal", MARKER);
    }
    let ran = two.run(a, &[command, SESSION]);
    assert_eq!(ran.status, 0, "{ran:?}");
    assert_eq!(two.tombstones().len(), 1);
    assert!(two.session_on_remote(SESSION).is_none());
    two
}

#[track_caller]
fn only_other_stays(one: &Fixture) {
    let state = one.ledger().session(&key(SESSION)).unwrap();
    assert!(state.purged() || !state.scrubbed().is_empty());
    assert!(!one.refs().contains(RUN));
    assert_eq!(one.names("state/drafts"), [key(OTHER).id().as_str()]);
    assert!(one.holds("quagga") && !one.holds(MARKER));
    assert!(one.led_to().is_empty() && !one.is_open_here());
}

// REQ-PRIV-002, REQ-PRIV-003: neither the ledger draft nor another session's marker counts.
// model: Draft.TypeOK, Draft.NoFileForNothing, Draft.OtherSessionStays
#[test]
fn another_sessions_draft_does_not_start_a_removal() {
    for command in ["purge", "scrub"] {
        let two = receiving(command, false);
        assert_eq!(files_written(&two, &two.b), 0, "{command}");
        only_other_stays(&two.b);
    }
}

// REQ-PRIV-002, REQ-STORE-007, REQ-SYNC-006: stop at the note, then Git succeeds but a
// person's ref keeps the objects. Neither losing the draft nor hiding the session finishes it.
// model: Draft.NoteBeforeMerge, Draft.EvidenceSurvives, Draft.FinishedHereIsGone, Draft.RetryFinishes
#[test]
fn a_cut_fetch_and_a_failed_retry_keep_the_evidence() {
    let two = receiving("purge", true);
    let b = &two.b;
    let mine = "refs/heads/mine";
    git(b.store(), &["update-ref", mine, &draft(SESSION)]);
    let mut cut = two.machine(b);
    cut.ends_after_writing = Some("/state/purging/");
    assert_eq!(run_on(FETCH, &mut cut).status, 2);
    // A process cut off before unlock loses its file descriptors on exit.
    drop(cut);
    assert!(b.led_to().is_empty() && b.is_open_here() && b.holds(MARKER));
    assert!(b.kept().is_empty() && b.ledger().session(&key(SESSION)).is_none());
    assert!(fs::read(marker(b)).unwrap().is_empty());

    assert_eq!(two.run(b, FETCH).status, 2);
    assert!(b.ledger().session(&key(SESSION)).unwrap().purged());
    assert!(b.is_open_here() && b.holds(MARKER));
    assert!(fs::read(marker(b)).unwrap().is_empty());
    git(b.store(), &["update-ref", "-d", mine]);
    assert_eq!(two.run(b, FETCH).status, 0);
    only_other_stays(b);
}

// REQ-PRIV-002, REQ-STORE-007: losing the final write cannot turn a pending removal into success.
// model: Draft.RetryFinishes
#[test]
fn a_failed_final_note_stays_open_after_the_marker_goes() {
    let one = Fixture::with_store("sha1");
    let path = marker(&one);
    crate::write(&path, b"");
    let mut machine = Disturbed::new(&one.code);
    machine.keeps = Some("/state/purging/");
    let done = purge_on(&mut machine, SESSION, 2);
    assert!(!fs::exists(path).unwrap());
    assert!(one.is_open_here() && !super::super::left::is_removed(&done));
    let done = purge_on(&mut Disturbed::new(&one.code), SESSION, 0);
    assert!(!one.is_open_here() && super::super::left::is_removed(&done));
}

/// A second writer sees the draft age past one hour just before the receiver lists
/// refs for the arriving tombstone. A marker read before that list would miss both.
fn tidy_at_lookup(b: &Fixture, machine: &mut Disturbed) {
    let layout = b.layout();
    let mut writer = Disturbed::new(&b.code);
    writer.now = machine.now + 3_601_000_000_000;
    let mut fetched = false;
    machine.before_git = Some(Box::new(move |args| {
        fetched |= args.contains(&"fetch");
        if fetched
            && args.contains(&"refs/register/tmp")
            && args.contains(&"refs/register/sessions")
        {
            fetched = false;
            Store::new(&mut &mut writer, &layout, Default::default())
                .tidy(Locked::Unsupported)
                .unwrap();
        }
    }));
}

// REQ-PRIV-002, REQ-PRIV-003, REQ-STORE-007: even after the objects are gone, a failed
// marker removal leaves here for the next fetch or, without locks, the person's repair.
// model: Draft.EvidenceSurvives, Draft.OnlyRepairWithoutLocks, Draft.OtherSessionStays
// model: Draft.FinishedHereIsGone, Draft.RetryFinishes
#[test]
fn the_marker_goes_after_the_objects_and_before_here() {
    for command in ["purge", "scrub"] {
        for without_locks in [false, true] {
            let two = receiving(command, true);
            let b = &two.b;
            let mut machine = two.machine(b);
            machine.without_locks = without_locks;
            let finish = if without_locks {
                tidy_at_lookup(b, &mut machine);
                let ran = run_on(FETCH, &mut machine);
                assert_eq!(ran.status, 2, "{command}: {ran:?}");
                assert!(!machine.git.iter().any(|call| call.contains(" gc ")));
                assert!(b.is_open_here());
                ALONE
            } else {
                b.did("codex:8", "unrelated", 2, "HEAD");
                FETCH
            };
            assert!(b.led_to().is_empty() && b.holds(MARKER));
            assert!(fs::read(marker(b)).unwrap().is_empty());

            machine.keeps = Some("/state/drafts/");
            let ran = run_on(finish, &mut machine);
            assert_eq!(ran.status, 2, "{command} {finish:?}: {ran:?}");
            assert!(b.is_open_here() && !b.holds(MARKER));
            assert!(fs::read(marker(b)).unwrap().is_empty());
            let mut retry = two.machine(b);
            retry.without_locks = without_locks;
            let ran = run_on(finish, &mut retry);
            assert_eq!(ran.status, 0, "{command} {finish:?}: {ran:?}");
            only_other_stays(b);
        }
    }
}
