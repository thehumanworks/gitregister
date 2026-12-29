//! A Git that the person starts while gitregister is at work in the store (D72, D76, D80, D102).

use std::path::Path;
use std::process::Command;

use super::*;
use crate::support::plain_env;

const SETTINGS: [(&str, &str); 6] = [
    ("gc.pruneExpire", "never"),
    ("gc.packRefs", "false"),
    ("repack.packKeptObjects", "true"),
    ("gc.bigPackThreshold", "0"),
    ("gc.auto", "0"),
    ("maintenance.strategy", "gc"),
];

fn person(program: &Path, fixture: &Fixture) -> Command {
    let mut git = Command::new(program);
    let home = fixture.dir.at("person");
    fs::create_dir_all(&home).unwrap();
    git.env_clear()
        .envs(plain_env(Path::new(&home)))
        .current_dir(fixture.store());
    git
}

fn keys(program: &Path, fixture: &Fixture) {
    let listed = person(program, fixture)
        .args(["config", "--file", "config", "--list"])
        .output()
        .unwrap();
    assert!(listed.status.success());
    let listing = String::from_utf8(listed.stdout).unwrap();
    for (key, value) in SETTINGS {
        let key = format!("{}=", key.to_ascii_lowercase());
        let last = listing
            .lines()
            .filter_map(|line| line.strip_prefix(&key))
            .next_back();
        assert_eq!(last, Some(value), "{key}, {program:?}, {listing}");
    }
}

// REQ-STORE-007, REQ-INST-006. Every key, the third-party lines and the no-write case.
// model: Store.RepairOfAnOrderedStoreWritesNothing, Store.NoLeftoverStays
#[test]
fn a_store_that_lacks_one_key_gets_it() {
    for program in gits() {
        let fixture = Fixture::with_store("sha1");
        keys(&program, &fixture);
        let config = format!("{}/config", fixture.store());
        let counted = Counted::new(&fixture, &program);
        for (i, (key, _)) in SETTINGS.into_iter().enumerate() {
            let marker = format!("# outside {i}\n[unrelated]\n\tkey = \"line {i}\"\n");
            let before = fs::read_to_string(&config).unwrap();
            write(&config, format!("{before}{marker}").as_bytes());
            git(&fixture.store(), &["config", "--unset-all", key]);
            let action = if i % 2 == 0 {
                &["init", "--no-agents"][..]
            } else {
                &["repair"]
            };
            let ran = run_on(action, counted.host());
            assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
            keys(&program, &fixture);
            assert!(
                fs::read_to_string(&config)
                    .unwrap()
                    .contains(&format!("# outside {i}"))
            );
            assert_eq!(
                git(&fixture.store(), &["config", "unrelated.key"]).trim(),
                format!("line {i}")
            );
            let before = fs::metadata(&config).unwrap().modified().unwrap();
            let ran = run_on(&["repair"], counted.host());
            assert_eq!(ran.out, NOTHING);
            assert_eq!(fs::metadata(&config).unwrap().modified().unwrap(), before);
        }
    }
}

// REQ-STORE-007, D72 rule 4. Git cannot hold and later discard the ledger's loose ref.
// model: Store.OnlyLeftoversAreRemoved, Store.TheLedgerOnlyMovesForwards
#[test]
fn a_persons_maintenance_packs_no_refs() {
    for program in gits() {
        for action in [&["maintenance", "run"][..], &["gc", "--quiet"]] {
            let planted = Planted::new("sha1");
            let run = person(&program, &planted.fixture)
                .args(action)
                .output()
                .unwrap();
            assert!(
                run.status.success(),
                "{program:?} {action:?}: {}",
                String::from_utf8_lossy(&run.stderr)
            );
            let loose = format!("{}/{LEDGER_REF}", planted.store);
            assert_eq!(
                fs::read_to_string(loose).unwrap().trim(),
                planted.head.as_str()
            );
        }
    }
}

