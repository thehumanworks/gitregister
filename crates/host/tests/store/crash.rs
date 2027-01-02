//! A writer that is interrupted at every point (REQ-STORE-007).

use std::collections::BTreeSet;
use std::fs;
use std::process::Command;

use register_core::hashed::Hashed;
use register_core::ids::CommitId;
use register_core::plan::StorePlan;
use register_host::Leftover::*;
use register_host::{Applied, Host, Layout, Limits, Locked, Store, StoreError};

use crate::apply::leftovers;
use crate::make::{adding, entry, link, redacted, session, snapshot, void};
use crate::watched::{Fault, Watched};
use crate::{Fixture, host, moves, session_head};

/// Session 1 is replaced, 2 is new and 3 goes away, and two records are added.
fn plan<'a>(
    base: Option<CommitId>,
    old: [Option<CommitId>; 3],
    texts: &'a [Hashed; 2],
) -> StorePlan<'a> {
    let [one, two, three] = [1, 2, 3].map(session);
    let new = snapshot(&one, 5, &texts[0]);
    let mut plan = adding(
        base,
        vec![entry(&new.manifest), link(7, 1, 0), void(1, 1, 0)],
    );
    let [old_one, old_two, old_three] = old;
    plan.replace_session(&one, old_one, vec![new]).unwrap();
    plan.replace_session(&two, old_two, vec![snapshot(&two, 6, &texts[1])])
        .unwrap();
    if let Some(old) = old_three {
        plan.delete_session(&three, old).unwrap();
    }
    plan
}

/// Reads the store and plans, like a command that is started anew.
fn plan_again<'a>(host: &mut impl Host, layout: &Layout, texts: &'a [Hashed; 2]) -> StorePlan<'a> {
    let base = Store::new(host, layout, Limits::default())
        .ledger_head()
        .unwrap();
    let old = [1, 2, 3].map(|number| session_head(host, layout, &session(number)));
    plan(base, old, texts)
}

fn run(program: &str, args: &[&str]) {
    assert!(
        Command::new(program)
            .envs([crate::support::ceiling()])
            .args(args)
            .status()
            .unwrap()
            .success()
    );
}

/// The refs that somebody reads.
fn real_refs(fixture: &Fixture) -> String {
    let refs = fixture.refs();
    let lines = refs
        .lines()
        .filter(|line| !line.starts_with("refs/register/tmp/"));
    lines.map(|line| format!("{line}\n")).collect()
}

/// What the writer finds.
#[derive(Clone, Copy, PartialEq)]
enum Start {
    Clean,
    /// What another writer left that ended after it had made its objects, and what Git leaves when it is killed.
    WithLeftovers,
}

