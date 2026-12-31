//! What can run beside the end of a removal, and what starts just afterwards.

use std::cell::Cell;
use std::rc::Rc;

use super::super::left::without_index;
use super::*;
use crate::disturbed::Fault;
use crate::drain::name;
use crate::import::EXAMPLE;

/// A command in a second process during a removal.
fn beside(code: &str, args: &[&str]) -> Ran {
    let mut machine = Disturbed::new(code);
    machine.without_locks = true;
    machine.drains = args == ["drain"];
    run_on(args, &mut machine)
}

// REQ-STORE-007, REQ-PRIV-002. A repair's lock must be there during the prune and gone afterwards.
// A writer that cannot get through neither publishes a ref nor leaves a new object.
// model: Store.RefsNameWhatIsThere
#[test]
fn a_writer_beside_the_end_of_a_removal_loses_nothing() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let one = &two.a;
        stays_open(&two, one, &["purge", SESSION]);
        one.put(EXAMPLE);
        one.committed("another commit");
        two.b.did("codex:88", "this comes later", 7, "HEAD");
        two.sync(&two.b, &[], 0);
        let code = one.code.clone();
        let transcript = one.transcript();
        let store = one.store();
        let mut machine = two.without_locks(one);
        let reached = Rc::new(Cell::new(false));
        let once = Rc::clone(&reached);
        machine.before_git = Some(Box::new(move |args| {
            if !args.contains(&"--prune=now") || once.replace(true) {
                return;
            }
            assert!(fs::exists(format!("{store}/refs/register/ledger.lock")).unwrap());
            let objects = || {
                git(
                    &store,
                    &["cat-file", "--batch-all-objects", "--batch-check"],
                )
            };
            let before = objects();
            for command in [
                &["import", transcript.as_str()][..],
                &["link", "HEAD", "codex:7"],
                &["sync"],
                &["fetch"],
            ] {
                let ran = beside(&code, command);
                assert_eq!(ran.status, 2, "{command:?} {ran:?}");
                let said = format!("{}{}", ran.err, ran.out);
                assert!(said.contains(NEXT), "{command:?} {said}");
                assert_eq!(objects(), before, "{command:?}");
            }
        }));
        let ran = run_on(&ALONE, &mut machine);
        assert!(reached.get(), "{ran:?}");
        assert_eq!(ran.status, 0, "{ran:?}");
        drop(machine);
        for args in [
            &["import", one.transcript().as_str()][..],
            &["sync"],
            &["link", "HEAD", "codex:7"],
        ] {
            let ran = beside(&one.code, args);
            assert_eq!(ran.status, 0, "{args:?} {ran:?}");
        }
        assert_eq!(one.transcripts(), [EXAMPLE]);
        git(one.store(), &["fsck", "--connectivity-only"]);
    }
}

// REQ-STORE-007. A garbage collector that is on another machine may still be running.
// The only request to Git that writes is the probe. It respects gc.pid and leaves the broken pack alone.
// model: Store.NoTwoGcAtOnce
// model: Store.GcPidIsLeftToGit
#[test]
fn nothing_is_removed_beside_a_gc_that_outlived_its_command() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let one = &two.a;
        let odd = without_index(one);
        let file = format!("{}/gc.pid", one.store());
        crate::write(&file, b"1 another-machine");
        let before = crate::everything(&one.store());
        let mut machine = two.without_locks(one);
        let ran = run_on(&ALONE, &mut machine);
        assert_eq!(ran.status, 2, "{ran:?}");
        let calls: Vec<_> = machine
            .git
            .iter()
            .filter(|cmd| cmd.contains(" gc "))
            .collect();
        assert_eq!(calls.len(), 1, "{calls:?}");
        assert!(
            calls[0].contains("gc.packRefs=false") && calls[0].contains("gc.pruneExpire=never"),
            "{calls:?}"
        );
        assert_eq!(
            crate::everything(&one.store()),
            before,
            "the probe changed the store"
        );
        assert!(fs::exists(&odd).unwrap());
        // An earlier collector that has ended. Only Git can decide it is safe to retire its file.
        fs::File::open(&file)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        finish(&two, one);
        assert!(!fs::exists(&file).unwrap());
    }
}