// REQ-STORE-007, D102. An object that is needed lies whole and loose beside a damaged copy in a pack.
// model: Store.WhatIsNeededIsNeverDeleted
#[test]
fn a_persons_git_keeps_the_last_whole_copy() {
    for program in gits() {
        for case in [
            "plain",
            "kept",
            "large",
            "auto",
            "maintenance",
            "automatic",
            "fetch",
        ] {
            for protected in [true, false] {
                // With the older Git, maintenance run is already just a gc.
                if case == "maintenance" && program != gits()[0] && !protected {
                    continue;
                }
                let second = if case == "kept" {
                    Second::Kept
                } else {
                    Second::Pack
                };
                let twice = Twice::new(Planted::new("sha256"), second);
                let fixture = &twice.planted.fixture;
                let object = twice
                    .objects
                    .iter()
                    .position(|(id, _)| id == twice.planted.head.as_str())
                    .unwrap();
                twice.harm_in_pack(object);
                // A real person's Git. Its own maintenance is enabled, and its own configuration
                // is allowed to set thresholds that the store must override.
                let mut command = person(&program, fixture);
                let config = format!("{}/.gitconfig", fixture.dir.at("person"));
                let threshold = if case == "large" { 1 } else { 0 };
                write(
                    &config,
                    format!(
                        "[gc]\n\tbigPackThreshold = {threshold}\n\tauto = 1\n\tautoDetach = false\n"
                    )
                    .as_bytes(),
                );
                if matches!(case, "auto" | "automatic" | "fetch") {
                    // The auto heuristic samples this fanout. The names need not be reached.
                    for n in 0..4 {
                        let text = format!("sample {n}");
                        for i in 0.. {
                            let blob = format!("{text} {i}");
                            let bytes = format!("blob {}\0{blob}", blob.len());
                            let id = register_kernel::sha256::hex_digest(bytes.as_bytes());
                            if id.starts_with("17") {
                                plant::object(&fixture.store(), "blob", blob.as_bytes());
                                break;
                            }
                        }
                    }
                }
                let loose =
                    plant::object(&fixture.store(), "blob", b"left by an interrupted import");
                let old = SystemTime::now() - Duration::from_secs(31 * 86400);
                fs::File::open(file_of(&fixture.store(), &loose))
                    .unwrap()
                    .set_modified(old)
                    .unwrap();
                if !protected {
                    let removed = match case {
                        "plain" => "gc.pruneExpire",
                        "kept" => "repack.packKeptObjects",
                        "large" => "gc.bigPackThreshold",
                        "maintenance" => "maintenance.strategy",
                        _ => "gc.auto",
                    };
                    git(&fixture.store(), &["config", "--unset-all", removed]);
                }
                let how: &[&str] = match case {
                    "auto" => &["gc", "--auto"],
                    "maintenance" => &["maintenance", "run"],
                    "automatic" => &["maintenance", "run", "--auto"],
                    "fetch" => &["fetch", &fixture.code, "HEAD"],
                    _ => &["gc", "--quiet"],
                };
                // Git may refuse a pack it reads. Whichever its exit status, it must leave a whole copy.
                let run = command.args(how).output().unwrap();
                assert!(run.status.code().is_some(), "{program:?}, {case}");
                let whole = twice.has_whole(object);
                let still = person(&program, fixture)
                    .args(["cat-file", "-e", &loose])
                    .output()
                    .unwrap();
                // A plain gc needs pruneExpire for objects it did not see reached yet,
                // even when it could heal the damaged copy of what it did see.
                assert_eq!(
                    whole && still.status.success(),
                    protected,
                    "{program:?}, {case}, protected {protected}, {}",
                    String::from_utf8_lossy(&run.stderr)
                );
                if case != "plain" {
                    assert_eq!(whole, protected, "{case}, {program:?}");
                }
            }
        }
    }
}

