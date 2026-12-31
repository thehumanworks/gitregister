//! The boundary between an ordinary removal and the one command that can finish it (D94).

use std::cell::Cell;
use std::rc::Rc;

use super::super::left::without_index;
use super::*;
use crate::disturbed::Fault;
use crate::import::EXAMPLE;
use crate::sync::session_name;

// REQ-PRIV-002, REQ-STORE-007. A writer that died can have left a ref, temporary bytes, a pack that
// cannot be seen or a crash report. The register must have none of them after the person was told it is gone.
// model: Store.FinishedHereIsGone
// model: Store.RepairOfAnOrderedStoreWritesNothing
// model: Announce.FinishedHereIsGoneHere
#[test]
fn what_ends_a_removal_left_nothing_of_the_session() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let one = &two.a;
        let odd = without_index(one);
        let unfinished = ["objects/pack/tmp_pack_Ab12", "fast_import_crash_1234"];
        let old = one.led_to()[0].clone();
        stays_open(&two, one, &["purge", SESSION]);
        for name in unfinished {
            crate::write(&format!("{}/{name}", one.store()), MARKER.as_bytes())
        }
        let temporary = "refs/register/tmp/1-2-3/ledger";
        git(one.store(), &["update-ref", temporary, &old]);
        let lock = format!("{}/{}.lock", one.store(), session_name(SESSION));
        crate::write(&lock, b"");
        let mut machine = two.without_locks(one);
        let ran = run_on(&ALONE, &mut machine);
        assert_eq!(ran.status, 0, "{ran:?}");
        let calls: Vec<_> = machine
            .git
            .iter()
            .filter(|one| one.contains(" gc "))
            .collect();
        assert!(
            calls
                .iter()
                .any(|call| call.contains("--prune=now") && call.contains("gc.packRefs=false")),
            "{calls:?}"
        );
        for path in [lock, odd] {
            assert!(!fs::exists(&path).unwrap(), "{path}");
        }
        for name in unfinished {
            assert!(!fs::exists(format!("{}/{name}", one.store())).unwrap());
        }
        assert!(!one.refs().contains(temporary));
        one.is_rid();
        git(one.store(), &["fsck", "--connectivity-only"]);
        // No second pass starts Git for a write.
        let mut again = two.without_locks(one);
        assert_eq!(run_on(&ALONE, &mut again).status, 0);
        assert!(
            !again
                .git
                .iter()
                .any(|cmd| [" gc ", "update-ref", "fast-import", "index-pack"]
                    .iter()
                    .any(|part| cmd.contains(part))),
            "{:?}",
            again.git
        );
    }
}

// REQ-PRIV-002. Even with locks, what a killed git created after the look for leftovers keeps a removal open.
// model: Store.FinishedHereIsGone
#[test]
fn a_file_left_by_git_during_the_gc_keeps_the_removal_open() {
    let files = ["objects/pack/tmp_pack_late", "fast_import_crash_456"];
    for (program, name) in gits()
        .into_iter()
        .flat_map(|git| files.map(|name| (git.clone(), name)))
    {
        let two = Two::with_session("all", program);
        let one = &two.a;
        let path = format!("{}/{name}", one.store());
        let mut machine = two.machine(one);
        // Git can prune tmp_pack_* itself. Leave the file as the real gc returns,
        // after that prune and before gitregister can ask the store what remains.
        let script = format!(
            r#"#!/bin/sh
for arg do
    if [ "$arg" = --prune=now ]; then
        '{git}' "$@" || exit $?
        printf '%s' '{MARKER}' >'{late}'
        exit $?
    fi
done
exec '{git}' "$@"
"#,
            git = two.git.display().to_string().replace('\'', "'\\''"),
            late = path.replace('\'', "'\\''"),
        );
        crate::support::put_program(one.dir.at("counted/git"), script, 0o755);
        // Updating the copy of the remote's ledger tidies the store again.
        // Keep this file through that write, until the retry on a fresh machine.
        machine.keeps = Some(name);
        let ran = run_on(&["purge", SESSION], &mut machine);
        assert_eq!(ran.status, 2, "{name}: {ran:?}");
        assert!(ran.err.contains(name), "{ran:?}");
        assert!(
            one.is_open_here() && one.waits(SESSION).is_empty(),
            "{ran:?}"
        );
        assert_eq!(fs::read(&path).unwrap(), MARKER.as_bytes());
        assert!(!ran.out.contains(MARKER) && !ran.err.contains(MARKER));
        two.purge(one, 0);
        one.is_rid();
        assert!(!fs::exists(&path).unwrap());
    }
}

// REQ-PRIV-002. Nobody deletes the person's ref. It does not cause repeated repacks when a removal is not outstanding.
// model: Store.FinishedHereIsGone
#[test]
fn a_ref_of_somebody_else_keeps_a_removal_open() {
    let two = Two::with_session("all", gits()[0].clone());
    let one = &two.a;
    let mine = "refs/heads/mine";
    git(one.store(), &["update-ref", mine, &session_name(SESSION)]);
    stays_open(&two, one, &["purge", SESSION]);
    let ran = run_on(&ALONE, &mut two.without_locks(one));
    assert_eq!(ran.status, 2, "{ran:?}");
    assert!(ran.out.contains(mine) || ran.err.contains(mine), "{ran:?}");
    assert!(one.is_open_here() && one.holds(MARKER));
    git(one.store(), &["update-ref", "-d", mine]);
    finish(&two, one);
    one.is_rid();
}