// REQ-STORE-007. With Git's lock gone the rest of repair must no longer use the person's word.
// model: Store.OnlyLeftoversAreRemoved
#[test]
fn the_word_ends_with_the_lock_file() {
    let two = Two::with_session("all", gits()[0].clone());
    let one = &two.a;
    stays_open(&two, one, &["purge", SESSION]);
    let lock = format!("{}/refs/register/ledger.lock", one.store());
    let temporary = format!("{}/objects/pack/tmp_pack_new", one.store());
    let path = temporary.clone();
    let store = one.store();
    let mut machine = two.without_locks(one);
    let now = machine.now;
    let name = format!("refs/register/tmp/{now}-2-3/ledger");
    let live = name.clone();
    let (mut was, mut written) = (false, false);
    machine.before_each = Some(Box::new(move || {
        if fs::exists(&lock).unwrap() {
            was = true
        } else if was && !written {
            crate::write(&path, b"PACK");
            fs::File::open(&path)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_nanos(now))
                .unwrap();
            git(&store, &["update-ref", &live, "refs/register/ledger"]);
            written = true;
        }
    }));
    let ran = run_on(&ALONE, &mut machine);
    assert!(fs::exists(&temporary).unwrap(), "{ran:?}");
    assert_eq!(fs::read(&temporary).unwrap(), b"PACK");
    assert!(one.refs().contains(&name), "{ran:?}");
}

// REQ-STORE-007, REQ-CAPTURE-009. A hook's drain began before the repair. It can finish in the wait.
// model: Store.OnlyLeftoversAreRemoved
// model: Announce.WhoGivesWayTouchesNothing
#[test]
fn the_word_waits_for_a_drain_that_began_before() {
    let two = Two::sharing("all", gits()[0].clone());
    let one = &two.a;
    let mut repair = two.without_locks(one);
    let drains = format!("{}/state/drains", one.register());
    let directory = format!("{drains}/earlier");
    fs::create_dir_all(&directory).unwrap();
    fs::File::open(&directory)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_nanos(repair.now))
        .unwrap();
    let unfinished = format!("{}/objects/pack/tmp_pack_earlier", one.store());
    crate::write(&unfinished, b"PACK");
    let mut continued = false;
    repair.instead_of_pause = Some(Box::new(move || {
        if std::mem::replace(&mut continued, true) {
            return;
        }
        assert_eq!(fs::read_dir(&drains).unwrap().count(), 2);
        assert!(fs::exists(&unfinished).unwrap());
        fs::remove_file(&unfinished).unwrap();
        fs::remove_dir(&directory).unwrap();
    }));
    let ran = run_on(&ALONE, &mut repair);
    assert_eq!(ran.status, 0, "{ran:?}");
    assert_eq!(repair.pauses, 1);
}

// REQ-STORE-007, REQ-PRIV-002. The quiet store after a kill, and an older command moving an event
// after the removal's first look, are both fixed by one more repair with the person's word.
// model: Announce.FinishedHereIsGoneHere
// model: Announce.ARemovalIsFinished
#[test]
fn a_removal_that_was_ended_left_no_file_of_the_session() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &session, &transcript);
    fixture.drain();
    let saved = fixture.dir.at("before");
    crate::copy(&fixture.register(), &saved);
    let event_path = format!("{}/events/failed/{}", fixture.register(), name(2));
    let mut seed = 37u64;
    let many = std::env::var("GITREGISTER_TESTS").is_ok_and(|v| v == "whole");
    for n in 0..if many { 100 } else { 8 } {
        crate::copy(&saved, &fixture.register());
        fixture.stop(2, &session, &transcript);
        fs::create_dir_all(format!("{}/events/failed", fixture.register())).unwrap();
        fs::rename(
            format!("{}/events/{}", fixture.register(), name(2)),
            &event_path,
        )
        .unwrap();
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let action = ["repair", "drain", "fetch", "sync"][n % 4];
        let code = fixture.code.clone();
        let mut purge = Disturbed::new(&code);
        purge.without_locks = true;
        purge.before_call = Some((
            1 + ((seed >> 10) % 100) as usize,
            Box::new(move || {
                let mut crossing = Disturbed::new(&code);
                crossing.without_locks = true;
                crossing.drains = matches!(action, "drain" | "repair");
                if seed & 1 == 0 {
                    crossing.now += 3_660_000_000_000;
                }
                if seed & 2 != 0 {
                    crossing.at_write = Some((1 + (seed % 4) as usize, Fault::EndsAfter));
                }
                let _ = run_on(&[action], &mut crossing);
            }),
        ));
        let ran = run_on(&["purge", session.as_str()], &mut purge);
        assert_eq!(ran.status, 2, "seed {seed}: {ran:?}");
        let mut repair = Disturbed::new(&fixture.code);
        repair.without_locks = true;
        repair.drains = true;
        let ran = run_on(&ALONE, &mut repair);
        assert_eq!(ran.status, 0, "seed {seed}: {ran:?}");
        assert!(fixture.queued().is_empty() && !fs::exists(&event_path).unwrap());
        assert!(fixture.names("state/purging").is_empty());
        for directory in ["state/captured", "state/sessions", "state/facts"] {
            assert!(
                fixture.names(directory).is_empty(),
                "seed {seed}: {directory}"
            );
        }
    }
}