/// Interrupts a writer at each of its calls in each way, and lets a new one follow. `calls` is how many there are. With
/// [`Locked::Unsupported`] there are no locks, and what the writer leaves stays until it is old.
fn interrupt_everywhere(format: &str, start: Start, lock: Locked, calls: usize) {
    let mut fixture = Fixture::new(format);
    let texts = [redacted("new text\n"), redacted("other text\n")];
    let old_text = redacted("old text\n");
    let mut before = adding(None, vec![link(1, 1, 0)]);
    for number in [1, 3] {
        let of = session(number);
        before
            .replace_session(&of, None, vec![snapshot(&of, 1, &old_text)])
            .unwrap();
    }
    moves(fixture.apply(&before));
    // With all objects in one pack there are few directories to look through.
    fixture.git(&["repack", "-a", "-d", "-q"]);
    let refs_before = real_refs(&fixture);
    let (layout, code) = (fixture.layout.clone(), fixture.code.clone());
    let store = layout.store();
    let first_plan = plan_again(&mut fixture.host, &layout, &texts);
    let apply = |fault, plan: &StorePlan<'_>| {
        let mut watched = Watched::new(host(&code));
        watched.fault = fault;
        let applied = watched.apply(&layout, plan, lock);
        (applied, watched)
    };
    if start == Start::WithLeftovers {
        // It ends after the call that makes the objects. No call before that one changes anything.
        let mut at = 0;
        while !fixture.refs().contains("refs/register/tmp/") {
            at += 1;
            let (ended, _) = apply(Some((at, Fault::EndsAfter)), &first_plan);
            assert!(ended.is_err());
        }
        assert_eq!(fixture.refs().matches("refs/register/tmp/").count(), 3);
        fixture.git(&["repack", "-a", "-d", "-q"]);
        fs::create_dir_all(format!("{store}/objects/ab")).unwrap();
        for name in [
            "fast_import_crash_7",
            "objects/pack/tmp_pack_x",
            "objects/pack/pack-x.keep",
            "objects/ab/tmp_obj_x",
            "refs/register/ledger.lock",
            "packed-refs.lock",
            "packed-refs.new",
        ] {
            fs::write(format!("{store}/{name}"), "fast-import").unwrap();
        }
    }
    let saved = fixture.dir.path().join("saved");
    let saved = saved.to_str().unwrap();
    run("cp", &["-R", &store, saved]);
    // The draft markers live beside the store. No trial may inherit them from another.
    let drafts = format!("{}/state/drafts", layout.register());
    let restore = || {
        run("rm", &["-rf", &store, &drafts]);
        run("cp", &["-R", saved, &store]);
    };

    // Without an interruption.
    let (undisturbed, watched) = apply(None, &first_plan);
    moves(undisturbed);
    assert_eq!(watched.calls, calls, "{:#?}", watched.log);
    let refs_after = fixture.refs();
    assert_ne!(refs_after, refs_before);

    // D72. The two new sessions have moved but the ledger has not.
    // No new commit is written for session 3. Its deletion is part of the last transaction.
    let third = register_kernel::names::session_ref(session(3).id().as_str()).unwrap();
    let mut between: Vec<_> = refs_before
        .lines()
        .filter(|line| line.starts_with("refs/register/ledger ") || line.starts_with(&third))
        .collect();
    between.extend(
        refs_after
            .lines()
            .filter(|line| line.starts_with("refs/register/sessions/")),
    );
    between.sort();
    let between = between.join("\n") + "\n";

    let mut seen = [false; 3];
    let mut left = BTreeSet::new();
    for (kind, fault) in [Fault::Fails, Fault::EndsWithin, Fault::EndsAfter]
        .into_iter()
        .enumerate()
    {
        for at in 1..=calls {
            // The next writer has the same plan, or reads the store and plans again. While tidying up that makes no
            // difference, so there the two take turns.
            for replans in [false, true] {
                if start == Start::WithLeftovers && replans != ((kind + at) % 2 == 0) {
                    continue;
                }
                let name = format!("{format} {fault:?} at {at}, replans: {replans}");
                restore();
                let (interrupted, watched) = apply(Some((at, fault)), &first_plan);
                assert!(watched.calls >= at, "{name}: the fault did not come");
                // Every call after the end of the process fails, so only tidying up can fail without an error.
                assert!(interrupted.is_err() || fault == Fault::Fails, "{name}");
                assert_ne!(interrupted, Ok(Applied::Moved), "{name}");
                if let Some(path) = watched.log[at - 1].strip_prefix("write ") {
                    assert!(interrupted.is_err(), "{name}");
                    let written = fs::exists(path).unwrap();
                    assert_eq!(written, fault == Fault::EndsAfter, "{name}");
                }
                // Each call can lose its answer, including that of the first transaction.
                let refs = real_refs(&fixture);
                let step = [&refs_before, &between, &refs_after]
                    .iter()
                    .position(|found| *found == &refs);
                seen[step.unwrap_or_else(|| panic!("{name}: {refs}"))] = true;
                assert!(interrupted.is_err() || refs == refs_after, "{name}");

                let next_plan = match replans {
                    true => plan_again(&mut host(&code), &layout, &texts),
                    false => first_plan.clone(),
                };
                moves(apply(None, &next_plan).0);
                if start == Start::WithLeftovers {
                    for number in [1, 2] {
                        let marker = fixture.store().has_draft_marker(session(number).id());
                        assert_eq!(marker, Ok(true), "{name}");
                    }
                }
                if lock == Locked::Unsupported {
                    // The next one cannot know that what is left is of no use.
                    assert_eq!(real_refs(&fixture), refs_after, "{name}");
                    let mut late = Watched::new(host(&code));
                    late.time = Some(late.inner.now() + 7_200_000_000_000);
                    let mut store = Store::new(&mut late, &layout, Limits::default());
                    let found = store.leftovers(lock).unwrap();
                    let kinds = [
                        TemporaryRef,
                        RefLock,
                        PackedRefsLock,
                        UnfinishedPack,
                        UnfinishedObject,
                        Keep,
                        CrashReport,
                    ];
                    let some = kinds.into_iter().filter(|kind| found.of(*kind) > 0);
                    left.extend(some.map(|kind| (at, kind)));
                    let tidied = store.tidy(lock).unwrap();
                    assert_eq!((tidied.removed, tidied.problem), (found, None), "{name}");
                }
                assert_eq!(fixture.refs(), refs_after, "{name}");
                assert_eq!(leftovers(&fixture), [""; 0], "{name}");
            }
            fixture.git(&["fsck", "--strict"]);
        }
    }
    assert_eq!(seen, [true; 3]);
    // The eleventh call makes the objects under temporary refs, and these are there until the 14th, the ledger transaction, is
    // done. The report is that of a `fast-import` whose input breaks off.
    let expected: &[_] = match lock {
        Locked::Unsupported => &[
            (11, TemporaryRef),
            (11, CrashReport),
            (12, TemporaryRef),
            (13, TemporaryRef),
            (14, TemporaryRef),
        ],
        _ => &[],
    };
    assert_eq!(left, expected.iter().copied().collect());
}