// REQ-STORE-007, REQ-PRIV-002. Losing the announcement while the gc runs, or a change of the file
// that another writer needs, prevents a stale answer from taking here out.
// model: Announce.FinishedHereIsGoneHere
#[test]
fn the_end_of_a_removal_that_lost_its_directory_leaves_here() {
    for lost in [true, false] {
        let two = Two::with_session("all", gits()[0].clone());
        let one = &two.a;
        stays_open(&two, one, &["purge", SESSION]);
        let drains = format!("{}/state/drains", one.register());
        let note = one.note(SESSION);
        let original = fs::read(&note).unwrap();
        let mut machine = two.without_locks(one);
        let at = note.clone();
        let ran_once = Rc::new(Cell::new(false));
        let seen = Rc::clone(&ran_once);
        machine.before_git = Some(Box::new(move |args| {
            if args.contains(&"--prune=now") && !seen.replace(true) {
                if lost {
                    let path = fs::read_dir(&drains)
                        .unwrap()
                        .next()
                        .unwrap()
                        .unwrap()
                        .path();
                    fs::remove_dir(path).unwrap();
                } else {
                    // A file from a later version is never ours to overwrite.
                    fs::write(&at, b"{\"v\":1000}").unwrap();
                }
            }
        }));
        let ran = run_on(&ALONE, &mut machine);
        assert!(ran_once.get(), "{ran:?}");
        assert_eq!(ran.status, 2, "{ran:?}");
        let expected = if lost { &original[..] } else { b"{\"v\":1000}" };
        assert_eq!(fs::read(&note).unwrap(), expected);
        fs::write(&note, original).unwrap();
        finish(&two, one);
        one.is_rid();
    }
}

// REQ-STORE-007, REQ-PRIV-002. A failed or killed command may leave its lock, but the next one alone can retire it.
// model: Store.APurgeIsFinished
// model: Announce.ARemovalIsFinished
#[test]
fn a_kill_anywhere_in_the_last_repair_needs_only_one_more_repair() {
    let two = Two::with_session("all", gits()[0].clone());
    let one = &two.a;
    stays_open(&two, one, &["purge", SESSION]);
    let saved = one.dir.at("before");
    crate::copy(&one.register(), &saved);
    let mut first = two.without_locks(one);
    let ran = run_on(&ALONE, &mut first);
    assert_eq!(ran.status, 0, "{ran:?}");
    assert!(first.changes.len() > 2);
    let every = std::env::var("GITREGISTER_TESTS").as_deref() == Ok("whole");
    let calls = first.changes.iter().chain(&first.of_git);
    let calls: std::collections::BTreeSet<_> = calls.copied().collect();
    for (index, at) in calls.iter().enumerate() {
        if !every && index % 6 != 0 && !first.changes.contains(at) {
            continue;
        }
        crate::copy(&saved, &one.register());
        let mut killed = two.without_locks(one);
        killed.fault = Some((*at, Fault::EndsAfter));
        let _ = run_on(&ALONE, &mut killed);
        drop(killed);
        if !one.is_open_here() {
            assert!(!one.holds(MARKER), "kill at {at}");
        }
        finish(&two, one);
        one.is_rid();
    }
}

// REQ-CAPTURE-009, REQ-STORE-007. Only a drain with its own directory can write the capture cache without locks.
#[test]
fn an_import_without_locks_writes_no_capture_cache() {
    for without in [true, false] {
        let one = Fixture::with_store("sha1");
        one.put(EXAMPLE);
        let mut machine = Disturbed::new(&one.code);
        machine.without_locks = without;
        let ran = one.import_with(&mut machine);
        assert_eq!(ran.status, 0, "{ran:?}");
        assert_eq!(one.transcripts(), [EXAMPLE]);
        assert_eq!(fs::exists(one.state_file()).unwrap(), !without);
    }
}

// REQ-STORE-007. A ref of somebody else leads to something the register does not keep.
// With no purge pending this is no reason for another prune.
// model: Store.OneRepairIsEnough
// model: Store.RepairOfAnOrderedStoreWritesNothing
#[test]
fn a_ref_of_others_does_not_keep_repair_from_its_end() {
    for program in gits() {
        let two = Two::sharing("all", program);
        let one = &two.a;
        let store = one.store();
        let id = crate::plant::object(&store, "blob", b"not a session");
        let mine = "refs/by-hand/safe";
        crate::plant::point(&store, mine, &id);
        finish(&two, one);
        let mut machine = two.without_locks(one);
        let ran = run_on(&ALONE, &mut machine);
        assert_eq!(ran.status, 0, "{ran:?}");
        assert!(
            !machine.git.iter().any(|s| s.contains(" gc ")),
            "{:?}",
            machine.git
        );
        assert_eq!(git(&store, &["cat-file", "blob", mine]), "not a session");
    }
}

// REQ-PRIV-002. The new snapshot and its tombstones can be kept before the
// repair. Its predecessor need not be gone until then.
// model: Store.FinishedHereIsGone
#[test]
fn a_scrub_without_locks_keeps_the_replacement_and_waits_for_the_word() {
    let one = Fixture::with_store("sha1");
    one.did(SESSION, MARKER, 1, "HEAD");
    one.configure("register.redact.literal", MARKER);
    let mut machine = Disturbed::new(&one.code);
    machine.without_locks = true;
    let ran = run_on(&["scrub", SESSION], &mut machine);
    assert_eq!(ran.status, 2, "{ran:?}");
    assert!(ran.err.contains(NEXT) || ran.out.contains(NEXT), "{ran:?}");
    assert!(!machine.git.iter().any(|cmd| cmd.contains(" gc ")));
    assert!(one.is_open_here() && one.holds(MARKER));
    let ran = run_on(&ALONE, &mut machine);
    assert_eq!(ran.status, 0, "{ran:?}");
    one.is_rid();
    assert!(
        one.ok(&["transcript", SESSION])
            .contains("[REDACTED:literal]")
    );
}