// REQ-INST-006, REQ-STORE-007. A killed config writer cannot hold up the upgrade.
// model: Store.OnlyLeftoversAreRemoved, Store.NoLeftoverStays
#[test]
fn a_config_lock_waits_for_nothing_running() {
    let fixture = Fixture::with_store("sha1");
    let lock = format!("{}/config.lock", fixture.store());
    write(&lock, b"neither used nor removed");
    git(&fixture.store(), &["config", "--file", "config", "--list"]);
    let doctor = fixture.run(&["doctor"]);
    assert!(
        doctor.out.contains("config.lock") && doctor.out.contains("repair --nothing-running"),
        "{}",
        doctor.out
    );
    assert_eq!(fixture.run(&["repair"]).status, 2);
    assert_eq!(fs::read(&lock).unwrap(), b"neither used nor removed");
    repairs(&fixture, &["repair", "--nothing-running"]);
    assert!(!fs::exists(&lock).unwrap());
}

// REQ-INST-006, D85 and D94. Wait for a young announcement, then take it away on the person's word.
// model: Store.NoLeftoverStays, Store.QueuedIsNeverLost
#[test]
fn a_killed_drain_is_not_in_the_way_when_nothing_is_running() {
    let fixture = Fixture::with_store("sha1");
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    move_aside(&fixture, 1);
    let held = format!("{}/state/drains/{}", fixture.register(), name(2));
    fs::create_dir_all(&held).unwrap();
    let mut machine = Disturbed::new(&fixture.code);
    machine.now = register_host::Host::now(&crate::real(&fixture.code));
    machine.drains = true;
    machine.without_locks = true;
    let ran = run_on(&["repair", "--nothing-running"], &mut machine);
    assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
    assert!(machine.pauses > 0);
    assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
    assert!(fixture.queued().is_empty() && fixture.names("state/drains").is_empty());
}

// REQ-INST-006, REQ-STORE-007. A writer is killed before repair's own drain and before the final hold.
// model: Store.RepairSaysInOrderOnlyWhenItIs, Store.QueuedIsNeverLost
#[test]
fn a_writer_that_dies_while_repair_waits_is_not_passed_over() {
    for killed in [2, 3] {
        let fixture = Fixture::with_store("sha1");
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        fixture.stop(1, &claude(CLAUDE_ID), &transcript);
        move_aside(&fixture, 1);
        let file = format!("{}/objects/tmp_obj_died", fixture.store());
        let there = file.clone();
        let mut machine = Disturbed::new(&fixture.code);
        machine.drains = true;
        let mut asks = 0;
        machine.before_lock = Some(Box::new(move || {
            asks += 1;
            if asks == killed {
                write(&there, b"unfinished");
            }
        }));
        let ran = run_on(&["repair"], &mut machine);
        assert!(machine.locked >= killed);
        assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
        assert!(!fs::exists(file).unwrap(), "{}", ran.out);
        assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
        assert_eq!(fixture.run(&["repair"]).out, NOTHING);
    }
}