// REQ-PRIV-002. The rename is late enough for a purge to take over the announcement.
// model: Announce.FinishedHereIsGoneHere
#[test]
fn an_event_that_repair_moves_back_does_not_outlive_a_purge() {
    let one = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let transcript = one.place("p/s.jsonl", CLAUDE);
    one.stop(1, &session, &transcript);
    let queue = format!("{}/events", one.register());
    fs::create_dir_all(format!("{queue}/failed")).unwrap();
    let event = one.queued()[0].clone();
    fs::rename(
        format!("{queue}/{event}"),
        format!("{queue}/failed/{event}"),
    )
    .unwrap();
    let note = one.note(session.as_str());
    let code = one.code.clone();
    let held = Rc::new(Cell::new(false));
    let first = Rc::clone(&held);
    let mut machine = Disturbed::new(&code);
    machine.without_locks = true;
    machine.drains = true;
    machine.before_rename = Some(Box::new(move |from| {
        if from.contains("/events/failed/") && !first.replace(true) {
            let mut purge = Disturbed::new(&code);
            purge.without_locks = true;
            purge.now += 3_660_000_000_000;
            let ran = run_on(&["purge", session.as_str()], &mut purge);
            assert_eq!(ran.status, 2, "{ran:?}");
            assert!(
                ran.err.contains("repair --nothing-running")
                    || ran.out.contains("repair --nothing-running"),
                "{ran:?}"
            );
        }
    }));
    let _ = run_on(&["repair"], &mut machine);
    assert!(held.get());
    let bytes = fs::read(note).unwrap();
    assert!(matches!(Purging::parse(&bytes),Ok(Parsed::Known(ref note)) if note.is_open_here()));
    machine.before_rename = None;
    machine.drains = false;
    let ran = run_on(&ALONE, &mut machine);
    assert_eq!(ran.status, 0, "{ran:?}");
    assert!(one.queued().is_empty());
}

// REQ-STORE-007, D35. A stale ref lock can stop every writer. Both readers must point to it.
#[test]
fn status_and_doctor_name_the_lock_that_stops_a_writer() {
    let one = Fixture::with_store("sha1");
    let lock = "refs/register/ledger.lock";
    crate::write(&format!("{}/{lock}", one.store()), b"");
    for command in ["doctor", "status"] {
        let mut machine = Disturbed::new(&one.code);
        machine.runs = true;
        machine.without_locks = true;
        let ran = run_on(&[command], &mut machine);
        assert!(
            ran.out.contains(lock) || ran.err.contains(lock),
            "{command}: {ran:?}"
        );
        assert!(!ran.out.contains("two commands at once are safe"));
        if command == "doctor" {
            assert_eq!(ran.status, 2);
        }
    }
}