// REQ-STORE-007: eight listings for tidying up (the store, the register's refs, those of sessions and two directories in
// it, the packs, the objects, the runs that wait for a signature), and six commands: reading the refs, looking for the records, making the objects, checking
// the new ledger, moving the session refs, moving the ledger.
#[test]
fn an_interruption_at_any_call_loses_nothing_and_repeats_nothing() {
    interrupt_everywhere("sha1", Start::Clean, Locked::Held, 14);
}

// REQ-STORE-007
#[test]
fn an_interruption_at_any_call_loses_nothing_in_a_sha256_repository() {
    interrupt_everywhere("sha256", Start::Clean, Locked::Held, 14);
}

// REQ-STORE-007: also while what an earlier interruption left is taken away. Beside the calls above that takes three more
// listings, reading one `.keep` file, removing seven files, syncing two session draft markers (D112),
// deleting the refs and removing their directory.
// model: Draft.EvidenceSurvives
#[test]
fn an_interruption_while_tidying_up_loses_nothing() {
    interrupt_everywhere("sha1", Start::WithLeftovers, Locked::Held, 29);
}

// REQ-STORE-007, DECISIONS D35: without locks the next writer works as well, on what the killed one left.
#[test]
fn without_locks_an_interruption_at_any_call_loses_nothing() {
    interrupt_everywhere("sha1", Start::Clean, Locked::Unsupported, 14);
}

// REQ-STORE-007, DECISIONS D35: without locks, and with the locks of a killed Git in the way. Wherever a writer ends, it
// has not removed one of them, however old they are, and has moved nothing. The next one fails with the reason.
#[test]
fn without_locks_no_interrupted_writer_removes_a_lock_of_git() {
    let mut fixture = Fixture::new("sha1");
    moves(fixture.apply(&adding(None, vec![link(1, 1, 0)])));
    let store = fixture.layout.store();
    let locks = [
        "refs/register/ledger.lock",
        "packed-refs.lock",
        "packed-refs.new",
    ];
    let locks = locks.map(|name| format!("{store}/{name}"));
    for lock in &locks {
        fs::write(lock, "of somebody").unwrap();
    }
    let plan = adding(fixture.head(), vec![link(2, 1, 0)]);
    let refs = real_refs(&fixture);
    let time = fixture.host.now() + 1000 * 3_600_000_000_000;
    let write = |fault| {
        let mut watched = Watched::new(host(&fixture.code));
        (watched.fault, watched.time) = (fault, Some(time));
        let applied = watched.apply(&fixture.layout, &plan, Locked::Unsupported);
        for lock in &locks {
            assert_eq!(fs::read(lock).unwrap(), b"of somebody", "{fault:?}");
        }
        assert_eq!(real_refs(&fixture), refs, "{fault:?}");
        (applied, watched.calls)
    };
    let in_the_way = Err(StoreError::LockedByGit {
        path: locks[0].clone(),
    });
    let (applied, calls) = write(None);
    assert_eq!(applied, in_the_way);
    for at in 1..=calls {
        // Each call in one of the ways: Git waits a second for a lock.
        let ways = [Fault::Fails, Fault::EndsWithin, Fault::EndsAfter];
        assert!(write(Some((at, ways[at % 3]))).0.is_err(), "{at}");
    }
    assert_eq!(write(None).0, in_the_way);

    let tidied = fixture.store().tidy_undisturbed().unwrap();
    assert_eq!(tidied.problem, None);
    moves(fixture.store().apply(&plan, Locked::Unsupported));
    assert_eq!(leftovers(&fixture), [""; 0]);
}