// REQ-STORE-007. A stand-in stops a gc where each of the four D72 traces needs it.
// The resumed gc deletes only what it listed. The checks use Git's object reader.
// model: Store.RefsNameWhatIsThere, Store.ReportedIsThere, Store.TheLedgerOnlyMovesForwards
// model: Store.TheStateSaysNoMoreThanTheStore, Store.QueuedIsNeverLost, Store.OnlyLeftoversAreRemoved
#[test]
fn a_gc_of_a_person_beside_writers_loses_nothing() {
    for program in gits() {
        // Between the two renames. A repair cannot replace the index or delete the pack.
        let twice = Twice::new(Planted::new("sha1"), Second::PackWithoutIndex);
        let fixture = &twice.planted.fixture;
        let pid = format!("{}/gc.pid", fixture.store());
        write(&pid, b"1 other-machine");
        let first = run_on(&["repair"], Counted::new(fixture, &program).host());
        assert_eq!(first.status, 2);
        assert!(
            first.out.contains("gc.pid") && first.out.contains("no index"),
            "{}",
            first.out
        );
        assert!(fs::exists(format!("{}.pack", twice.pack)).unwrap());
        assert!(!fs::exists(format!("{}.idx", twice.pack)).unwrap());
        fs::rename(fixture.dir.at(".idx"), format!("{}.idx", twice.pack)).unwrap();
        // The old copies were the loose objects when the new pack was listed.
        for i in 0..twice.objects.len() {
            fs::remove_file(twice.single(i)).unwrap();
        }
        assert_eq!(twice.planted.verify().status, 0);
        // Before the old pack is deleted. A second gc must not drop the new pack.
        let draft = plant::commit_at(
            &fixture.store(),
            3,
            "records\n",
            Some(&twice.planted.head),
            &twice.planted.files,
        );
        plant::point(
            &fixture.store(),
            "refs/register/tmp/1766430000000000000-2-3/ledger",
            draft.as_str(),
        );
        let bytes = git(&fixture.store(), &["rev-list", "--all", "--objects"]);
        let names: String = bytes
            .lines()
            .map(|l| format!("{}\n", l.split_whitespace().next().unwrap()))
            .collect();
        let start = format!("{}/objects/pack/pack", fixture.store());
        let new = git_with(
            &fixture.store(),
            &["pack-objects", "-q", &start],
            names.as_bytes(),
        );
        let new = format!("{start}-{}", new.trim());
        assert_ne!(twice.pack, new);
        let repair = run_on(&["repair"], Counted::new(fixture, &program).host());
        assert_eq!(repair.status, 2, "{}", repair.out);
        assert_eq!(fs::read(&pid).unwrap(), b"1 other-machine");
        assert!(fs::exists(format!("{new}.pack")).unwrap());
        for end in ["idx", "pack"] {
            fs::remove_file(format!("{}.{end}", twice.pack)).unwrap();
        }
        fs::remove_file(pid).unwrap();
        assert_eq!(twice.planted.verify().status, 0);

        // The import found a blob that the gc had not seen reached. After the default
        // expiry a gc that was allowed to prune would delete it before it was named.
        let store = fixture.store();
        let id = plant::object(&store, "blob", b"left by an earlier writer");
        let path = file_of(&store, id.as_str());
        let old = SystemTime::now() - Duration::from_secs(31 * 86400);
        fs::File::open(&path).unwrap().set_modified(old).unwrap();
        let kept = person(&program, fixture)
            .args(["gc", "--quiet"])
            .output()
            .unwrap();
        assert!(
            kept.status.success(),
            "{}",
            String::from_utf8_lossy(&kept.stderr)
        );
        assert_eq!(
            git(&store, &["cat-file", "blob", id.as_str()]),
            "left by an earlier writer"
        );

        // D72 rule 4. Simulate the ref deletion if packing the refs was enabled.
        let loose = format!("{store}/{LEDGER_REF}");
        let old = git(&store, &["rev-parse", LEDGER_REF]);
        let packed = git(&store, &["config", "gc.packRefs"]).trim() != "false";
        if packed {
            git(&store, &["pack-refs", "--all", "--no-prune"]);
            write(&format!("{loose}.lock"), b"");
        }
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        fixture.stop(1, &claude(CLAUDE_ID), &transcript);
        let done = run_on(&["drain"], Counted::new(fixture, &program).host());
        assert_eq!(done.status, 0);
        if packed {
            fs::remove_file(&loose).unwrap();
        }
        let now = git(&store, &["rev-parse", LEDGER_REF]);
        assert_ne!(now, old);
        git(
            &store,
            &["merge-base", "--is-ancestor", old.trim(), now.trim()],
        );
        assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
        assert!(fixture.queued().is_empty());
        let captured = format!(
            "{}/state/captured/{}",
            fixture.register(),
            claude(CLAUDE_ID).id().as_str()
        );
        assert!(fs::exists(captured).unwrap());
        assert_eq!(twice.planted.verify().status, 0);
    }
}