// REQ-STORE-007. A writer can find its object from a killed import and decline to write it.
// Replay the same repair, inserting each complete writer at the host calls where it changes the store.
// model: Store.RefsNameWhatIsThere
#[test]
fn a_writer_can_begin_at_each_change_of_the_last_repair() {
    let whole = std::env::var("GITREGISTER_TESTS").is_ok_and(|v| v == "whole");
    for program in gits() {
        let two = Rc::new(Two::sharing("all", program));
        let one = &two.a;
        one.did("codex:7", "a session to link", 1, "HEAD");
        one.did(SESSION, MARKER, 1, "HEAD");
        two.b.did("codex:9", "a transcript to fetch", 1, "HEAD");
        two.sync(&two.b, &[], 0);
        assert_eq!(two.run(one, &["fetch"]).status, 0);
        stays_open(&two, one, &["purge", SESSION]);
        two.b.did("codex:88", "a ledger to fetch", 2, "HEAD");
        two.sync(&two.b, &[], 0);
        one.committed("another commit");
        one.put(EXAMPLE);
        let transcript = one.transcript();
        let mut killed = two.without_locks(one);
        killed.refuses = Some("update-ref");
        assert_eq!(one.import_with(&mut killed).status, 2);
        assert!(killed.git.iter().any(|git| git.contains("fast-import")));
        drop(killed);
        let agent = one.place("p/s.jsonl", CLAUDE);
        let saved = one.dir.at("register-before");
        let remote = one.dir.at("remote-before");
        crate::copy(&one.register(), &saved);
        crate::copy(&two.remote, &remote);
        let mut first = two.without_locks(one);
        let ran = run_on(&ALONE, &mut first);
        assert_eq!(ran.status, 0, "{ran:?}");
        let all: std::collections::BTreeSet<_> =
            first.changes.iter().chain(&first.of_git).copied().collect();
        let choices = [
            vec!["import".to_string(), transcript],
            vec!["link".to_string(), "HEAD".into(), "codex:7".into()],
            vec!["sync".to_string()],
            vec!["transcript".to_string(), "codex:9".into(), "--fetch".into()],
            vec!["drain".to_string()],
        ];
        for (turn, at) in all.into_iter().enumerate() {
            for (index, command) in choices.iter().enumerate() {
                if !whole && turn != index {
                    continue;
                }
                crate::copy(&saved, &one.register());
                crate::copy(&remote, &two.remote);
                let mut repair = two.without_locks(one);
                let world = Rc::clone(&two);
                let other = command.clone();
                let file = agent.clone();
                let entered = Rc::new(Cell::new(false));
                let seen = Rc::clone(&entered);
                repair.before_call = Some((
                    at,
                    Box::new(move || {
                        seen.set(true);
                        let one = &world.a;
                        let command: Vec<_> = other.iter().map(String::as_str).collect();
                        if command == ["drain"] {
                            one.stop(1, &claude(CLAUDE_ID), &file);
                        }
                        let mut writer = world.without_locks(one);
                        writer.drains = command == ["drain"];
                        let store = one.store();
                        let locked =
                            fs::exists(format!("{store}/refs/register/ledger.lock")).unwrap();
                        let all = || {
                            git(
                                &store,
                                &["cat-file", "--batch-all-objects", "--batch-check"],
                            )
                        };
                        let before = locked.then(all);
                        let ran = run_on(&command, &mut writer);
                        assert!([0, 2].contains(&ran.status), "{at}: {command:?} {ran:?}");
                        if let Some(before) = before {
                            assert_eq!(all(), before, "{at}: {command:?} {ran:?}");
                        }
                    }),
                ));
                let ran = run_on(&ALONE, &mut repair);
                assert!(entered.get(), "{at}: {ran:?}");
                drop(repair);
                git(one.store(), &["fsck", "--connectivity-only"]);
                if ran.status != 0 {
                    finish(&two, one);
                }
                let command: Vec<_> = command.iter().map(String::as_str).collect();
                let mut retry = two.without_locks(one);
                retry.drains = command == ["drain"];
                let ran = run_on(&command, &mut retry);
                assert_eq!(ran.status, 0, "{at}: {command:?} {ran:?}");
                if command == ["drain"] {
                    assert_eq!(one.stored(&claude(CLAUDE_ID)), [CLAUDE]);
                }
                if command[0] == "import" {
                    assert_eq!(one.transcripts(), [EXAMPLE]);
                }
                git(one.store(), &["fsck", "--connectivity-only"]);
            }
        }
    }
}