// REQ-STORE-007, D80: an old Git has listed the packs it will delete. Giving
// one of them an index now would let a writer reuse a copy that is going away.
// model: Store.APackWithoutItsIndexStays, Store.ADrainCanPack, Store.TheLedgerCatchesUp
#[test]
fn a_drain_packs_after_a_killed_gc() {
    for program in gits() {
        for file in [None, Some("gc.pid"), Some(GC_LOCK)] {
            let twice = Twice::new(Planted::new("sha1"), Second::PackWithoutIndex);
            let fixture = &twice.planted.fixture;
            if let Some(file) = file {
                write(&format!("{}/{file}", fixture.store()), b"1 other-machine");
            }
            git(
                &fixture.store(),
                &["config", "--unset-all", "gc.pruneExpire"],
            );
            let transcript = fixture.place("p/s.jsonl", CLAUDE);
            fixture.stop(1, &claude(CLAUDE_ID), &transcript);
            let mut machine = Disturbed::on(Counted::new(fixture, &program).host());
            machine.now = register_host::Host::now(&crate::real(&fixture.code));
            crate::drain::due::due(&mut machine);
            fixture.drain_with(&mut machine);
            keys(&program, fixture);
            let pack = format!("{}.pack", twice.pack);
            let idx = format!("{}.idx", twice.pack);
            if let Some(file) = file {
                assert!(fs::exists(&pack).unwrap());
                assert!(!fs::exists(&idx).unwrap());
                assert!(fixture.log().contains("drain-pack"));
                // The first gc resumes, deleting precisely the pack it listed.
                fs::remove_file(&pack).unwrap();
                fs::remove_file(format!("{}/{file}", fixture.store())).unwrap();
            } else {
                assert!(!fs::exists(&pack).unwrap() || fs::exists(&idx).unwrap());
            }
            assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
            assert!(fixture.queued().is_empty());
            assert_eq!(twice.planted.verify().status, 0);
        }
    }
}

// REQ-INST-006, D76, D85. Both kinds of event, an interrupted capture and
// a stale Git lock are dealt with in one run. The register's lock never goes.
// model: Store.NoLeftoverStays, Store.OneRepairIsEnough
#[test]
fn one_undisturbed_repair_drains_the_queue_and_completes_a_capture() {
    use std::os::unix::fs::MetadataExt;
    for without_locks in [false, true] {
        let mut planted = Planted::new("sha1");
        let half = half_done(&mut planted, 1);
        let fixture = &planted.fixture;
        let lock = format!("{}/lock", fixture.register());
        let file = fs::File::options()
            .create(true)
            .append(true)
            .open(&lock)
            .unwrap();
        let inode = file.metadata().unwrap().ino();
        let held = format!("{}/state/drains/{}", fixture.register(), name(3));
        fs::create_dir_all(&held).unwrap();
        let stale = format!("{}/{LEDGER_REF}.lock", fixture.store());
        write(&stale, b"");
        let transcript = fixture.place("p/s.jsonl", CLAUDE);
        fixture.stop(1, &claude(CLAUDE_ID), &transcript);
        fixture.stop(2, &claude(CLAUDE_ID), &transcript);
        move_aside(fixture, 1);
        let mut machine = Disturbed::new(&fixture.code);
        machine.now = register_host::Host::now(&crate::real(&fixture.code));
        machine.drains = true;
        machine.without_locks = without_locks;
        let ran = run_on(&["repair", "--nothing-running"], &mut machine);
        assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
        assert_eq!(fs::metadata(&lock).unwrap().ino(), inode);
        assert!(!fs::exists(stale).unwrap());
        assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [CLAUDE]);
        assert!(ledger_paths(&planted.store).contains(&half.path().to_string()));
        for directory in ["state/drains", "events/failed"] {
            assert!(fixture.names(directory).is_empty());
        }
        assert!(fixture.queued().is_empty());
        assert_eq!(planted.verify().status, 0);
    }
}

/// D80. A previous packing lost only the index of a pack that was unreachable.
/// The stand-in for a person's gc has listed that pack for deletion.
fn until_the_deletion(draining: bool) {
    use crate::sync::Two;
    for program in gits() {
        for sync in [false, true] {
            let two = Two::sharing("ledger", program.clone());
            let target = &two.b;
            let source = if sync {
                two.a.did("codex:1", "first", 1, "HEAD");
                two.sync(&two.a, &[], 0);
                two.remote.clone()
            } else {
                two.a.imported(EXAMPLE);
                two.a.store()
            };
            git(&source, &["repack", "-a", "-d", "-q"]);
            let pack = fs::read_dir(format!("{source}/objects/pack"))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|file| file.extension().is_some_and(|ext| ext == "pack"))
                .unwrap();
            let dropped = Path::new(&target.store())
                .join("objects/pack")
                .join(pack.file_name().unwrap());
            fs::copy(pack, &dropped).unwrap();
            let pid = format!("{}/gc.pid", target.store());
            write(&pid, b"1 another-machine");
            if draining {
                let transcript = target.place("p/s.jsonl", CLAUDE);
                target.stop(1, &claude(CLAUDE_ID), &transcript);
                let mut machine = Disturbed::on(Counted::new(target, &program).host());
                machine.now = register_host::Host::now(&crate::real(&target.code));
                crate::drain::due::due(&mut machine);
                target.drain_with(&mut machine);
            } else {
                let ran = run_on(&["repair"], Counted::new(target, &program).host());
                assert_eq!(ran.status, 2, "{}{}", ran.out, ran.err);
                assert!(ran.out.contains("gc.pid") && ran.out.contains("no index"));
            }
            assert!(dropped.exists() && !dropped.with_extension("idx").exists());
            if sync {
                two.sync(target, &[], 0);
            } else {
                target.put(EXAMPLE);
                let ran = run_on(
                    &["import", &target.transcript()],
                    Counted::new(target, &program).host(),
                );
                assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
            }
            fs::remove_file(&dropped).unwrap();
            fs::remove_file(pid).unwrap();
            let ran = target.run(&["verify", "--full"]);
            assert_eq!(
                ran.status, 0,
                "{program:?} sync {sync}: {}{}",
                ran.out, ran.err
            );
            assert!(!ledger_paths(&target.store()).is_empty());
            if draining {
                assert_eq!(target.stored(&claude(CLAUDE_ID)), [CLAUDE]);
            }
        }
    }
}

// REQ-STORE-007, D80. Both the 20-state import and the 21-state sync.
// model: Store.ReportedIsThere, Store.APackWithoutItsIndexStays
#[test]
fn repair_leaves_the_pack_that_an_older_git_is_about_to_delete() {
    until_the_deletion(false);
}

// REQ-STORE-007, D80. Both the 34-state import and the same fault with sync.
// model: Store.RefsNameWhatIsThere, Store.QueuedIsNeverLost, Store.APackWithoutItsIndexStays
#[test]
fn a_drain_leaves_the_pack_that_an_older_git_is_about_to_delete() {
    until_the_deletion(true);
}

// REQ-STORE-007, REQ-INST-006. Git 2.34 leaves young unreachable objects loose.
// A second repair can pack again. It must not forget a live object that comes later.
#[test]
fn an_older_git_can_leave_a_young_object_loose_after_every_repair() {
    for program in gits() {
        let mut planted = Planted::new("sha1");
        let git_version = person(&program, &planted.fixture)
            .arg("version")
            .output()
            .unwrap();
        let version = register_host::GitVersion::parse(&git_version.stdout).unwrap();
        let old = version
            < (register_host::GitVersion {
                major: 2,
                minor: 37,
            });
        let young = plant::object(&planted.store, "blob", b"nothing reaches this");
        let loose = file_of(&planted.store, &young);
        let counted = Counted::new(&planted.fixture, &program);
        let repair = || {
            let ran = run_on(&["repair"], counted.host());
            assert_eq!(ran.status, 0, "{program:?}: {}{}", ran.out, ran.err);
            ran
        };
        assert!(says(&repair(), "packing").starts_with("packed "));
        assert_eq!(fs::exists(&loose).unwrap(), old, "{program:?}");
        let again = repair();
        if old {
            assert!(
                says(&again, "packing").starts_with("packed "),
                "{}",
                again.out
            );
        } else {
            assert_eq!(again.out, NOTHING);
        }
        let file = of(&link(2, 1, 1));
        let live = plant::object(&planted.store, "blob", &file.content);
        planted.add([file.clone()]);
        let here = file_of(&planted.store, &live);
        assert!(fs::exists(&here).unwrap());
        assert!(says(&repair(), "packing").starts_with("packed "));
        assert!(!fs::exists(here).unwrap());
        let read = |id: &str| git(&planted.store, &["cat-file", "blob", id]);
        assert_eq!(read(&live).as_bytes(), file.content);
        assert_eq!(read(&young), "nothing reaches this");
        assert_eq!(fs::exists(loose).unwrap(), old);
    }
}

// REQ-INST-006, REQ-CAPTURE-008. The drain can end before the repair makes progress.
// Its events wait in the queue even when none came from events/failed.
// model: Store.QueuedIsNeverLost
#[test]
fn an_unread_queued_event_is_named_and_the_next_repair_settles_it() {
    let fixture = Fixture::with_store("sha1");
    let first = fixture.place("p/one.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &first);
    fixture.drain();
    let second = codex(CODEX_ID);
    let text = CODEX.replace("/work/garden", &fixture.code);
    fixture.stop(2, &second, &fixture.place("c/rollout-x.jsonl", &text));
    let unfinished = format!("{}/objects/tmp_obj_before", fixture.store());
    write(&unfinished, b"");
    let mut machine = Disturbed::new(&fixture.code);
    machine.drains = true;
    machine.refuses = Some(":format");
    let ran = run_on(&["repair"], &mut machine);
    drop(machine);
    assert_eq!(ran.status, 2, "{}", ran.out);
    assert!(
        remains(&ran).iter().any(|why| why
            .starts_with("the queued events could not be processed: ")
            && why.ends_with("then run this again")),
        "{}",
        ran.out
    );
    assert!(!fs::exists(unfinished).unwrap());
    assert_eq!(fixture.queued(), [name(2)]);
    assert!(fixture.names("events/failed").is_empty());
    let ran = fixture.run(&["repair"]);
    assert_eq!(ran.status, 0, "{}", ran.out);
    assert_eq!(fixture.stored(&second), [text]);
    assert!(fixture.queued().is_empty());
}

// REQ-STORE-007, REQ-CAPTURE-008, D101. One plan per round. A blocking ref of somebody
// else delays both captures. Neither event nor that ref is lost.
// model: Store.ARefOfOthersIsLeftToThem, Store.QueuedIsNeverLost
#[test]
fn a_blocked_capture_delays_the_round_without_losing_the_other_capture() {
    let fixture = Fixture::with_store("sha1");
    let (one, two) = (claude(CLAUDE_ID), codex(CODEX_ID));
    let blocked = session_ref(one.id().as_str()).unwrap();
    let (parent, _) = blocked.rsplit_once('/').unwrap();
    assert!(!session_ref(two.id().as_str()).unwrap().starts_with(parent));
    let store = fixture.store();
    let other = plant::object(&store, "blob", b"someone else's work");
    plant::point(&store, parent, &other);
    let text = CODEX.replace("/work/garden", &fixture.code);
    fixture.stop(1, &one, &fixture.place("p/one.jsonl", CLAUDE));
    fixture.stop(2, &two, &fixture.place("c/rollout-x.jsonl", &text));
    let start = fixture.refs();
    for _ in 0..3 {
        fixture.drain();
        assert_eq!(fixture.refs(), start);
    }
    assert!(fixture.queued().is_empty());
    assert_eq!(fixture.names("events/failed"), [name(1), name(2)]);
    let status = fixture.run(&["status"]);
    assert_eq!(crate::row(&status.out, "waiting"), "0 events, 2 failed");
    let doctor = fixture.run(&["doctor"]);
    assert!(doctor.out.contains(parent), "{}", doctor.out);
    assert_eq!(fixture.refs(), start);
    git(&store, &["update-ref", "-d", parent, &other]);
    let ran = fixture.run(&["repair"]);
    assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
    assert!(says(&ran, "events").contains("2 settled"), "{}", ran.out);
    assert_eq!(fixture.stored(&one), [CLAUDE]);
    assert_eq!(fixture.stored(&two), [text]);
    assert!(fixture.names("events/failed").is_empty());
    assert!(fixture.queued().is_empty());
}
